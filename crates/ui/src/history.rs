//! Past downloads with a search box.

use crate::Ui;
use rune::{El, GrowthSpec, ScrollSpec, TextEdit, Tx, col, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Field, Kit, TextInput};
use sona_core::{Command, HistoryEntry};
use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

/// `layer` takes anything that floats above the window, such as open drop-down lists.
pub fn view(s: &Ui, k: &Kit, _layer: &mut Vec<El>) -> El {
    let search = TextInput::new(&s.history_search)
        .label("Search past downloads")
        .placeholder("Title, artist or album")
        .on_edit(|s: &mut Ui| &mut s.history_search)
        .on_change(|s: &mut Ui, _: &mut Tx| {
            s.send(Command::SearchHistory(s.history_search.text.to_string()));
        })
        .build(k)
        .w_full()
        .key("history-search");
    let body = if !s.history.is_empty() {
        list(s, k)
    } else if s.history_search.text.trim().is_empty() {
        nothing_yet(k)
    } else {
        no_match(s, k)
    };
    col()
        .key("history")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .padding(16.0)
        .gap(12.0)
        .child(
            Field::new()
                .label("Search past downloads")
                .control(search)
                .build(k),
        )
        .child(body)
}

fn list(s: &Ui, k: &Kit) -> El {
    let kit = Rc::new(k.clone());
    let rows = col()
        .key("history-rows")
        .role("list")
        .label("Past downloads")
        .w_full()
        .growth(GrowthSpec::default());
    let rows = rows.virtual_rows(
        s.history.len(),
        80.0,
        |s: &Ui, i| s.history[i].id.to_string().into(),
        move |s: &Ui, i| entry_row(&kit, &s.history[i], now()),
    );
    let viewport = col()
        .key("history-scroll")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(rows);
    k.scroll_bar(viewport)
}

fn entry_row(k: &Kit, entry: &HistoryEntry, now: i64) -> El {
    let media = &entry.request.media;
    let id = entry.id;
    let title = media.title.clone().unwrap_or_else(|| media.url.clone());
    let mut about: Vec<String> = media.artist.iter().cloned().collect();
    about.push(entry.request.format.label().into());
    about.push(ago(now, entry.finished_at));

    let mut actions = row().w_full().gap(4.0).center_y();
    if entry.missing {
        actions = actions.child(
            text("File moved or deleted")
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .truncate(),
        );
    } else {
        let path = entry.path.clone();
        actions = actions.child(
            small_button("Show in folder")
                .on_press(move |s: &mut Ui| crate::queue::show_file(s, &path))
                .build(k)
                .label(format!("Show in folder: {title}"))
                .key(format!("history-show-{id}")),
        );
    }
    let request = entry.request.clone();
    actions = actions
        .child(
            small_button("Download again")
                .on_press(move |s: &mut Ui| s.send(Command::Add(request.clone())))
                .build(k)
                .label(format!("Download again: {title}"))
                .key(format!("history-again-{id}")),
        )
        .child(
            small_button("Remove from history")
                .help("Removes this line only. The downloaded file is not deleted.")
                .on_press(move |s: &mut Ui| s.send(Command::ForgetHistory(id)))
                .build(k)
                .label(format!("Remove from history: {title}"))
                .key(format!("history-remove-{id}")),
        );

    col()
        .role("listitem")
        .w_full()
        .py(8.0)
        .gap(2.0)
        .child(
            text(title)
                .font(k.ty.ui_medium)
                .color(k.c.text_base)
                .w_full()
                .truncate(),
        )
        .child(
            text(about.join(" · "))
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .w_full()
                .truncate(),
        )
        .child(actions)
}

fn small_button(label: &str) -> Button {
    Button::new(label)
        .variant(ButtonVariant::Outline)
        .control_size(ControlSize::Small)
        .press_on_return(true)
}

fn nothing_yet(k: &Kit) -> El {
    empty(
        k,
        "No past downloads yet",
        "Finished downloads are listed here.".into(),
    )
}

fn no_match(s: &Ui, k: &Kit) -> El {
    let query = s.history_search.text.trim();
    empty(
        k,
        "No matches",
        format!("No past download has \"{query}\" in its title, artist or album."),
    )
    .child(
        Button::new("Clear search")
            .press_on_return(true)
            .on_press(|s: &mut Ui, tx: &mut Tx| {
                s.history_search = TextEdit::default();
                s.send(Command::SearchHistory(String::new()));
                tx.focus("history-search", true);
            })
            .build(k)
            .key("history-clear"),
    )
}

fn empty(k: &Kit, title: &str, detail: String) -> El {
    col()
        .key("history-empty")
        .w_full()
        .grow(1.0)
        .center()
        .gap(8.0)
        .child(text(title).font(k.ty.body_medium).color(k.c.text_base))
        .child(
            text(detail)
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .max_w(360.0)
                .wrap(),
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
    use sona_core::{Config, FormatPreset, JobRequest, MediaMetadata, Quality, SearchSite};
    use std::cell::RefCell;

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
        let shown = |s: &Ui, _: &mut Cx<Ui>| {
            let mut layer = Vec::new();
            let body = view(s, &Kit::neutral(true), &mut layer);
            rune_kit::root(col().w_full().h_full().child(body), layer)
        };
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
        assert!(shows(&rt, "Artist · FLAC · 3 days ago"));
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
        for _ in 0..60 {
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
        let shown = |_: &(), _: &mut Cx<()>| {
            let gone = HistoryEntry {
                missing: true,
                ..entry(1)
            };
            entry_row(&Kit::neutral(true), &gone, now())
        };
        let mut rt = Runtime::new((), shown, (480.0, 420.0), Env::new(true, 1.0));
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
    fn both_empty_states_and_clearing_the_search() {
        let (mut rt, sent) = app(0);
        assert!(shows(&rt, "No past downloads yet"));
        assert!(find(&rt, "history-clear").is_none());
        rt.update(|s, _| s.history_search = TextEdit::new("zzz"));
        rt.frame(1.0 / 60.0);
        assert!(shows(&rt, "\"zzz\""));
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
