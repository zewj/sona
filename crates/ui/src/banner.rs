//! Problems that belong to no single song, and the state of yt-dlp and ffmpeg.

use crate::Ui;
use crate::theme::Theme;
use rune::{El, Transition, col, row, text};
use rune_kit::{Button, Callout, Kit, Spinner};
use sona_core::{Command, ToolStatus};

pub fn view(s: &Ui, t: &Theme) -> El {
    let k = &t.kit;
    let problem = s.problem.as_ref().map(|message| {
        let dismiss = Button::new("Dismiss")
            .on_press(|s: &mut Ui| s.problem = None)
            .build(k)
            .key("banner-dismiss");
        error(k, message, dismiss).key("banner-problem")
    });
    let tools = match &s.tools {
        ToolStatus::Ready { .. } => None,
        ToolStatus::Working(message) => Some(working(t, message)),
        ToolStatus::Failed(message) => {
            let retry = Button::new("Try again")
                .on_press(|s: &mut Ui| s.send(Command::RetryTools))
                .build(k)
                .key("banner-retry");
            Some(error(k, message, retry).key("banner-tools-failed"))
        }
    };
    let shown: Vec<El> = problem
        .into_iter()
        .chain(tools)
        .map(|line| line.transition(Transition::opacity()))
        .collect();
    // Always present, so it can fold away instead of vanishing.
    col()
        .w_full()
        .animated_height_auto(!shown.is_empty(), t.motion.panel)
        .children((!shown.is_empty()).then(|| {
            col()
                .key("banner")
                .w_full()
                .px(t.space.lg)
                .pt(t.space.md)
                .gap(t.space.sm)
                .children(shown)
        }))
}

fn error(k: &Kit, message: &str, action: El) -> El {
    Callout::danger()
        .role("alert")
        .label(message)
        .description(message)
        .wrap_anywhere()
        .trailing(action)
        .build(k)
}

fn working(t: &Theme, message: &str) -> El {
    row()
        .key("banner-working")
        .role("status")
        .label(message)
        .w_full()
        .gap(t.space.sm)
        .center_y()
        .child(
            Spinner::new()
                .size(14.0)
                .color(t.c.accent)
                .build(&t.kit)
                .a11y_hidden(),
        )
        .child(
            text(message)
                .font(t.ty.small)
                .color(t.c.text_secondary)
                .wrap()
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        )
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use rune::{Cx, Env, Runtime};
    use sona_core::{Config, FormatPreset, Quality, SearchSite};
    use std::{cell::RefCell, rc::Rc};

    pub(crate) fn ui() -> (Ui, Rc<RefCell<Vec<Command>>>) {
        let sent = Rc::new(RefCell::new(Vec::new()));
        let log = sent.clone();
        let config = Config {
            output_dir: "Music".into(),
            template: "{title}.{ext}".into(),
            format: FormatPreset::M4a,
            quality: Quality::Best,
            search_site: SearchSite::YouTube,
            max_downloads: 2,
            proxy: String::new(),
            ytdlp_path: None,
            ffmpeg_path: None,
        };
        (
            Ui::new(config, move |command| log.borrow_mut().push(command)),
            sent,
        )
    }

    fn app(s: &Ui, _: &mut Cx<Ui>) -> El {
        col().w_full().child(view(s, crate::theme::theme()))
    }

    fn runtime(
        tools: ToolStatus,
        problem: Option<&str>,
    ) -> (Runtime<Ui>, Rc<RefCell<Vec<Command>>>) {
        let (mut s, sent) = ui();
        s.tools = tools;
        s.problem = problem.map(Into::into);
        let mut rt = Runtime::new(s, app, (480.0, 420.0), Env::new(true, 1.0));
        rt.frame(0.0);
        for e in rt.elements() {
            assert!(
                e.rect[0] >= 0.0 && e.rect[0] + e.rect[2] <= 480.5,
                "{} is at {:?}",
                e.path,
                e.rect
            );
        }
        assert!(rt.a11y_audit().is_empty(), "{:?}", rt.a11y_audit());
        (rt, sent)
    }

    fn ready(warning: Option<&str>) -> ToolStatus {
        ToolStatus::Ready {
            ytdlp: "2026.12.12".into(),
            ffmpeg: "9.1".into(),
            warning: warning.map(Into::into),
        }
    }

    fn press(rt: &mut Runtime<Ui>, key: &str) {
        let (x, y) = rt.find(key).unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
    }

    fn role_and_name(rt: &Runtime<Ui>, key: &str) -> (&'static str, String) {
        let els = rt.elements();
        let e = els.iter().find(|e| e.key.as_deref() == Some(key)).unwrap();
        (e.role, e.accessible_name.clone().unwrap())
    }

    #[test]
    fn a_problem_is_an_alert_until_dismissed() {
        let long = format!("Could not open {}", "x".repeat(300));
        let (mut rt, _) = runtime(ready(None), Some(&long));
        assert_eq!(role_and_name(&rt, "banner-problem"), ("alert", long));
        press(&mut rt, "banner-dismiss");
        assert_eq!(rt.state.problem, None);
        assert!(rt.find("banner").is_none());
    }

    #[test]
    fn failed_tools_can_be_tried_again() {
        let (mut rt, sent) = runtime(ToolStatus::Failed("Check your connection.".into()), None);
        assert_eq!(
            role_and_name(&rt, "banner-tools-failed"),
            ("alert", "Check your connection.".into())
        );
        press(&mut rt, "banner-retry");
        assert_eq!(*sent.borrow(), [Command::RetryTools]);
    }

    #[test]
    fn working_is_a_polite_status() {
        let (rt, _) = runtime(ToolStatus::Working("Downloading ffmpeg".into()), None);
        assert_eq!(
            role_and_name(&rt, "banner-working"),
            ("status", "Downloading ffmpeg".into())
        );
    }

    #[test]
    fn nothing_shows_while_all_is_well() {
        let (rt, _) = runtime(ready(Some("yt-dlp is out of date.")), None);
        assert!(rt.find("banner").is_none());
    }
}
