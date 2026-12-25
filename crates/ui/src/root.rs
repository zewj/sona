//! Puts the screens together and handles keyboard shortcuts.

use crate::{Screen, Ui, banner, history, input, queue, results, settings, theme};
use rune::{Cx, El, Key, KeyEvent, ScrollSpec, Tx, col, row};
use rune_kit::{Kit, SegmentedControl};
use sona_core::Command;

const TABS: [(Screen, &str, &str, &str); 3] = [
    (Screen::Queue, "Downloads", "root-tab-queue", "mod+1"),
    (Screen::History, "History", "root-tab-history", "mod+2"),
    (Screen::Settings, "Settings", "root-tab-settings", "mod+3"),
];

pub fn view(s: &Ui, cx: &mut Cx<Ui>) -> El {
    let k = theme::kit(cx.system_dark());
    let mut layer = Vec::new();
    let banner = banner::view(s, k, &mut layer);
    let screen = match s.screen {
        Screen::Queue => {
            let input = input::view(s, k, &mut layer);
            let results = s.search.is_some().then(|| results::view(s, k, &mut layer));
            // The empty list only says how to start, which is noise under results.
            let queue =
                (results.is_none() || !s.jobs.is_empty()).then(|| queue::view(s, k, &mut layer));
            queue_screen(k, input, results, queue)
        }
        Screen::History => history::view(s, k, &mut layer),
        Screen::Settings => settings::view(s, k, &mut layer),
    };
    let page = page(s.screen, k, banner, screen, banner::versions(s, k));
    rune_kit::root(closes_on_escape(s, page), layer)
}

/// A focused text box takes Escape before `on_key` does, but after `on_escape`.
fn closes_on_escape(s: &Ui, page: El) -> El {
    if s.open_menu.is_some() {
        page.on_escape(|s: &mut Ui, _| s.open_menu = None)
    } else if s.screen == Screen::Queue && s.search.is_some() {
        page.on_escape(|s: &mut Ui, _| s.search = None)
    } else {
        page
    }
}

/// Header, banner and footer keep their height. The screen gets the rest and scrolls inside it.
fn page(current: Screen, k: &Kit, banner: El, screen: El, footer: El) -> El {
    col()
        .fill(k.c.bg_base)
        .child(row().w_full().px(16.0).py(8.0).child(tabs(current, k)))
        .child(col().w_full().px(16.0).child(banner))
        .child(
            col()
                .key("root-screen")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .child(screen.grow(1.0).min_h(0.0)),
        )
        .child(
            col()
                .key("root-footer")
                .w_full()
                .px(16.0)
                .py(6.0)
                .child(footer),
        )
}

fn queue_screen(k: &Kit, input: El, results: Option<El>, queue: Option<El>) -> El {
    let results = results.map(|results| {
        let content = col().w_full().px(16.0).pb(8.0).child(results);
        k.scroll_bar(
            col()
                .key("root-results")
                .w_full()
                .shrink()
                .min_h(0.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(content),
        )
    });
    // In a short window the results give way until the list has room for its header and one row.
    let queue = queue.map(|queue| queue.grow(1.0).min_h(110.0));
    col()
        .w_full()
        .child(col().w_full().px(16.0).py(8.0).child(input))
        .children(results)
        .children(queue)
}

fn tabs(current: Screen, k: &Kit) -> El {
    let mut tabs = SegmentedControl::new(
        &TABS.map(|(_, name, ..)| name),
        TABS.iter().position(|(screen, ..)| *screen == current),
    )
    .key("root-tabs")
    .label("Screens")
    .as_tabs()
    .fit();
    for (i, (_, _, key, shortcut)) in TABS.into_iter().enumerate() {
        tabs = tabs
            .segment_key(i, key)
            .shortcut(i, shortcut)
            .controls(i, "root-screen");
    }
    tabs.on_pick(|s: &mut Ui, i, _: &mut Tx| show(s, TABS[i].0))
        .build(k)
}

fn show(s: &mut Ui, screen: Screen) {
    // Opening settings again would throw away unsaved edits.
    if s.screen == screen {
        return;
    }
    s.open_menu = None;
    match screen {
        Screen::Settings => s.open_settings(),
        // Asks again so files moved since then are marked.
        Screen::History => s.send(Command::SearchHistory(s.history_search.text.clone())),
        Screen::Queue => {}
    }
    s.screen = screen;
}

/// Window shortcuts, for `AppSpec::on_key`. Returns whether the key was used.
pub fn on_key(s: &mut Ui, event: &KeyEvent, _: &mut Tx) -> bool {
    if event.mods.shift || event.mods.alt {
        return false;
    }
    match event.key {
        Key::Command('l') => {
            show(s, Screen::Queue);
            s.open_menu = None;
            s.input.set_selection(0, s.input.text.len());
            s.input.focused = true;
        }
        Key::Command('1') => show(s, Screen::Queue),
        Key::Command('2') => show(s, Screen::History),
        Key::Command('3' | ',') => show(s, Screen::Settings),
        Key::Escape if s.screen != Screen::Queue => show(s, Screen::Queue),
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{AppSpec, Env, Mods, Runtime, el, text};
    use rune_kit::TextInput;
    use sona_core::{Config, FormatPreset, Quality, SearchSite};

    const SMALLEST: (f32, f32) = (480.0, 420.0);

    fn ui() -> Ui {
        let config = Config {
            output_dir: "Music".into(),
            template: "{title}.{ext}".into(),
            format: FormatPreset::M4a,
            quality: Quality::Best,
            search_site: SearchSite::YouTube,
            max_downloads: 3,
            proxy: String::new(),
            ytdlp_path: None,
            ffmpeg_path: None,
        };
        Ui::new(config, |_| {})
    }

    fn rows(key: &'static str) -> El {
        let rows = (0..30).map(|_| text("row").h(40.0));
        col().key(key).w_full().child(
            col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .children(rows),
        )
    }

    /// The real layout around stand-ins for the other views.
    fn stand_in(s: &Ui, _: &mut Cx<Ui>) -> El {
        let k = Kit::neutral(true);
        let screen = match s.screen {
            Screen::Queue => {
                let input = TextInput::new(&s.input)
                    .label("Link")
                    .on_edit(|s: &mut Ui| &mut s.input)
                    .build(&k);
                let input = col().h(110.0).child(input.key("link"));
                let results = s
                    .search
                    .is_some()
                    .then(|| el().key("results").w_full().h(320.0));
                queue_screen(&k, input, results, Some(rows("list")))
            }
            Screen::History => {
                let search = TextInput::new(&s.history_search)
                    .label("Search")
                    .on_edit(|s: &mut Ui| &mut s.history_search);
                rows("history").child(search.build(&k).key("history-link"))
            }
            Screen::Settings => rows("settings"),
        };
        let page = page(
            s.screen,
            &k,
            el().key("banner").w_full().h(40.0),
            screen,
            text("yt-dlp").key("versions"),
        );
        closes_on_escape(s, page)
    }

    fn start(state: Ui) -> Runtime<Ui> {
        let mut spec = AppSpec::without_init("Sona", SMALLEST, stand_in);
        spec.on_key = Some(on_key);
        let mut rt = spec
            .with_state(state)
            .headless_runtime(SMALLEST, Env::new(true, 1.0));
        rt.frame(0.0);
        rt
    }

    fn press(rt: &mut Runtime<Ui>, key: Key, mods: Mods) {
        rt.key(KeyEvent { key, mods });
        rt.frame(0.0);
    }

    fn command(rt: &mut Runtime<Ui>, c: char) {
        let mac = cfg!(target_os = "macos");
        press(
            rt,
            Key::Command(c),
            Mods {
                cmd: true,
                ctrl: !mac,
                logo: mac,
                ..Mods::default()
            },
        );
    }

    fn escape(rt: &mut Runtime<Ui>) {
        press(rt, Key::Escape, Mods::default());
    }

    /// Left, top, width and height.
    fn rect(rt: &Runtime<Ui>, key: &str) -> [f32; 4] {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("no {key}"))
            .rect
    }

    fn searching() -> Ui {
        let mut s = ui();
        s.search = Some(crate::state::Search {
            query: "sample".into(),
            results: Vec::new(),
        });
        s
    }

    #[test]
    fn everything_fits_the_smallest_window() {
        for screen in [Screen::Queue, Screen::History] {
            let mut s = ui();
            s.screen = screen;
            let rt = start(s);
            let (screen, footer, tabs) = (
                rect(&rt, "root-screen"),
                rect(&rt, "root-footer"),
                rect(&rt, "root-tabs"),
            );
            assert!(screen[3] > 200.0, "{screen:?}");
            assert!(
                (screen[1] + screen[3] - footer[1]).abs() < 0.5,
                "{screen:?} {footer:?}"
            );
            assert!(
                (footer[1] + footer[3] - SMALLEST.1).abs() < 0.5,
                "{footer:?}"
            );
            assert!(tabs[0] + tabs[2] <= SMALLEST.0);
        }
    }

    #[test]
    fn results_give_way_to_the_list() {
        let rt = start(searching());
        let (results, list, footer) = (
            rect(&rt, "root-results"),
            rect(&rt, "list"),
            rect(&rt, "root-footer"),
        );
        assert!(results[3] > 40.0 && results[3] < 320.0, "{results:?}");
        assert!(
            (list[1] - results[1] - results[3]).abs() < 0.5,
            "{results:?} {list:?}"
        );
        assert!((list[3] - 110.0).abs() < 0.5, "{list:?}");
        assert!(
            (list[1] + list[3] - footer[1]).abs() < 0.5,
            "{list:?} {footer:?}"
        );
    }

    #[test]
    fn tabs_switch_screens_by_pointer_and_keyboard() {
        let mut rt = start(ui());
        let (x, y) = rt.find("root-tab-history").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
        assert_eq!(rt.state.screen, Screen::History);
        press(&mut rt, Key::Left, Mods::default());
        press(&mut rt, Key::Text(" ".into()), Mods::default());
        assert_eq!(rt.state.screen, Screen::Queue);
    }

    #[test]
    fn shortcuts_work_while_typing() {
        let mut s = ui();
        s.input = rune::TextEdit::new("old text");
        let mut rt = start(s);
        command(&mut rt, '2');
        assert_eq!(rt.state.screen, Screen::History);
        command(&mut rt, 'l');
        assert_eq!(rt.state.screen, Screen::Queue);
        press(&mut rt, Key::Text("n".into()), Mods::default());
        assert_eq!(rt.state.input.text, "n");
        command(&mut rt, '2');
        assert_eq!(rt.state.screen, Screen::History);
        command(&mut rt, '1');
        assert_eq!(rt.state.screen, Screen::Queue);
        assert_eq!(rt.state.input.text, "n");
    }

    #[test]
    fn settings_shortcuts_keep_unsaved_edits() {
        for key in ['3', ','] {
            let mut rt = start(ui());
            command(&mut rt, key);
            assert_eq!(rt.state.screen, Screen::Settings);
            assert_eq!(rt.state.draft_template.text, "{title}.{ext}");
            rt.update(|s, _| s.draft.max_downloads = 7);
            command(&mut rt, key);
            assert_eq!(rt.state.draft.max_downloads, 7);
        }
    }

    #[test]
    fn escape_closes_the_menu_then_results_then_the_screen() {
        let mut rt = start(searching());
        command(&mut rt, 'l');
        rt.update(|s, _| s.open_menu = Some("menu"));
        rt.frame(0.0);
        escape(&mut rt);
        assert!(rt.state.open_menu.is_none() && rt.state.search.is_some());
        escape(&mut rt);
        assert!(rt.state.search.is_none());
        press(&mut rt, Key::Text("n".into()), Mods::default());
        assert_eq!(rt.state.input.text, "n", "the link box keeps focus");
        command(&mut rt, '2');
        let (x, y) = rt.find("history-link").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
        escape(&mut rt);
        assert_eq!(
            rt.state.screen,
            Screen::History,
            "the first press only leaves the text box"
        );
        escape(&mut rt);
        assert_eq!(rt.state.screen, Screen::Queue);
    }
}
