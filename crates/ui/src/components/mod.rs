//! Reusable parts. They take plain values and draw them, and know nothing about the engine.

pub mod icons;
mod track_row;

pub use track_row::TrackRow;

use crate::Ui;
use crate::source::Source;
use crate::theme::Theme;
use rune::{El, Icon, SurfaceFit, Transition, Tx, col, el, icon, row, text};
use rune_kit::{Kit, Progress, Select, SelectAppearance, Skeleton};
use sona_core::MediaMetadata;

/// A site's mark and name.
pub fn icon_chip(t: &Theme, source: Source) -> El {
    row()
        .gap(5.0)
        .center_y()
        .child(
            icon(source.icon(), 14.0)
                .color(t.c.text_muted)
                .a11y_hidden(),
        )
        .child(text(source.label()).font(t.ty.small).color(t.c.text_muted))
}

/// A small label for facts such as a file format. Not clickable.
pub fn tag(t: &Theme, label: &str) -> El {
    row()
        .h(20.0)
        .px(6.0)
        .center_y()
        .radius(t.radius.cover)
        .fill(t.c.hairline)
        .child(text(label).font(t.ty.number).color(t.c.text_secondary))
}

/// A compact drop-down for the ingest bar.
pub fn format_pill(
    s: &Ui,
    key: &'static str,
    label: &str,
    names: &[&str],
    current: &str,
) -> Select {
    Select::new(key, names)
        .label(label)
        .current(Some(current))
        .appearance(SelectAppearance::Field)
        .press_on_return(true)
        .open(s.open_menu == Some(key))
        .on_toggle(move |s: &mut Ui| s.toggle_menu(key))
        .on_close(move |s: &mut Ui| {
            if s.open_menu == Some(key) {
                s.open_menu = None;
            }
        })
}

/// Eases towards each new value. `None` means the amount isn't known.
pub fn progress_bar(t: &Theme, fraction: Option<f32>) -> El {
    Progress::new(fraction)
        .height(3.0)
        .color(t.c.accent)
        .track_color(t.c.hairline)
        .build(&t.kit)
        .label("Download progress")
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Health {
    Good,
    Busy,
    Broken,
    Unknown,
}

/// Never the only sign of a state: always put words beside it.
pub fn status_dot(t: &Theme, health: Health) -> El {
    let color = match health {
        Health::Good => t.c.success,
        Health::Busy => t.c.accent,
        Health::Broken => t.c.danger,
        Health::Unknown => t.c.faint,
    };
    el().size(6.0, 6.0).radius(3.0).fill(color).a11y_hidden()
}

pub(crate) const ICON_BUTTON: f32 = 28.0;

/// A borderless square button with only an icon.
pub fn icon_button(
    t: &Theme,
    picture: &'static Icon,
    label: impl Into<String>,
    act: impl Fn(&mut Ui, &mut Tx) + 'static,
) -> El {
    let label = label.into();
    el().size(ICON_BUTTON, ICON_BUTTON)
        .center()
        .radius(t.radius.control)
        .hover_fill(t.c.hairline_strong)
        .press_scale(0.94)
        .focusable(true)
        .press_on_return()
        .focus_ring(2.0, 0.0, t.c.accent)
        .cursor(rune::Cursor::Pointer)
        .on_press(act)
        .label(label)
        .child(icon(picture, 16.0).color(t.c.text).a11y_hidden())
}

/// A song's artwork, or what stands in for it while there is none.
/// `loading` shimmers, so pass it only while the artwork is really on its way.
pub fn cover(s: &Ui, t: &Theme, media: &MediaMetadata, size: f32, loading: bool) -> El {
    let frame = el().size(size, size).radius(t.radius.cover).a11y_hidden();
    let image = media.thumbnail.as_ref().and_then(|url| s.covers.get(url));
    if let Some(pixels) = image {
        return frame
            .fill(t.c.card)
            .pixels_fit(&pixels, SurfaceFit::Fill)
            .transition(Transition::opacity());
    }
    if loading && media.thumbnail.is_some() {
        return frame.child(
            Skeleton::new()
                .size(size, size)
                .radius(t.radius.cover)
                .build(&t.kit),
        );
    }
    frame
        .center()
        .fill(t.c.hairline)
        .child(icon(&icons::NOTE, (size * 0.42).min(32.0)).color(t.c.faint))
}

pub fn empty_state(t: &Theme, title: &str, detail: impl Into<String>, art: El) -> El {
    col()
        .w_full()
        .grow(1.0)
        .center()
        .gap(t.space.sm)
        .px(t.space.xl)
        .transition(Transition::opacity())
        .child(art)
        .child(
            text(title)
                .font(t.ty.heading)
                .color(t.c.text)
                .pt(t.space.sm),
        )
        .child(
            text(detail.into())
                .font(t.ty.body)
                .color(t.c.text_secondary)
                .max_w(400.0)
                .wrap()
                .align(rune::Align::Center),
        )
}

/// A still level meter: the quiet drawing used by empty screens.
pub fn waveform(t: &Theme) -> El {
    const LEVELS: [f32; 25] = [
        6.0, 10.0, 16.0, 12.0, 22.0, 30.0, 24.0, 38.0, 46.0, 34.0, 26.0, 42.0, 54.0, 40.0, 28.0,
        44.0, 36.0, 24.0, 32.0, 20.0, 26.0, 14.0, 18.0, 10.0, 6.0,
    ];
    let bars = LEVELS.iter().enumerate().map(|(i, level)| {
        let color = if i < 10 {
            t.c.accent
        } else {
            t.c.hairline_strong
        };
        el().size(3.0, *level).radius(1.5).fill(color)
    });
    row()
        .h(56.0)
        .gap(4.0)
        .center_y()
        .a11y_hidden()
        .children(bars.collect::<Vec<_>>())
}

/// A panel with an edge, for grouping.
pub fn card(t: &Theme) -> El {
    col()
        .w_full()
        .fill(t.c.panel)
        .radius(t.radius.card)
        .border(1.0, t.c.hairline)
}

/// Decoded covers stay small: rows show 48 points and tiles 132.
pub const COVER_POINTS: f32 = 132.0;

pub(crate) fn scrolling(t: &Theme, key: &'static str, content: El) -> El {
    let k: &Kit = &t.kit;
    k.scroll_bar(
        col()
            .key(key)
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(rune::ScrollSpec {
                stick_bottom: false,
            })
            .child(content),
    )
}
