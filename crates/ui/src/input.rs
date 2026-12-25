//! The link box, format and quality pickers, and Download button.

use crate::Ui;
use rune::{El, col, row, spacer, text};
use rune_kit::{
    Button, ControlSize, Kit, SegmentedControl, Select, SelectAppearance, Spinner, TextArea,
    TextAreaMetrics, legible,
};
use sona_core::{Command, FormatPreset, Quality, SearchSite};

const QUALITY: &str = "input-quality";
const SITE: &str = "input-site";
const SITES: [(SearchSite, &str); 2] = [
    (SearchSite::YouTube, "YouTube"),
    (SearchSite::SoundCloud, "SoundCloud"),
];

/// `layer` takes anything that floats above the window, such as open drop-down lists.
pub fn view(s: &Ui, k: &Kit, layer: &mut Vec<El>) -> El {
    col()
        .key("input")
        .w_full()
        .gap(8.0)
        .child(heading(s, k, layer))
        .child(link_row(s, k))
        .child(options(s, k, layer))
}

fn heading(s: &Ui, k: &Kit, layer: &mut Vec<El>) -> El {
    let label = text("Link or search")
        .font(k.ty.ui_medium)
        .color(k.c.text_base)
        .a11y_hidden();
    let mut line = row().w_full().gap(12.0).center_y().child(label);
    if s.resolving {
        line = line.child(
            row()
                .key("input-resolving")
                .role("status")
                .label("Looking up...")
                .gap(6.0)
                .center_y()
                .child(Spinner::new().size(14.0).build(k).a11y_hidden())
                .child(note("Looking up...", k)),
        );
    }
    let site = SITES.iter().find(|(site, _)| *site == s.config.search_site);
    let picker = menu(s, SITE, &SITES.map(|(_, name)| name))
        .label("Search on")
        .current(site.map(|(_, name)| *name))
        .width(112.0)
        .on_choose(|s: &mut Ui, name: &str, _| {
            s.open_menu = None;
            let Some((site, _)) = SITES.iter().find(|(_, n)| *n == name) else {
                return;
            };
            if *site != s.config.search_site {
                // Set here too, so a search sent before the save finishes uses the new site.
                s.config.search_site = *site;
                s.send(Command::SaveConfig(s.config.clone()));
            }
        })
        .build(k, layer);
    line.child(spacer()).child(
        row()
            .gap(6.0)
            .center_y()
            .child(note("Search on", k))
            .child(picker),
    )
}

fn link_row(s: &Ui, k: &Kit) -> El {
    // A single-line box deletes line breaks, which would run pasted links together.
    let link = TextArea::new(&s.input)
        .label("Link or search")
        .placeholder("Paste links or playlists, or type a search")
        .auto_grow(1, 4)
        .width(None)
        .on_edit(|s: &mut Ui| &mut s.input)
        .on_submit(|s: &mut Ui, _| s.submit())
        .build(k)
        .key("input-link");
    // As tall as the link box is with one line in it.
    let area = k
        .metrics
        .text_area
        .unwrap_or_else(|| TextAreaMetrics::kit(k));
    let accent = k.c.bg_accent;
    let ink = legible(k.c.submit_fg, accent, 4.5);
    let download = Button::new("Download")
        .control_size(ControlSize::Large)
        .press_on_return(true)
        .skin_with(move |skin| skin.fill(accent).ink(ink).icon(ink))
        .on_press(|s: &mut Ui| s.submit())
        .build(k)
        .key("input-download")
        .h(area.style.line_px() + 2.0 * area.padding);
    row()
        .w_full()
        .gap(8.0)
        .items_end()
        .child(col().grow(1.0).shrink().min_w(0.0).child(link))
        .child(download)
}

fn options(s: &Ui, k: &Kit, layer: &mut Vec<El>) -> El {
    let format = SegmentedControl::new(
        &FormatPreset::ALL.map(FormatPreset::label),
        FormatPreset::ALL.iter().position(|f| *f == s.format),
    )
    .key("input-format")
    .label("Format")
    .fit()
    .on_pick(|s: &mut Ui, i, _| s.format = FormatPreset::ALL[i]);
    let format = (0..FormatPreset::ALL.len()).fold(format, |control, i| {
        control.segment_key(
            i,
            format!("input-format-{}", FormatPreset::ALL[i].extension()),
        )
    });
    let mut line = row().w_full().gap(12.0).center_y().child(format.build(k));
    if s.format.has_quality() {
        let current = match s.quality {
            Quality::Best => "Best quality",
            other => other.label(),
        };
        let picker = menu(s, QUALITY, &Quality::ALL.map(Quality::label))
            .label("Quality")
            .current(Some(s.quality.label()))
            .current_label(Some(current))
            .width(120.0)
            .on_choose(|s: &mut Ui, name: &str, _| {
                s.open_menu = None;
                if let Some(quality) = Quality::ALL.into_iter().find(|q| q.label() == name) {
                    s.quality = quality;
                }
            })
            .build(k, layer);
        line = line.child(picker);
    }
    line
}

fn menu(s: &Ui, key: &'static str, names: &[&str]) -> Select {
    Select::new(key, names)
        .appearance(SelectAppearance::Field)
        .press_on_return(true)
        .open(s.open_menu == Some(key))
        .on_toggle(move |s: &mut Ui| {
            s.open_menu = if s.open_menu == Some(key) {
                None
            } else {
                Some(key)
            };
        })
        .on_close(move |s: &mut Ui| {
            if s.open_menu == Some(key) {
                s.open_menu = None;
            }
        })
}

/// Small text that a screen reader hears from the control beside it.
fn note(words: &str, k: &Kit) -> El {
    text(words)
        .font(k.ty.ui_compact)
        .color(k.c.text_muted)
        .a11y_hidden()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{ElementInfo, Env, Key, KeyEvent, Mods, Runtime};
    use sona_core::Config;
    use std::cell::RefCell;
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::rc::Rc;

    type Sent = Rc<RefCell<Vec<Command>>>;

    fn config() -> Config {
        Config {
            output_dir: "Music".into(),
            template: "{title}.{ext}".into(),
            format: FormatPreset::M4a,
            quality: Quality::Best,
            search_site: SearchSite::YouTube,
            max_downloads: 3,
            proxy: String::new(),
            ytdlp_path: None,
            ffmpeg_path: None,
        }
    }

    fn window(setup: impl FnOnce(&mut Ui)) -> (Runtime<Ui>, Sent) {
        let sent = Sent::default();
        let log = sent.clone();
        let mut ui = Ui::new(config(), move |c| log.borrow_mut().push(c));
        setup(&mut ui);
        let env = Env {
            system_dark: true,
            scale: 1.0,
        };
        let mut rt = Runtime::new(
            ui,
            |s: &Ui, _| {
                let k = Kit::neutral(true);
                let mut layer = Vec::new();
                let bar = view(s, &k, &mut layer);
                rune_kit::root(col().w_full().h_full().padding(16.0).child(bar), layer)
            },
            (480.0, 420.0),
            env,
        );
        settle(&mut rt);
        (rt, sent)
    }

    fn settle(rt: &mut Runtime<Ui>) {
        for _ in 0..60 {
            rt.frame(1.0 / 60.0);
        }
    }

    fn all(rt: &Runtime<Ui>) -> Vec<ElementInfo> {
        rt.elements().into_iter().filter(|e| !e.exiting).collect()
    }

    fn click(rt: &mut Runtime<Ui>, role: &str, name: &str) {
        let r = rt.find_by_role(role, name).unwrap().rect;
        let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        settle(rt);
    }

    fn press(rt: &mut Runtime<Ui>, key: Key) {
        rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        settle(rt);
    }

    fn focus(rt: &mut Runtime<Ui>, key: &'static str) {
        rt.update(move |_, tx| tx.focus(key, true));
        settle(rt);
    }

    /// `Ui::submit` may still be a stub, whose panic also proves that it was called.
    fn submits(act: impl FnOnce(&mut Runtime<Ui>)) {
        let (mut rt, sent) = window(|s| s.input = rune::TextEdit::new("a song"));
        match catch_unwind(AssertUnwindSafe(|| act(&mut rt))) {
            Ok(()) => assert!(
                matches!(&sent.borrow()[..], [Command::Submit { text, .. }] if text == "a song")
            ),
            Err(panic) => assert_eq!(panic.downcast_ref::<&str>(), Some(&"not yet implemented")),
        }
    }

    #[test]
    fn enter_and_the_button_both_submit() {
        submits(|rt| {
            focus(rt, "input-link");
            press(rt, Key::Enter);
        });
        submits(|rt| click(rt, "button", "Download"));
        submits(|rt| {
            focus(rt, "input-download");
            press(rt, Key::Enter);
        });
    }

    #[test]
    fn links_pasted_on_separate_lines_stay_apart() {
        let (mut rt, _) = window(|_| {});
        focus(&mut rt, "input-link");
        rt.paste("https://a.example/1\r\nhttps://b.example/2\nhttps://c.example/3");
        settle(&mut rt);
        let links: Vec<_> = rt.state.input.text.split_whitespace().collect();
        assert_eq!(
            links,
            [
                "https://a.example/1",
                "https://b.example/2",
                "https://c.example/3"
            ]
        );
    }

    #[test]
    fn formats_without_a_bitrate_hide_the_quality() {
        let (mut rt, sent) = window(|_| {});
        for format in FormatPreset::ALL {
            click(&mut rt, "radio", format.label());
            assert_eq!(rt.state.format, format);
            let shown = all(&rt)
                .iter()
                .any(|e| e.key.as_deref() == Some("input-quality-trigger"));
            assert_eq!(shown, format.has_quality(), "{format:?}");
        }
        assert!(sent.borrow().is_empty());
        assert_eq!(rt.state.config, config());
    }

    #[test]
    fn quality_is_picked_by_keyboard() {
        let (mut rt, sent) = window(|_| {});
        focus(&mut rt, "input-quality-trigger");
        press(&mut rt, Key::Enter);
        assert_eq!(rt.state.open_menu, Some(QUALITY));
        press(&mut rt, Key::Down);
        press(&mut rt, Key::Enter);
        assert_eq!(rt.state.quality, Quality::Kbps320);
        assert_eq!(rt.state.open_menu, None);
        assert!(sent.borrow().is_empty());
        assert_eq!(rt.state.config, config());

        press(&mut rt, Key::Enter);
        press(&mut rt, Key::Escape);
        assert_eq!(rt.state.open_menu, None);
    }

    #[test]
    fn a_new_search_site_is_saved_once() {
        let (mut rt, sent) = window(|_| {});
        for _ in 0..2 {
            focus(&mut rt, "input-site-trigger");
            press(&mut rt, Key::Enter);
            click(&mut rt, "option", "SoundCloud");
        }
        let saved = Config {
            search_site: SearchSite::SoundCloud,
            ..config()
        };
        assert_eq!(*sent.borrow(), [Command::SaveConfig(saved)]);
    }

    #[test]
    fn looking_up_is_shown_in_words() {
        let shown = |resolving| {
            let (rt, _) = window(|s| s.resolving = resolving);
            all(&rt)
                .iter()
                .any(|e| e.text.as_deref() == Some("Looking up..."))
        };
        assert!(shown(true));
        assert!(!shown(false));
    }

    #[test]
    fn everything_fits_the_smallest_window() {
        let (rt, _) = window(|s| {
            s.resolving = true;
            s.config.search_site = SearchSite::SoundCloud;
            s.quality = Quality::Kbps320;
        });
        for e in all(&rt) {
            let [x, _, w, _] = e.rect;
            assert!(x >= 0.0 && x + w <= 480.5, "{}: {:?}", e.path, e.rect);
        }
    }
}
