//! Search results to pick from.

use crate::Ui;
use rune::{El, LiveRegion, col, el, row, text};
use rune_kit::{Button, ButtonVariant, Kit};
use sona_core::{Command, JobRequest, MediaMetadata};

const SHOWN: usize = 5;

/// `layer` takes anything that floats above the window, such as open drop-down lists.
pub fn view(s: &Ui, k: &Kit, _layer: &mut Vec<El>) -> El {
    let Some(search) = &s.search else { return el() };

    let heading = format!("Results for {}", search.query);
    let header = row()
        .key("results-header")
        .w_full()
        .gap(12.0)
        .center_y()
        .child(
            text(heading.clone())
                .key("results-heading")
                .role("heading")
                .live_region(LiveRegion::Polite)
                .font(k.ty.ui_medium)
                .color(k.c.text_base)
                .truncate()
                .help_when_truncated(heading)
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        )
        .child(
            Button::new("Close")
                .variant(ButtonVariant::Ghost)
                .on_press(|s: &mut Ui| s.search = None)
                .build(k)
                .key("results-close")
                .label("Close search results"),
        );

    let body = if search.results.is_empty() {
        text("Nothing found. Check the spelling, try fewer words, or paste a link instead.")
            .key("results-empty")
            .role("status")
            .font(k.ty.ui)
            .color(k.c.text_muted)
            .wrap()
            .w_full()
    } else {
        col()
            .key("results-list")
            .role("list")
            .w_full()
            .gap(8.0)
            .children(
                search
                    .results
                    .iter()
                    .take(SHOWN)
                    .enumerate()
                    .map(|(i, media)| item(s, k, i, media))
                    .collect::<Vec<_>>(),
            )
    };

    col()
        .key("results")
        .w_full()
        .gap(8.0)
        .child(header)
        .child(body)
}

fn item(s: &Ui, k: &Kit, i: usize, media: &MediaMetadata) -> El {
    let title = media.title.as_deref().unwrap_or(&media.url).to_owned();
    let added = s.jobs.iter().any(|job| job.request.media.url == media.url);

    let mut details = row().w_full().gap(8.0);
    if let Some(artist) = &media.artist {
        details = details.child(
            text(artist.clone())
                .key(format!("results-artist-{i}"))
                .font(k.ty.small)
                .color(k.c.text_muted)
                .truncate()
                .shrink()
                .min_w(0.0),
        );
    }
    if let Some(length) = media.seconds.and_then(length) {
        details = details.child(
            text(length)
                .key(format!("results-length-{i}"))
                .font(k.ty.small)
                .color(k.c.text_muted),
        );
    }

    let request = JobRequest {
        media: media.clone(),
        format: s.format,
        quality: s.quality,
    };
    // Still focusable once added, so keyboard focus isn't lost.
    let button = Button::new(if added { "Added" } else { "Download" })
        .aria_disabled(added)
        .on_press(move |s: &mut Ui| s.send(Command::Add(request.clone())))
        .build(k)
        .key(format!("results-download-{i}"))
        .label(if added {
            format!("Added {title}")
        } else {
            format!("Download {title}")
        });

    row()
        .key(format!("results-item-{i}"))
        .role("listitem")
        .w_full()
        .gap(12.0)
        .center_y()
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .child(
                    text(title.clone())
                        .key(format!("results-title-{i}"))
                        .font(k.ty.ui)
                        .color(k.c.text_base)
                        .truncate()
                        .help_when_truncated(title)
                        .w_full(),
                )
                .child(details),
        )
        .child(button)
}

/// `m:ss` or `h:mm:ss`, or nothing when the site gave no usable length.
fn length(seconds: f64) -> Option<String> {
    let total = seconds.round() as u64;
    if total == 0 {
        return None;
    }
    let (h, m, s) = (total / 3600, total / 60 % 60, total % 60);
    Some(if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{banner::tests::ui, state::Search};
    use rune::{Cx, Env, Key, KeyEvent, Mods, Runtime};
    use sona_core::{DownloadJob, FormatPreset, JobStatus, Quality};
    use std::{cell::RefCell, rc::Rc};

    fn app(s: &Ui, _: &mut Cx<Ui>) -> El {
        col()
            .w_full()
            .padding(12.0)
            .child(view(s, &Kit::neutral(true), &mut Vec::new()))
    }

    fn media(n: usize) -> MediaMetadata {
        MediaMetadata {
            url: format!("https://example.com/{n}"),
            title: Some(format!("Song {n} {}", "with a very long title ".repeat(10))),
            artist: Some("An artist whose name also goes on ".repeat(6)),
            seconds: Some(3725.0),
            ..Default::default()
        }
    }

    fn runtime(results: Vec<MediaMetadata>) -> (Runtime<Ui>, Rc<RefCell<Vec<Command>>>) {
        let (mut s, sent) = ui();
        s.search = Some(Search {
            query: "blue ".repeat(60),
            results,
        });
        s.format = FormatPreset::Mp3;
        s.quality = Quality::Kbps192;
        let mut rt = Runtime::new(s, app, (480.0, 420.0), Env::new(true, 1.0));
        rt.frame(0.0);
        (rt, sent)
    }

    fn press(rt: &mut Runtime<Ui>, key: &str) {
        let (x, y) = rt.find(key).unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
    }

    fn name(rt: &Runtime<Ui>, key: &str) -> String {
        let els = rt.elements();
        els.iter()
            .find(|e| e.key.as_deref() == Some(key))
            .unwrap()
            .accessible_name
            .clone()
            .unwrap()
    }

    #[test]
    fn lengths() {
        assert_eq!(length(5.0).as_deref(), Some("0:05"));
        assert_eq!(length(225.4).as_deref(), Some("3:45"));
        assert_eq!(length(3725.0).as_deref(), Some("1:02:05"));
        assert_eq!(length(0.0), None);
        assert_eq!(length(f64::NAN), None);
    }

    #[test]
    fn download_sends_the_current_format_and_the_row_follows_the_queue() {
        let (mut rt, sent) = runtime((0..7).map(media).collect());
        assert!(rt.find("results-download-4").is_some());
        assert!(rt.find("results-download-5").is_none());

        press(&mut rt, "results-download-1");
        let request = JobRequest {
            media: media(1),
            format: FormatPreset::Mp3,
            quality: Quality::Kbps192,
        };
        assert_eq!(*sent.borrow(), [Command::Add(request.clone())]);

        let (mut s, sent) = ui();
        s.search = Some(Search {
            query: "blue".into(),
            results: vec![media(0), media(1)],
        });
        s.jobs.push(DownloadJob {
            id: 1,
            request,
            status: JobStatus::Waiting,
        });
        let mut rt = Runtime::new(s, app, (480.0, 420.0), Env::new(true, 1.0));
        rt.frame(0.0);
        assert!(name(&rt, "results-download-0").starts_with("Download Song 0"));
        assert!(name(&rt, "results-download-1").starts_with("Added Song 1"));
        press(&mut rt, "results-download-1");
        assert!(sent.borrow().is_empty());
    }

    #[test]
    fn works_by_keyboard() {
        let (mut rt, sent) = runtime(vec![media(0)]);
        let send = |rt: &mut Runtime<Ui>, key| {
            rt.key(KeyEvent {
                key,
                mods: Mods::default(),
            });
            rt.frame(1.0 / 60.0);
        };
        send(&mut rt, Key::Tab);
        send(&mut rt, Key::Tab);
        let els = rt.elements();
        let button = els
            .iter()
            .find(|e| e.key.as_deref() == Some("results-download-0"))
            .unwrap();
        assert!(button.focused && button.focus_visible);
        send(&mut rt, Key::Text(" ".into()));
        assert_eq!(sent.borrow().len(), 1);
    }

    #[test]
    fn close_clears_the_search_and_leaves_nothing() {
        let (mut rt, _) = runtime(vec![media(0)]);
        press(&mut rt, "results-close");
        assert!(rt.state.search.is_none());
        assert!(rt.find("results-close").is_none());
    }

    #[test]
    fn nothing_found_says_what_to_try() {
        let (rt, _) = runtime(Vec::new());
        assert!(name(&rt, "results-empty").contains("try fewer words"));
    }

    #[test]
    fn long_text_stays_inside_the_smallest_window() {
        let (rt, _) = runtime((0..5).map(media).collect());
        for e in rt.elements() {
            assert!(
                e.rect[0] >= 0.0 && e.rect[0] + e.rect[2] <= 480.5,
                "{} is at {:?}",
                e.path,
                e.rect
            );
        }
        assert!(rt.a11y_audit().is_empty(), "{:?}", rt.a11y_audit());
    }
}
