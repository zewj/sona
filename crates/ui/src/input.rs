//! The ingest bar: paste a link or search, pick a format, add.

use crate::Ui;
use crate::components::{format_pill, icon_chip, icons};
use crate::source::{Typed, typed};
use crate::theme::Theme;
use rune::{El, Transition, col, icon, row, spacer};
use rune_kit::{Button, ButtonVariant, Spinner, TextArea};
use sona_core::{Command, FormatPreset, Quality, SearchSite};

const FORMAT: &str = "input-format";
const QUALITY: &str = "input-quality";
const SITE: &str = "input-site";
pub const LINK: &str = "input-link";
const SITES: [(SearchSite, &str); 2] = [
    (SearchSite::YouTube, "YouTube"),
    (SearchSite::SoundCloud, "SoundCloud"),
];

/// `narrow` moves the pickers below the box. `layer` takes open drop-down lists.
pub fn view(s: &Ui, t: &Theme, narrow: bool, layer: &mut Vec<El>) -> El {
    // A single-line box deletes line breaks, which would run pasted links together.
    let link = TextArea::new(&s.input)
        .label("Link or search")
        .placeholder("Paste a link, playlist, or search tracks...")
        .auto_grow(1, 4)
        .width(None)
        .on_edit(|s: &mut Ui| &mut s.input)
        .on_submit(|s: &mut Ui, _| s.submit())
        .plain()
        .build(&t.kit)
        .key(LINK);
    let line = row()
        .w_full()
        .gap(t.space.xs)
        .center_y()
        .child(badge(s, t, layer))
        .child(col().grow(1.0).shrink().min_w(0.0).child(link));
    let bar = col()
        .key("input")
        .w_full()
        .px(t.space.sm)
        .py(t.space.sm)
        .gap(t.space.sm)
        .fill(t.c.panel)
        .radius(t.radius.card)
        // The edge of a field needs more contrast than a divider.
        .border(1.0, if s.dropping { t.c.accent } else { t.c.faint })
        .focus_within_ring(1.0, 0.0, t.c.accent);
    if narrow {
        bar.child(line).child(
            pickers(s, t, layer)
                .w_full()
                .child(spacer())
                .child(add(s, t)),
        )
    } else {
        bar.child(
            line.child(pickers(s, t, layer))
                .child(add(s, t).ml(t.space.xs)),
        )
    }
}

/// What the box holds: the link's site, the site to search on, or nothing yet.
fn badge(s: &Ui, t: &Theme, layer: &mut Vec<El>) -> El {
    let slot = row().h(28.0).pl(t.space.xs).center_y();
    if s.resolving {
        return slot
            .key("input-resolving")
            .role("status")
            .label("Looking up...")
            .px(t.space.sm)
            .child(
                Spinner::new()
                    .size(16.0)
                    .color(t.c.accent)
                    .build(&t.kit)
                    .a11y_hidden(),
            );
    }
    match typed(&s.input.text) {
        Typed::Links { source, count } => {
            let mut chip = row()
                .key("input-source")
                .role("status")
                .label(format!("{} link", source.label()))
                .h(28.0)
                .px(t.space.sm)
                .gap(6.0)
                .center_y()
                .radius(t.radius.cover)
                .fill(t.c.card)
                .border(1.0, t.c.hairline_strong)
                .transition(Transition::scale(0.9))
                .child(icon_chip(t, source));
            if count > 1 {
                chip = chip.child(
                    rune::text(format!("+{}", count - 1))
                        .font(t.ty.number)
                        .color(t.c.text_secondary),
                );
            }
            slot.child(chip)
        }
        Typed::Words => slot.child(site(s, t, layer)),
        Typed::Unusable => slot
            .child(icon(&icons::SEARCH, 16.0).color(t.c.text_muted))
            .a11y_hidden(),
    }
}

fn site(s: &Ui, t: &Theme, layer: &mut Vec<El>) -> El {
    let current = SITES.iter().find(|(site, _)| *site == s.config.search_site);
    let names = SITES.map(|(_, name)| name);
    format_pill(s, SITE, "Search on", &names, current.map_or("", |(_, n)| n))
        .width(116.0)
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
        .build(&t.kit, layer)
}

fn pickers(s: &Ui, t: &Theme, layer: &mut Vec<El>) -> El {
    let names = FormatPreset::ALL.map(FormatPreset::label);
    let format = format_pill(s, FORMAT, "Format", &names, s.format.label())
        .width(88.0)
        .on_choose(|s: &mut Ui, name: &str, _| {
            s.open_menu = None;
            if let Some(format) = FormatPreset::ALL.into_iter().find(|f| f.label() == name) {
                s.format = format;
            }
        })
        .build(&t.kit, layer);
    let line = row().gap(t.space.sm).center_y().child(format);
    if !s.format.has_quality() {
        return line;
    }
    let names = Quality::ALL.map(Quality::label);
    line.child(
        format_pill(s, QUALITY, "Quality", &names, s.quality.label())
            .width(104.0)
            .on_choose(|s: &mut Ui, name: &str, _| {
                s.open_menu = None;
                if let Some(quality) = Quality::ALL.into_iter().find(|q| q.label() == name) {
                    s.quality = quality;
                }
            })
            .build(&t.kit, layer),
    )
}

fn add(s: &Ui, t: &Theme) -> El {
    let label = match typed(&s.input.text) {
        Typed::Words => "Search",
        _ => "Add",
    };
    Button::new(label)
        .variant(ButtonVariant::Submit)
        .press_on_return(true)
        .on_press(|s: &mut Ui| s.submit())
        .build(&t.kit)
        .key("input-add")
        .min_w(72.0)
        .h(30.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::theme;
    use rune::{ElementInfo, Env, Key, KeyEvent, Mods, Runtime};
    use sona_core::Config;
    use std::cell::RefCell;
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
                let mut layer = Vec::new();
                let bar = view(s, theme(), false, &mut layer);
                rune_kit::root(col().w_full().h_full().padding(16.0).child(bar), layer)
            },
            (800.0, 420.0),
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

    fn submits(act: impl FnOnce(&mut Runtime<Ui>)) {
        let (mut rt, sent) = window(|s| s.input = rune::TextEdit::new("a song"));
        act(&mut rt);
        assert!(matches!(&sent.borrow()[..], [Command::Submit { text, .. }] if text == "a song"));
    }

    #[test]
    fn enter_and_the_button_both_submit() {
        submits(|rt| {
            focus(rt, "input-link");
            press(rt, Key::Enter);
        });
        submits(|rt| click(rt, "button", "Search"));
        submits(|rt| {
            focus(rt, "input-add");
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
            focus(&mut rt, "input-format-trigger");
            press(&mut rt, Key::Enter);
            click(&mut rt, "option", format.label());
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
        let (mut rt, sent) = window(|s| s.input = rune::TextEdit::new("a song"));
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
                .any(|e| e.accessible_name.as_deref() == Some("Looking up..."))
        };
        assert!(shown(true));
        assert!(!shown(false));
    }
}
