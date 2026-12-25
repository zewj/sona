//! Playlists and albums that were added as a whole, with how far each one is.

use crate::Ui;
use crate::components::{
    TrackRow, card, cover, empty_state, icons, progress_bar, scrolling, waveform,
};
use crate::source::Source;
use crate::theme::{Theme, theme};
use rune::{Cursor, El, GrowthSpec, col, icon, row, text};
use sona_core::{JobStatus, MediaMetadata};
use std::collections::{BTreeMap, HashMap};

#[derive(Debug, Clone, Copy, PartialEq)]
enum State {
    Saved,
    Failed,
    Stopped,
    Unfinished,
}

struct Song<'a> {
    media: &'a MediaMetadata,
    state: State,
}

/// Songs by playlist name. What the queue says about a song wins over the library.
fn playlists(s: &Ui) -> BTreeMap<&str, Vec<Song<'_>>> {
    let jobs = s.jobs.iter().map(|job| {
        let state = match job.status {
            JobStatus::Done(_) => State::Saved,
            JobStatus::Failed(_) => State::Failed,
            JobStatus::Cancelled => State::Stopped,
            _ => State::Unfinished,
        };
        (&job.request.media, state)
    });
    let saved = s
        .history
        .iter()
        .map(|entry| (&entry.request.media, State::Saved));
    let mut lists: BTreeMap<&str, Vec<Song>> = BTreeMap::new();
    let mut seen: HashMap<(&str, &str), ()> = HashMap::new();
    for (media, state) in jobs.chain(saved) {
        let Some(name) = media.playlist.as_deref() else {
            continue;
        };
        if seen.insert((name, &media.url), ()).is_none() {
            lists.entry(name).or_default().push(Song { media, state });
        }
    }
    lists
}

pub fn view(s: &Ui, t: &'static Theme, narrow: bool) -> El {
    let page = col().key("playlists").w_full().grow(1.0).min_h(0.0);
    let names: Vec<String> = playlists(s).into_keys().map(str::to_owned).collect();
    if names.is_empty() {
        return page.child(
            empty_state(
                t,
                "No playlists yet",
                "Paste a link to a playlist or an album, and its songs are kept together here.",
                waveform(t),
            )
            .key("playlists-empty"),
        );
    }
    let count = names.len();
    let keys = names.clone();
    let rows = col()
        .key("playlists-rows")
        .role("list")
        .label("Playlists")
        .w_full()
        .px(t.space.lg)
        .pt(t.space.md)
        .growth(GrowthSpec::default())
        .virtual_rows(
            count,
            88.0,
            move |_: &Ui, i| format!("playlist-{}", keys[i]).into(),
            move |s: &Ui, i| {
                let lists = playlists(s);
                let songs = lists.get(names[i].as_str()).map_or(&[][..], Vec::as_slice);
                playlist(s, theme(), &names[i], songs, narrow).mb(theme().space.sm)
            },
        );
    page.child(scrolling(t, "playlists-scroll", rows))
}

fn playlist(s: &Ui, t: &Theme, name: &str, songs: &[Song], narrow: bool) -> El {
    let open = s.open_playlist.as_deref() == Some(name);
    let art = songs
        .iter()
        .find(|song| {
            let url = song.media.thumbnail.as_ref();
            url.is_some_and(|url| s.covers.get(url).is_some())
        })
        .or(songs.first())
        .map(|song| cover(s, t, song.media, 48.0, false));
    let saved = songs.iter().filter(|s| s.state == State::Saved).count();
    let chevron = if open { &icons::DOWN } else { &icons::RIGHT };
    let toggled = name.to_owned();
    let head = row()
        .key(format!("playlist-open-{name}"))
        .role("button")
        .label(format!("{name}, {}", progress(songs)))
        .expanded(open)
        .w_full()
        .padding(t.space.md)
        .gap(t.space.md)
        .center_y()
        .radius(t.radius.card)
        .hover_fill(t.c.card)
        .focusable(true)
        .press_on_return()
        .focus_ring(2.0, -2.0, t.c.accent)
        .cursor(Cursor::Pointer)
        .on_press(move |s: &mut Ui| {
            let same = s.open_playlist.as_ref() == Some(&toggled);
            s.open_playlist = (!same).then(|| toggled.clone());
        })
        .children(art)
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(t.space.xs)
                .child(
                    text(name.to_owned())
                        .font(t.ty.title)
                        .color(t.c.text)
                        .w_full()
                        .truncate()
                        .help_when_truncated(name.to_owned()),
                )
                .child(
                    text(progress(songs))
                        .font(t.ty.number)
                        .color(t.c.text_secondary)
                        .w_full()
                        .truncate(),
                )
                .children((saved < songs.len()).then(|| {
                    progress_bar(t, Some(saved as f32 / songs.len() as f32)).label("Songs saved")
                })),
        )
        .child(icon(chevron, 16.0).color(t.c.text_muted).a11y_hidden());

    let mut item = card(t).role("listitem").child(head);
    if open {
        let rows = songs.iter().map(|song| {
            let (word, color) = match song.state {
                State::Saved => ("Saved", t.c.text_muted),
                State::Failed => ("Failed", t.c.danger),
                State::Stopped => ("Cancelled", t.c.text_muted),
                State::Unfinished => ("In the queue", t.c.text_secondary),
            };
            let title = song.media.title.as_deref().unwrap_or(&song.media.url);
            TrackRow::new(
                cover(s, t, song.media, 32.0, false),
                title,
                Source::of(&song.media.url),
            )
            .artist(song.media.artist.clone())
            .numbers(text(word).font(t.ty.small).color(color))
            .compact(narrow)
            .plain()
            .build(t)
        });
        item = item.child(
            col()
                .w_full()
                .role("list")
                .label(name.to_owned())
                .px(t.space.xs)
                .pb(t.space.xs)
                .children(rows.collect::<Vec<_>>()),
        );
    }
    item
}

/// Such as "4 of 6 saved, 2 failed".
fn progress(songs: &[Song]) -> String {
    let count = |state| songs.iter().filter(|song| song.state == state).count();
    let (saved, failed) = (count(State::Saved), count(State::Failed));
    let mut words = if saved == songs.len() {
        format!("{saved} {}", if saved == 1 { "song" } else { "songs" })
    } else {
        format!("{saved} of {} saved", songs.len())
    };
    if failed > 0 {
        words += &format!(", {failed} failed");
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::banner::tests::ui;
    use sona_core::{DownloadJob, FormatPreset, HistoryEntry, JobRequest, Quality};

    fn request(url: &str, playlist: Option<&str>) -> JobRequest {
        JobRequest {
            media: MediaMetadata {
                url: url.into(),
                playlist: playlist.map(Into::into),
                ..Default::default()
            },
            format: FormatPreset::Mp3,
            quality: Quality::Best,
        }
    }

    #[test]
    fn songs_are_grouped_once_and_the_queue_wins() {
        let (mut s, _) = ui();
        let entry = |id, url: &str, playlist| HistoryEntry {
            id,
            request: request(url, playlist),
            path: "a.mp3".into(),
            finished_at: 0,
            missing: false,
        };
        s.history = vec![
            entry(1, "a", Some("Mix")),
            entry(2, "b", Some("Mix")),
            entry(3, "c", None),
        ];
        s.jobs = vec![DownloadJob {
            id: 9,
            request: request("b", Some("Mix")),
            status: JobStatus::Failed("No.".into()),
        }];
        assert_eq!(playlists(&s).len(), 1);
        assert_eq!(progress(&playlists(&s)["Mix"]), "1 of 2 saved, 1 failed");
        s.jobs.clear();
        assert_eq!(progress(&playlists(&s)["Mix"]), "2 songs");
    }
}
