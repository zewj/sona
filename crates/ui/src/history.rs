//! The library: everything downloaded before, as a list or as covers.

use crate::Ui;
use crate::components::{
    COVER_POINTS, TrackRow, cover, empty_state, icon_button, icons, scrolling, tag, waveform,
};
use crate::source::Source;
use crate::theme::{Theme, theme};
use rune::{El, GrowthSpec, TextEdit, Transition, Tx, col, row, text};
use rune_kit::{Button, SegmentedControl, TextInput};
use sona_core::{Command, HistoryEntry, JobRequest, Quality};
use std::time::{SystemTime, UNIX_EPOCH};

const TILE: (f32, f32) = (COVER_POINTS + 12.0, 200.0);

pub fn view(s: &Ui, t: &'static Theme, narrow: bool) -> El {
    let search = TextInput::new(&s.history_search)
        .label("Search the library")
        .placeholder("Search title, artist or album")
        .width(None)
        .on_edit(|s: &mut Ui| &mut s.history_search)
        .on_change(|s: &mut Ui, _: &mut Tx| {
            s.send(Command::SearchHistory(s.history_search.text.to_string()));
        })
        .build(&t.kit)
        .key("history-search");
    let looks = SegmentedControl::icons_only(
        &[("List", &icons::LIST), ("Covers", &icons::GRID)],
        Some(usize::from(s.grid)),
    )
    .key("history-look")
    .label("Show as")
    .fit()
    .segment_key(0, "history-list")
    .segment_key(1, "history-grid")
    .on_pick(|s: &mut Ui, i, _: &mut Tx| s.grid = i == 1)
    .build(&t.kit);
    let bar = row()
        .w_full()
        .px(t.space.lg)
        .py(t.space.md)
        .gap(t.space.md)
        .center_y()
        .child(col().grow(1.0).shrink().min_w(0.0).child(search))
        .child(looks);

    let body = if s.history.is_empty() {
        nothing(s, t)
    } else if s.grid {
        grid(s, t)
    } else {
        list(s, t, narrow)
    };
    col()
        .key("history")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(bar)
        .child(body)
}

fn list(s: &Ui, t: &'static Theme, narrow: bool) -> El {
    let rows = col()
        .key("history-rows")
        .role("list")
        .label("Library")
        .w_full()
        .px(t.space.lg)
        .growth(GrowthSpec::default())
        .virtual_rows(
            s.history.len(),
            82.0,
            |s: &Ui, i| format!("history-{}", s.history[i].id).into(),
            move |s: &Ui, i| {
                col().w_full().pb(theme().space.sm).child(entry_row(
                    s,
                    &s.history[i],
                    theme(),
                    narrow,
                ))
            },
        );
    scrolling(t, "history-scroll", rows)
}

fn grid(s: &Ui, t: &'static Theme) -> El {
    let tiles = col()
        .key("history-tiles")
        .role("list")
        .label("Library")
        .w_full()
        .px(t.space.lg)
        .gap(t.space.sm)
        .virtual_grid(
            s.history.len(),
            TILE,
            |s: &Ui, i| format!("history-{}", s.history[i].id).into(),
            |s: &Ui, i| tile(s, &s.history[i], theme()),
        );
    scrolling(t, "history-scroll", tiles)
}

fn title_of(entry: &HistoryEntry) -> &str {
    let media = &entry.request.media;
    media.title.as_deref().unwrap_or(&media.url)
}

fn entry_row(s: &Ui, entry: &HistoryEntry, t: &Theme, narrow: bool) -> El {
    let media = &entry.request.media;
    let when = if entry.missing {
        text("File moved or deleted").color(t.c.danger)
    } else {
        text(ago(now(), entry.finished_at)).color(t.c.text_muted)
    };
    TrackRow::new(
        cover(s, t, media, 48.0, false),
        title_of(entry),
        Source::of(&media.url),
    )
    .artist(media.artist.clone())
    .tag(format_name(&entry.request))
    .numbers(when.font(t.ty.small))
    .actions(actions(entry, t))
    .action_slots(3)
    .compact(narrow)
    .build(t)
}

fn tile(s: &Ui, entry: &HistoryEntry, t: &Theme) -> El {
    let media = &entry.request.media;
    let buttons = row()
        .absolute(4.0, COVER_POINTS - 32.0)
        .radius(t.radius.control)
        .fill(t.c.canvas)
        .group_opacity(0.0, 1.0)
        .children(actions(entry, t));
    let art = col()
        .size(COVER_POINTS, COVER_POINTS)
        .child(cover(s, t, media, COVER_POINTS, false))
        .child(buttons);
    let line = |words: String, font, color| {
        text(words.clone())
            .font(font)
            .color(color)
            .w_full()
            .truncate()
            .help_when_truncated(words)
    };
    let artist = if entry.missing {
        line("File missing".into(), t.ty.small, t.c.danger)
    } else {
        let artist = media.artist.clone().unwrap_or_default();
        line(artist, t.ty.small, t.c.text_secondary)
    };
    col()
        .role("listitem")
        .w(TILE.0)
        .h(TILE.1)
        .padding(6.0)
        .gap(2.0)
        .radius(t.radius.card)
        .hover_fill(t.c.panel)
        .hover_group()
        .transition(Transition::opacity())
        .child(art)
        .child(line(title_of(entry).into(), t.ty.label, t.c.text).pt(6.0))
        .child(
            row()
                .w_full()
                .gap(t.space.xs)
                .center_y()
                .child(artist.grow(1.0).shrink().min_w(0.0))
                .child(tag(t, entry.request.format.label())),
        )
}

fn actions(entry: &HistoryEntry, t: &Theme) -> Vec<El> {
    let (id, title) = (entry.id, title_of(entry));
    let mut buttons = Vec::new();
    if !entry.missing {
        let path = entry.path.clone();
        buttons.push(
            icon_button(
                t,
                &icons::FOLDER,
                format!("Show in folder: {title}"),
                move |s, _| crate::queue::show_file(s, &path),
            )
            .key(format!("history-show-{id}"))
            .help("Show in folder"),
        );
    }
    let request = entry.request.clone();
    buttons.push(
        icon_button(
            t,
            &icons::DOWNLOAD,
            format!("Download again: {title}"),
            move |s, tx| {
                s.send(Command::Add(request.clone()));
                s.say("Added to the queue", tx);
            },
        )
        .key(format!("history-again-{id}"))
        .help("Download again"),
    );
    buttons.push(
        icon_button(
            t,
            &icons::CLOSE,
            format!("Remove from library: {title}"),
            move |s, _| s.send(Command::ForgetHistory(id)),
        )
        .key(format!("history-remove-{id}"))
        .help("Remove from library. The file is not deleted."),
    );
    buttons
}

/// Such as "MP3 320". The bitrate shows only when it was asked for.
pub fn format_name(request: &JobRequest) -> String {
    let format = request.format.label();
    let kbps = match request.quality {
        Quality::Kbps320 => 320,
        Quality::Kbps192 => 192,
        Quality::Kbps128 => 128,
        Quality::Best => return format.into(),
    };
    if request.format.has_quality() {
        format!("{format} {kbps}")
    } else {
        format.into()
    }
}

fn nothing(s: &Ui, t: &Theme) -> El {
    let query = s.history_search.text.trim();
    if query.is_empty() {
        return empty_state(
            t,
            "Nothing here yet",
            "Songs show up here once they finish downloading.",
            waveform(t),
        )
        .key("history-empty");
    }
    empty_state(
        t,
        "No matches",
        format!(
            "Nothing in the library has \u{201c}{query}\u{201d} in its title, artist or album."
        ),
        waveform(t),
    )
    .key("history-empty")
    .child(
        Button::new("Clear search")
            .press_on_return(true)
            .on_press(|s: &mut Ui, tx: &mut Tx| {
                s.history_search = TextEdit::default();
                s.send(Command::SearchHistory(String::new()));
                tx.focus("history-search", true);
            })
            .build(&t.kit)
            .key("history-clear")
            .mt(t.space.sm),
    )
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// Rune has no local time zone, so dates are shown as an age.
fn ago(now: i64, then: i64) -> String {
    const MINUTE: i64 = 60;
    const HOUR: i64 = 60 * MINUTE;
    const DAY: i64 = 24 * HOUR;
    let age = now.saturating_sub(then);
    let (count, unit) = match age {
        ..MINUTE => return "just now".into(),
        MINUTE..HOUR => (age / MINUTE, "minute"),
        HOUR..DAY => (age / HOUR, "hour"),
        _ if age < 30 * DAY => (age / DAY, "day"),
        _ if age < 365 * DAY => (age / (30 * DAY), "month"),
        _ => (age / (365 * DAY), "year"),
    };
    format!("{count} {unit}{} ago", if count == 1 { "" } else { "s" })
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Cx, ElementInfo, Env, Key, KeyEvent, Mods, Runtime};
    use sona_core::{Config, FormatPreset, MediaMetadata, SearchSite};
    use std::cell::RefCell;
    use std::rc::Rc;

    type Sent = Rc<RefCell<Vec<Command>>>;

    fn entry(id: i64) -> HistoryEntry {
        HistoryEntry {
            id,
            request: JobRequest {
                media: MediaMetadata {
                    url: format!("https://example.com/{id}"),
                    title: Some(format!(
                        "Song {id} {}",
                        "with a very long title ".repeat(12)
                    )),
                    artist: Some("Artist".into()),
                    ..Default::default()
                },
                format: FormatPreset::Flac,
                quality: Quality::Best,
            },
            path: "song.flac".into(),
            finished_at: now() - 3 * 86_400,
            missing: false,
        }
    }

    fn app(count: i64) -> (Runtime<Ui>, Sent) {
        let config = Config {
            output_dir: "music".into(),
            template: "{title}.{ext}".into(),
            format: FormatPreset::M4a,
            quality: Quality::Best,
            search_site: SearchSite::YouTube,
            max_downloads: 2,
            proxy: String::new(),
            ytdlp_path: None,
            ffmpeg_path: None,
        };
        let sent = Sent::default();
        let log = sent.clone();
        let mut ui = Ui::new(config, move |c| log.borrow_mut().push(c));
        ui.history = (1..=count).map(entry).collect();
        let shown = |s: &Ui, _: &mut Cx<Ui>| col().w_full().h_full().child(view(s, theme(), false));
        let mut rt = Runtime::new(ui, shown, (480.0, 420.0), Env::new(true, 1.0));
        rt.frame(0.0);
        (rt, sent)
    }

    fn find(rt: &Runtime<Ui>, key: &str) -> Option<ElementInfo> {
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(key))
    }

    fn click(rt: &mut Runtime<Ui>, key: &str) {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} is not shown"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
    }

    fn press(rt: &mut Runtime<Ui>, key: Key) {
        rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        rt.frame(1.0 / 60.0);
    }

    fn focused(rt: &Runtime<Ui>) -> Option<String> {
        rt.elements().into_iter().find(|e| e.focused)?.key
    }

    fn shows(rt: &Runtime<Ui>, part: &str) -> bool {
        rt.elements()
            .iter()
            .any(|e| e.text.as_deref().is_some_and(|t| t.contains(part)))
    }

    #[test]
    fn ages_read_naturally() {
        let day = 86_400;
        for (age, want) in [
            (-50, "just now"),
            (59, "just now"),
            (60, "1 minute ago"),
            (7_199, "1 hour ago"),
            (day, "1 day ago"),
            (3 * day, "3 days ago"),
            (30 * day, "1 month ago"),
            (364 * day, "12 months ago"),
            (800 * day, "2 years ago"),
        ] {
            assert_eq!(ago(1_000_000_000, 1_000_000_000 - age), want);
        }
    }

    #[test]
    fn typing_searches() {
        let (mut rt, sent) = app(1);
        click(&mut rt, "history-search");
        press(&mut rt, Key::Text("a".into()));
        press(&mut rt, Key::Text("b".into()));
        assert_eq!(
            *sent.borrow(),
            [
                Command::SearchHistory("a".into()),
                Command::SearchHistory("ab".into())
            ]
        );
    }

    #[test]
    fn buttons_send_their_commands() {
        let (mut rt, sent) = app(2);
        assert!(
            ["Artist", "FLAC", "3 days ago"]
                .iter()
                .all(|w| shows(&rt, w))
        );
        assert!(find(&rt, "history-show-1").is_some());
        click(&mut rt, "history-again-1");
        click(&mut rt, "history-remove-2");
        assert_eq!(
            *sent.borrow(),
            [Command::Add(entry(1).request), Command::ForgetHistory(2)]
        );
    }

    #[test]
    fn long_lists_build_few_rows_and_stay_inside_the_window() {
        let (rt, _) = app(500);
        let rows = rt
            .elements()
            .iter()
            .filter(|e| e.role == "listitem")
            .count();
        assert!((1..30).contains(&rows), "{rows} rows built");
        for e in rt.elements() {
            assert!(
                e.rect[0] >= 0.0 && e.rect[0] + e.rect[2] <= 480.5,
                "{} overflows: {:?}",
                e.path,
                e.rect
            );
        }
    }

    #[test]
    fn tab_reaches_rows_that_were_not_on_screen() {
        let (mut rt, sent) = app(500);
        click(&mut rt, "history-search");
        // The list and cover buttons are one stop, then three for each row.
        for _ in 0..61 {
            press(&mut rt, Key::Tab);
        }
        assert_eq!(focused(&rt).as_deref(), Some("history-remove-20"));
        press(&mut rt, Key::Enter);
        assert_eq!(*sent.borrow(), [Command::ForgetHistory(20)]);
        rt.update(|s, _| s.history.retain(|e| e.id != 20));
        rt.frame(1.0 / 60.0);
        press(&mut rt, Key::Tab);
        assert_eq!(
            focused(&rt).as_deref(),
            Some("history-again-21"),
            "focus carries on from the removed row"
        );
    }

    #[test]
    fn a_missing_file_says_so_and_hides_show_in_folder() {
        let (mut rt, _) = app(1);
        rt.update(|s, _| s.history[0].missing = true);
        rt.frame(0.0);
        let keys: Vec<_> = rt.elements().into_iter().filter_map(|e| e.key).collect();
        assert!(!keys.contains(&"history-show-1".into()));
        assert!(keys.contains(&"history-again-1".into()));
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.text.as_deref() == Some("File moved or deleted"))
        );
    }

    #[test]
    fn covers_show_the_same_songs_and_buttons() {
        let (mut rt, sent) = app(500);
        click(&mut rt, "history-grid");
        assert!(rt.state.grid);
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
        let (first, second) = (
            find(&rt, "history-1").unwrap(),
            find(&rt, "history-2").unwrap(),
        );
        assert_eq!(first.rect[1], second.rect[1], "side by side");
        assert!(find(&rt, "history-400").is_none());
        click(&mut rt, "history-again-1");
        assert_eq!(*sent.borrow(), [Command::Add(entry(1).request)]);
        assert!(rt.state.toast.is_some());
    }

    #[test]
    fn the_bitrate_shows_only_when_it_was_asked_for() {
        let name = |format, quality| {
            format_name(&JobRequest {
                format,
                quality,
                ..entry(1).request
            })
        };
        assert_eq!(name(FormatPreset::Mp3, Quality::Kbps320), "MP3 320");
        assert_eq!(name(FormatPreset::Mp3, Quality::Best), "MP3");
        assert_eq!(name(FormatPreset::Flac, Quality::Kbps320), "FLAC");
    }

    #[test]
    fn both_empty_states_and_clearing_the_search() {
        let (mut rt, sent) = app(0);
        assert!(shows(&rt, "Nothing here yet"));
        assert!(find(&rt, "history-clear").is_none());
        rt.update(|s, _| s.history_search = TextEdit::new("zzz"));
        rt.frame(1.0 / 60.0);
        assert!(shows(&rt, "\u{201c}zzz\u{201d}"));
        click(&mut rt, "history-clear");
        rt.frame(1.0 / 60.0);
        assert_eq!(*sent.borrow(), [Command::SearchHistory(String::new())]);
        assert_eq!(rt.state.history_search.text.to_string(), "");
        let focus = rt
            .elements()
            .into_iter()
            .find(|e| e.focused)
            .expect("focus stays in the window");
        assert!(focus.path.contains("history-search"), "{}", focus.path);
    }
}
