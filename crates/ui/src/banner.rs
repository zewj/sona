//! Tool status, and problems that belong to no single job.

use crate::Ui;
use rune::{El, col, el, row, text};
use rune_kit::{Button, Callout, Kit, Spinner};
use sona_core::{Command, ToolStatus};

/// `layer` takes anything that floats above the window, such as open drop-down lists.
pub fn view(s: &Ui, k: &Kit, _layer: &mut Vec<El>) -> El {
    let problem = s.problem.as_ref().map(|message| {
        let dismiss = Button::new("Dismiss")
            .on_press(|s: &mut Ui| s.problem = None)
            .build(k)
            .key("banner-dismiss");
        error(k, message, dismiss).key("banner-problem")
    });
    let tools = match &s.tools {
        ToolStatus::Ready { .. } => None,
        ToolStatus::Working(message) => Some(working(k, message)),
        ToolStatus::Failed(message) => {
            let retry = Button::new("Try again")
                .on_press(|s: &mut Ui| s.send(Command::RetryTools))
                .build(k)
                .key("banner-retry");
            Some(error(k, message, retry).key("banner-tools-failed"))
        }
    };
    if problem.is_none() && tools.is_none() {
        return el();
    }
    col()
        .key("banner")
        .w_full()
        .gap(8.0)
        .children(problem.into_iter().chain(tools).collect::<Vec<_>>())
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

fn working(k: &Kit, message: &str) -> El {
    row()
        .key("banner-working")
        .role("status")
        .label(message)
        .w_full()
        .gap(8.0)
        .center_y()
        .child(
            Spinner::new()
                .size(k.text_size(14.0))
                .color(k.c.icon_muted)
                .build(k)
                .a11y_hidden(),
        )
        .child(
            text(message)
                .font(k.ty.small)
                .color(k.c.text_muted)
                .wrap()
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        )
}

/// The quiet line at the bottom of the window. Empty until the tools are ready.
pub fn versions(s: &Ui, k: &Kit) -> El {
    let ToolStatus::Ready {
        ytdlp,
        ffmpeg,
        warning,
    } = &s.tools
    else {
        return el();
    };
    let line = |content: String| {
        text(content)
            .font(k.ty.small)
            .color(k.c.text_muted)
            .wrap()
            .w_full()
    };
    let mut footer = col()
        .key("banner-versions")
        .w_full()
        .child(line(format!("yt-dlp {ytdlp}, ffmpeg {ffmpeg}")).key("banner-versions-line"));
    if let Some(warning) = warning {
        footer = footer.child(
            line(format!("Warning: {warning}"))
                .key("banner-warning")
                .role("status"),
        );
    }
    footer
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
        let k = Kit::neutral(true);
        col()
            .w_full()
            .padding(12.0)
            .child(view(s, &k, &mut Vec::new()))
            .child(versions(s, &k))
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
        assert!(rt.find("banner-versions").is_none());
    }

    #[test]
    fn versions_and_warning_show_in_the_footer_only() {
        let (rt, _) = runtime(ready(Some("yt-dlp is out of date.")), None);
        assert!(rt.find("banner").is_none());
        assert_eq!(
            role_and_name(&rt, "banner-versions-line").1,
            "yt-dlp 2026.12.12, ffmpeg 9.1"
        );
        assert_eq!(
            role_and_name(&rt, "banner-warning").1,
            "Warning: yt-dlp is out of date."
        );
    }
}
