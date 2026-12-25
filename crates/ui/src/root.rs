//! The window: sidebar, ingest bar and the current screen, plus the keyboard shortcuts.

use crate::theme::{Theme, theme};
use crate::{Screen, Ui, banner, history, input, playlists, queue, results, settings, sidebar};
use rune::{Cx, El, Key, KeyEvent, ScrollSpec, Transition, Tx, col, el, row, text};
use sona_core::Command;

/// Below this width the sidebar shows only its icons.
const FOLDS_BELOW: f32 = 760.0;
/// Below this width the screens drop what isn't essential.
const NARROW_BELOW: f32 = 640.0;

pub fn view(s: &Ui, cx: &mut Cx<Ui>) -> El {
    let t = theme();
    let width = cx.window_width();
    let can_unfold = width >= FOLDS_BELOW;
    let folded = s.sidebar_folded || !can_unfold;
    let content = width
        - if folded {
            sidebar::NARROW
        } else {
            sidebar::WIDE
        };
    let narrow = content < NARROW_BELOW;

    let mut layer = Vec::new();
    let screen = match s.screen {
        Screen::Queue if s.search.is_some() => with_results(s, t, narrow),
        Screen::Queue => queue::view(s, t, narrow),
        Screen::History => history::view(s, t, narrow),
        Screen::Playlists => playlists::view(s, t, narrow),
        Screen::Settings => settings::view(s, t, &mut layer),
    };
    let ingest = (s.screen != Screen::Settings).then(|| {
        col()
            .w_full()
            .px(t.space.lg)
            .pt(t.space.lg)
            .child(input::view(s, t, narrow, &mut layer))
    });
    let main = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h_full()
        .children(ingest)
        .child(banner::view(s, t))
        .child(
            col()
                .key("root-screen")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .child(screen.grow(1.0).min_h(0.0)),
        );
    let page = row()
        .w_full()
        .h_full()
        .fill(t.c.canvas)
        .child(sidebar::view(s, t, folded, can_unfold))
        .child(main);
    if let Some((words, _)) = &s.toast {
        layer.push(toast(t, words, cx.window_size()));
    }
    takes_links(rune_kit::root(closes_on_escape(s, page), layer))
}

/// In a short window the results give way until the queue has room for its header and one row.
fn with_results(s: &Ui, t: &'static Theme, narrow: bool) -> El {
    let results = results::view(s, t, narrow);
    if s.jobs.is_empty() && s.search.as_ref().is_some_and(|s| s.results.is_empty()) {
        return results;
    }
    let results = t.kit.scroll_bar(
        col()
            .key("root-results")
            .w_full()
            .shrink()
            .min_h(0.0)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(results),
    );
    let queue = (!s.jobs.is_empty()).then(|| queue::view(s, t, narrow).min_h(140.0));
    col().w_full().child(results).children(queue)
}

fn toast(t: &Theme, words: &str, (width, height): (f32, f32)) -> El {
    let toast = row()
        .key("toast")
        .role("status")
        .label(words)
        .h(36.0)
        .px(t.space.lg)
        .gap(t.space.sm)
        .center_y()
        .radius(t.radius.control)
        .fill(t.c.card)
        .border(1.0, t.c.hairline_strong)
        .transition(Transition::offset(0.0, 12.0))
        .child(el().size(6.0, 6.0).radius(3.0).fill(t.c.accent))
        .child(text(words).font(t.ty.label).color(t.c.text));
    row()
        .absolute(0.0, height - 36.0 - t.space.xl)
        .w(width)
        .justify_center()
        .child(toast)
}

/// Links dropped or pasted anywhere go through the ingest bar.
fn takes_links(page: El) -> El {
    page.on_paste(|s: &mut Ui, words, tx| {
        show(s, Screen::Queue, tx);
        s.input = rune::TextEdit::new(words.trim());
        tx.focus_when_shown(input::LINK, false);
    })
    .on_drop_text(|s: &mut Ui, words, _| {
        s.dropping = false;
        s.input = rune::TextEdit::new(words.trim());
        s.submit();
    })
    .on_drop_hover(|s: &mut Ui, over, _| s.dropping = over)
}

/// A focused text box takes Escape before `on_key` does, but after `on_escape`.
fn closes_on_escape(s: &Ui, page: El) -> El {
    if s.open_menu.is_some() {
        page.on_escape(|s: &mut Ui, _| s.open_menu = None)
    } else if s.screen != Screen::Settings && !s.input.text.is_empty() {
        page.on_escape(|s: &mut Ui, _| s.input.clear())
    } else if s.screen == Screen::Queue && s.search.is_some() {
        page.on_escape(|s: &mut Ui, _| s.search = None)
    } else {
        page
    }
}

pub fn show(s: &mut Ui, screen: Screen, _: &mut Tx) {
    // Opening settings again would throw away unsaved edits.
    if s.screen == screen {
        return;
    }
    s.open_menu = None;
    match screen {
        Screen::Settings => s.open_settings(),
        // Asks again so files moved since then are marked.
        Screen::History => s.send(Command::SearchHistory(s.history_search.text.clone())),
        Screen::Playlists => s.send(Command::SearchHistory(String::new())),
        Screen::Queue => {}
    }
    s.screen = screen;
}

/// Window shortcuts, for `AppSpec::on_key`. Returns whether the key was used.
pub fn on_key(s: &mut Ui, event: &KeyEvent, tx: &mut Tx) -> bool {
    if event.mods.alt {
        return false;
    }
    match &event.key {
        Key::Command('l') => ingest(s, tx),
        // Typing in a text box never gets here.
        Key::Text(typed) if typed == "/" => ingest(s, tx),
        Key::Command('1') => show(s, Screen::Queue, tx),
        Key::Command('2') => show(s, Screen::History, tx),
        Key::Command('3') => show(s, Screen::Playlists, tx),
        Key::Command('4' | ',') => show(s, Screen::Settings, tx),
        Key::Command('b') => s.sidebar_folded = !s.sidebar_folded,
        Key::Escape if s.screen != Screen::Queue => show(s, Screen::Queue, tx),
        _ => return false,
    }
    true
}

fn ingest(s: &mut Ui, tx: &mut Tx) {
    if s.screen == Screen::Settings {
        show(s, Screen::Queue, tx);
    }
    s.open_menu = None;
    s.input.set_selection(0, s.input.text.len());
    tx.focus_when_shown(input::LINK, false);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::banner::tests::ui;
    use crate::state::Search;
    use rune::{AppSpec, Env, Mods, Runtime, TextEdit};
    use sona_core::{
        DownloadJob, FormatPreset, JobRequest, JobStatus, MediaMetadata, Quality, ToolStatus,
    };
    use std::{cell::RefCell, rc::Rc};

    const SMALLEST: (f32, f32) = (480.0, 420.0);
    const WIDE: (f32, f32) = (1040.0, 720.0);

    type Sent = Rc<RefCell<Vec<Command>>>;

    fn start(size: (f32, f32), setup: impl FnOnce(&mut Ui)) -> (Runtime<Ui>, Sent) {
        let (mut state, sent) = ui();
        state.tools = ToolStatus::Ready {
            ytdlp: "1".into(),
            ffmpeg: "2".into(),
            warning: None,
        };
        setup(&mut state);
        let mut spec = AppSpec::without_init("Sona", size, view);
        spec.on_key = Some(on_key);
        spec.poll = Some(Ui::poll);
        let mut rt = spec
            .with_state(state)
            .headless_runtime(size, Env::new(true, 1.0));
        settle(&mut rt);
        (rt, sent)
    }

    fn settle(rt: &mut Runtime<Ui>) {
        for _ in 0..40 {
            rt.frame(1.0 / 60.0);
        }
    }

    fn press(rt: &mut Runtime<Ui>, key: Key) {
        rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        settle(rt);
    }

    fn command(rt: &mut Runtime<Ui>, c: char) {
        let mac = cfg!(target_os = "macos");
        rt.key(KeyEvent {
            key: Key::Command(c),
            mods: Mods {
                cmd: true,
                ctrl: !mac,
                logo: mac,
                ..Mods::default()
            },
        });
        settle(rt);
    }

    fn click(rt: &mut Runtime<Ui>, key: &str) {
        rt.click(key);
        settle(rt);
    }

    /// Left, top, width and height.
    fn rect(rt: &Runtime<Ui>, key: &str) -> [f32; 4] {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("no {key}"))
            .rect
    }

    fn assert_near(got: f32, want: f32) {
        assert!((got - want).abs() < 0.5, "{got} is not {want}");
    }

    fn shows(rt: &Runtime<Ui>, key: &str) -> bool {
        rt.elements()
            .iter()
            .any(|e| !e.exiting && e.key.as_deref() == Some(key))
    }

    fn media(n: u32) -> MediaMetadata {
        MediaMetadata {
            url: format!("https://youtu.be/{n}"),
            title: Some(format!("Song {n}")),
            ..Default::default()
        }
    }

    fn searching(s: &mut Ui) {
        s.search = Some(Search {
            query: "sample".into(),
            results: (0..5).map(media).collect(),
        });
        s.jobs = vec![DownloadJob {
            id: 1,
            request: JobRequest {
                media: media(9),
                format: FormatPreset::Mp3,
                quality: Quality::Best,
            },
            status: JobStatus::Waiting,
        }];
    }

    #[test]
    fn every_screen_stays_inside_the_window_and_is_accessible() {
        for size in [SMALLEST, (720.0, 500.0), WIDE] {
            for (name, fill) in crate::scenes::SCENES {
                let (rt, _) = start(size, fill);
                let screen = rect(&rt, "root-screen");
                assert!(screen[3] > 150.0, "{name} at {size:?}: {screen:?}");
                for e in rt.elements() {
                    let [x, _, w, _] = e.rect;
                    let scrolls = e.single_line_scroll != 0.0 || e.role == "textbox";
                    assert!(
                        scrolls || (x >= -0.5 && x + w <= size.0 + 0.5),
                        "{name} at {size:?}: {} is at {:?}",
                        e.path,
                        e.rect
                    );
                }
                let audit = rt.a11y_audit();
                assert!(audit.is_empty(), "{name} at {size:?}: {audit:?}");
            }
        }
    }

    #[test]
    fn results_give_way_to_the_queue() {
        let (rt, _) = start(SMALLEST, searching);
        let (results, queue) = (rect(&rt, "root-results"), rect(&rt, "queue"));
        assert!(results[3] > 60.0, "{results:?}");
        assert!((queue[3] - 140.0).abs() < 0.5, "{queue:?}");
        assert!((queue[1] + queue[3] - SMALLEST.1).abs() < 0.5, "{queue:?}");
        // With room to spare nothing is cut off.
        let (rt, _) = start(WIDE, searching);
        let last = rect(&rt, "results-item-4");
        assert!(last[1] + last[3] <= rect(&rt, "queue")[1], "{last:?}");
    }

    #[test]
    fn the_sidebar_switches_screens_and_folds() {
        let (mut rt, sent) = start(WIDE, |_| {});
        for (key, screen) in [
            ("nav-library", Screen::History),
            ("nav-playlists", Screen::Playlists),
            ("nav-settings", Screen::Settings),
            ("nav-queue", Screen::Queue),
        ] {
            click(&mut rt, key);
            assert_eq!(rt.state.screen, screen);
        }
        assert_eq!(
            *sent.borrow(),
            [
                Command::SearchHistory(String::new()),
                Command::SearchHistory(String::new())
            ]
        );
        assert_near(rect(&rt, "sidebar")[2], sidebar::WIDE);
        click(&mut rt, "nav-fold");
        assert_near(rect(&rt, "sidebar")[2], sidebar::NARROW);
        click(&mut rt, "nav-library");
        assert_eq!(rt.state.screen, Screen::History);
        command(&mut rt, 'b');
        assert_near(rect(&rt, "sidebar")[2], sidebar::WIDE);
        // A small window folds it without forgetting the choice.
        let (rt, _) = start(SMALLEST, |_| {});
        assert_near(rect(&rt, "sidebar")[2], sidebar::NARROW);
        assert!(!shows(&rt, "nav-fold"));
    }

    #[test]
    fn the_engine_pill_opens_its_settings() {
        let (mut rt, _) = start(SMALLEST, |_| {});
        click(&mut rt, "nav-engine");
        assert_eq!(rt.state.screen, Screen::Settings);
        let check = rt.elements().into_iter().find(|e| e.focused).unwrap();
        assert_eq!(check.key.as_deref(), Some("settings-tools-check"));
        let visible = check.visible;
        assert!(visible[3] > 10.0, "it is scrolled into view: {visible:?}");
    }

    #[test]
    fn slash_reaches_the_box_but_can_still_be_typed() {
        let (mut rt, _) = start(WIDE, |s| s.screen = Screen::History);
        press(&mut rt, Key::Text("/".into()));
        assert_eq!(rt.state.input.text, "");
        press(&mut rt, Key::Text("a".into()));
        press(&mut rt, Key::Text("/".into()));
        assert_eq!(rt.state.input.text, "a/");
    }

    #[test]
    fn pasting_anywhere_fills_the_box_and_enter_queues() {
        let (mut rt, sent) = start(WIDE, |s| s.screen = Screen::Playlists);
        rt.paste("https://youtu.be/abc\n");
        settle(&mut rt);
        assert_eq!(rt.state.input.text, "https://youtu.be/abc");
        assert_eq!(rt.state.screen, Screen::Queue);
        assert!(shows(&rt, "input-source"));
        press(&mut rt, Key::Enter);
        assert!(
            matches!(&sent.borrow()[..], [Command::Submit { text, .. }] if text == "https://youtu.be/abc")
        );
        assert_eq!(rt.state.input.text, "");
    }

    #[test]
    fn shortcuts_work_while_typing() {
        let (mut rt, _) = start(WIDE, |s| s.input = TextEdit::new("old text"));
        command(&mut rt, '2');
        assert_eq!(rt.state.screen, Screen::History);
        command(&mut rt, 'l');
        press(&mut rt, Key::Text("n".into()));
        assert_eq!(rt.state.input.text, "n", "the old text was selected");
        for (key, screen) in [
            ('3', Screen::Playlists),
            ('4', Screen::Settings),
            ('1', Screen::Queue),
        ] {
            command(&mut rt, key);
            assert_eq!(rt.state.screen, screen);
        }
        assert_eq!(rt.state.input.text, "n");
    }

    #[test]
    fn settings_shortcuts_keep_unsaved_edits() {
        for key in ['4', ','] {
            let (mut rt, _) = start(WIDE, |_| {});
            command(&mut rt, key);
            assert_eq!(rt.state.draft_template.text, "{title}.{ext}");
            rt.update(|s, _| s.draft.max_downloads = 7);
            command(&mut rt, key);
            assert_eq!(rt.state.draft.max_downloads, 7);
        }
    }

    #[test]
    fn escape_closes_one_thing_at_a_time() {
        let (mut rt, _) = start(WIDE, |s| {
            searching(s);
            s.input = TextEdit::new("text");
        });
        command(&mut rt, 'l');
        rt.update(|s, _| s.open_menu = Some("menu"));
        settle(&mut rt);
        press(&mut rt, Key::Escape);
        assert!(rt.state.open_menu.is_none() && rt.state.input.text == "text");
        press(&mut rt, Key::Escape);
        assert!(rt.state.input.text.is_empty() && rt.state.search.is_some());
        press(&mut rt, Key::Escape);
        assert!(rt.state.search.is_none());
        press(&mut rt, Key::Text("n".into()));
        assert_eq!(rt.state.input.text, "n", "the box keeps focus");
    }

    #[test]
    fn a_toast_goes_away_by_itself() {
        let (mut rt, _) = start(WIDE, |_| {});
        rt.update(|s, tx| s.say("Added", tx));
        settle(&mut rt);
        assert!(shows(&rt, "toast"));
        for _ in 0..200 {
            rt.frame(1.0 / 60.0);
        }
        assert!(!shows(&rt, "toast"));
    }
}
