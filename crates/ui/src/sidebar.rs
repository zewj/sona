//! The navigation on the left, and the health of yt-dlp and ffmpeg.

use crate::components::{Health, icons, status_dot};
use crate::root::show;
use crate::theme::Theme;
use crate::{Screen, Ui};
use rune::{Current, Cursor, El, Icon, Transition, Tx, col, el, icon, row, spacer, text};
use sona_core::ToolStatus;

pub const WIDE: f32 = 208.0;
pub const NARROW: f32 = 60.0;

struct Place {
    screen: Screen,
    name: &'static str,
    key: &'static str,
    icon: &'static Icon,
}

const PLACES: [Place; 4] = [
    Place {
        screen: Screen::Queue,
        name: "Queue",
        key: "nav-queue",
        icon: &icons::QUEUE,
    },
    Place {
        screen: Screen::History,
        name: "Library",
        key: "nav-library",
        icon: &icons::LIBRARY,
    },
    Place {
        screen: Screen::Playlists,
        name: "Playlists",
        key: "nav-playlists",
        icon: &icons::PLAYLISTS,
    },
    Place {
        screen: Screen::Settings,
        name: "Settings",
        key: "nav-settings",
        icon: &icons::SETTINGS,
    },
];

/// `folded` also covers windows too narrow for the names.
pub fn view(s: &Ui, t: &Theme, folded: bool, can_unfold: bool) -> El {
    let width = if folded { NARROW } else { WIDE };
    let mut bar = col()
        .key("sidebar")
        .role("navigation")
        .label("Screens")
        .h_full()
        .animated_width(width, t.motion.panel)
        .clip_x()
        .px(t.space.sm)
        .py(t.space.md)
        .gap(t.space.xs)
        .fill(t.c.panel)
        .border_sides([0.0, 1.0, 0.0, 0.0], t.c.hairline)
        .child(brand(t, folded, can_unfold));
    for place in &PLACES {
        let count = match place.screen {
            Screen::Queue => s.jobs.iter().filter(|j| !j.status.is_finished()).count(),
            _ => 0,
        };
        bar = bar.child(item(t, place, s.screen == place.screen, count, folded));
    }
    bar.child(spacer()).child(engine(s, t, folded))
}

fn brand(t: &Theme, folded: bool, can_unfold: bool) -> El {
    let name = (!folded).then(|| {
        text("Sona")
            .font(t.ty.heading)
            .color(t.c.text)
            .grow(1.0)
            .transition(Transition::opacity())
    });
    let label = if folded {
        "Expand sidebar"
    } else {
        "Collapse sidebar"
    };
    let fold = can_unfold.then(|| {
        crate::components::icon_button(t, &icons::SIDEBAR, label, |s, _| {
            s.sidebar_folded = !s.sidebar_folded
        })
        .key("nav-fold")
        .help(label)
    });
    let line = row().w_full().h(36.0).center_y().mb(t.space.sm);
    let line = if folded {
        line.justify_center()
    } else {
        line.pl(t.space.md)
    };
    line.children(name).children(fold)
}

fn item(t: &Theme, place: &'static Place, current: bool, count: usize, folded: bool) -> El {
    let ink = if current {
        t.c.text
    } else {
        t.c.text_secondary
    };
    // The bar marks the current screen without relying on colour.
    let mark = el()
        .size(3.0, 16.0)
        .radius(1.5)
        .absolute(0.0, 10.0)
        .fill(if current {
            t.c.accent
        } else {
            rune::Color::TRANSPARENT
        });
    let mut line = row()
        .key(place.key)
        .role("button")
        .label(match (place.screen, count) {
            (Screen::Queue, 1..) => format!("Queue, {count} unfinished"),
            _ => place.name.to_owned(),
        })
        .w_full()
        .h(36.0)
        .gap(t.space.md)
        // Puts the icon in the middle when folded, so folding never moves it.
        .px((NARROW - 2.0 * t.space.sm - 16.0) / 2.0)
        .center_y()
        .radius(t.radius.control)
        .hover_fill(t.c.card)
        .press_scale(0.98)
        .focusable(true)
        .press_on_return()
        .focus_ring(2.0, -2.0, t.c.accent)
        .cursor(Cursor::Pointer)
        .on_press(move |s: &mut Ui, tx: &mut Tx| show(s, place.screen, tx))
        .child(mark)
        .child(icon(place.icon, 16.0).color(ink).a11y_hidden());
    if current {
        line = line.fill(t.c.card).current(Current::Page);
    }
    if folded {
        return line.help(place.name);
    }
    line = line.child(text(place.name).font(t.ty.label).color(ink).grow(1.0));
    if count > 0 {
        let pill = row()
            .key(format!("{}-count", place.key))
            .h(18.0)
            .px(6.0)
            .center_y()
            .radius(9.0)
            .fill(t.c.hairline)
            .child(
                text(count.to_string())
                    .font(t.ty.number)
                    .color(t.c.text_secondary),
            )
            .a11y_hidden();
        line = line.child(pill);
    }
    line
}

/// How one tool is doing, and the words for it.
pub fn health<'a>(tools: &'a ToolStatus, name: &str) -> (Health, &'a str) {
    let is_about = |message: &str| {
        // A message that names only the other tool says nothing about this one.
        message.contains(name) || !["yt-dlp", "ffmpeg"].iter().any(|n| message.contains(n))
    };
    match tools {
        ToolStatus::Ready {
            ytdlp,
            ffmpeg,
            warning,
        } => {
            let version = if name == "ffmpeg" { ffmpeg } else { ytdlp };
            match warning {
                Some(warning) if is_about(warning) => (Health::Busy, version),
                _ => (Health::Good, version),
            }
        }
        ToolStatus::Working(message) if is_about(message) => (Health::Busy, "Setting up"),
        ToolStatus::Failed(message) if is_about(message) => (Health::Broken, "Not working"),
        _ => (Health::Unknown, "Waiting"),
    }
}

fn engine(s: &Ui, t: &Theme, folded: bool) -> El {
    let tools = ["yt-dlp", "ffmpeg"].map(|name| (name, health(&s.tools, name)));
    let words = tools.map(|(name, (_, words))| format!("{name}: {words}"));
    let mut pill = col()
        .key("nav-engine")
        .label(format!("Download tools. {}", words.join(", ")))
        .w_full()
        .gap(6.0)
        .py(t.space.sm)
        .radius(t.radius.control)
        .border(1.0, t.c.hairline)
        .hover_fill(t.c.card)
        .hover_border(t.c.hairline_strong)
        .press_scale(0.98)
        .focusable(true)
        .press_on_return()
        .focus_ring(2.0, -2.0, t.c.accent)
        .cursor(Cursor::Pointer)
        .on_press(|s: &mut Ui, tx: &mut Tx| {
            show(s, Screen::Settings, tx);
            tx.focus_when_shown("settings-tools-check", true);
            tx.scroll_into_view("settings-tools-check");
        });
    if folded {
        pill = pill.items_center().help(words.join("\n"));
    } else {
        pill = pill.px(t.space.md);
    }
    for (name, (health, words)) in tools {
        let dot = status_dot(t, health);
        pill = pill.child(if folded {
            dot
        } else {
            row()
                .w_full()
                .gap(t.space.sm)
                .center_y()
                .child(dot)
                .child(
                    text(name)
                        .font(t.ty.small)
                        .color(t.c.text_secondary)
                        .grow(1.0),
                )
                .child(
                    text(words.to_owned())
                        .font(t.ty.number)
                        .color(t.c.text_muted)
                        .truncate()
                        .shrink(),
                )
        });
    }
    pill
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_tool_reports_only_its_own_trouble() {
        let failed = ToolStatus::Failed("Couldn't download ffmpeg.".into());
        assert_eq!(health(&failed, "ffmpeg").0, Health::Broken);
        assert_eq!(health(&failed, "yt-dlp").0, Health::Unknown);
        let offline = ToolStatus::Failed("You are offline.".into());
        assert_eq!(health(&offline, "ffmpeg").0, Health::Broken);
        assert_eq!(health(&offline, "yt-dlp").0, Health::Broken);
        let ready = ToolStatus::Ready {
            ytdlp: "1".into(),
            ffmpeg: "2".into(),
            warning: Some("Couldn't update yt-dlp.".into()),
        };
        assert_eq!(health(&ready, "ffmpeg"), (Health::Good, "2"));
        assert_eq!(health(&ready, "yt-dlp"), (Health::Busy, "1"));
    }
}
