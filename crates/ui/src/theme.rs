use std::sync::OnceLock;

use rune::{Color, Shadow};
use rune_kit::{Kit, PaletteFocus, PaletteSeed};

/// The interface and monospace fonts, for `AppSpec::families`.
///
/// Rune's full text engine only knows installed families by name: `system-ui` finds nothing.
#[cfg(windows)]
pub const FONT_FAMILIES: (&str, &str) = ("Segoe UI, Inter", "ui-monospace");
#[cfg(target_os = "macos")]
pub const FONT_FAMILIES: (&str, &str) = ("System Font, Inter", "ui-monospace");
#[cfg(not(any(windows, target_os = "macos")))]
pub const FONT_FAMILIES: (&str, &str) = (
    "Adwaita Sans, Cantarell, Ubuntu, Noto Sans, Inter",
    "ui-monospace",
);

/// The window's colours and sizes, for light or dark.
pub fn kit(dark: bool) -> &'static Kit {
    // Translucent tokens depend on how the window blends, so each mode has its own kit.
    static KITS: [[OnceLock<Kit>; 2]; 2] = [const { [const { OnceLock::new() }; 2] }; 2];
    let srgb = rune::theme::blends_srgb();
    KITS[dark as usize][srgb as usize].get_or_init(|| build(dark))
}

fn build(dark: bool) -> Kit {
    let pick = |light: u32, dark_value: u32| Color::srgb(if dark { dark_value } else { light });
    let accent = pick(0x1F7A5C, 0x23815F);
    let accent_text = pick(0x1F7A5C, 0x5DBE97);
    let muted = pick(0x5A615D, 0xA9B1AC);
    let error = pick(0xB3261E, 0xFF9C91);
    let edge = pick(0x7E8480, 0x767D79);

    let seed = PaletteSeed {
        bg: pick(0xF6F5F1, 0x1C1E1D),
        fg: pick(0x1C1E1D, 0xF6F5F1),
        accent,
    };
    let mut kit = Kit::from_palette_focus(seed, PaletteFocus::Ink);

    let c = &mut kit.c;
    c.text_accent = accent_text;
    c.icon_accent = accent_text;
    c.bg_icon_button_contrast = accent;
    c.submit_fg = Color::WHITE;
    c.submit_icon = Color::WHITE;
    c.submit_highlight = Color::TRANSPARENT;
    // Darkening keeps white labels readable on hover and press.
    c.submit_hover = Color::BLACK.alpha(0.12);
    c.contrast_pressed = Color::BLACK.alpha(0.20);
    c.knob_on = Color::WHITE;
    // The kit's progress bar fills with `border_active`.
    c.border_active = accent_text;

    c.text_muted = muted;
    c.text_weak = muted;
    // Placeholders use the faint colour and still have to be readable.
    c.text_faint = muted;
    c.icon_muted = muted;
    c.std_icon = muted;

    c.border_muted = edge;
    c.border_weak = edge;
    c.border_strong = edge;
    c.std_border = edge;
    c.border_hover = muted;

    c.danger.fg = error;
    c.danger.icon = error;
    c.danger.border = error;

    // `border_base` stays quiet for dividers, so the edges of fields and buttons use `edge`.
    kit.ring = Some(|c| c.border_strong);
    let outline = vec![Shadow {
        spread: 1.0,
        color: edge,
        ..Shadow::default()
    }];
    kit.elevation.button_neutral = outline.clone();
    kit.elevation = kit.elevation.with_input(outline);
    kit
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune_kit::over;

    fn ratio(a: Color, b: Color) -> f32 {
        // Colours hold linear light, which is what WCAG's luminance is defined on.
        let lum = |c: Color| 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
        let (a, b) = (lum(a), lum(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn colours_meet_wcag_contrast_in_both_themes() {
        assert!((ratio(Color::WHITE, Color::BLACK) - 21.0).abs() < 0.01);
        assert!((ratio(Color::WHITE, Color::srgb(0x1F7A5C)) - 5.25).abs() < 0.02);
        let mut failures = Vec::new();
        for dark in [false, true] {
            let k = kit(dark);
            let c = &k.c;
            assert_eq!(k.dark, dark);
            let input_edge = k.shadow_layers(k.elevation.input()).next().unwrap().color;
            let button_edge = k
                .shadow_layers(&k.elevation.button_neutral)
                .next()
                .unwrap()
                .color;
            let hovered = over(c.submit_hover, c.bg_accent);
            let pressed = over(c.contrast_pressed, c.bg_accent);
            let mut checks = vec![
                ("error on error fill", c.danger.fg, c.danger.bg, 4.5),
                ("text on accent", c.submit_fg, c.bg_accent, 4.5),
                ("text on hovered accent", c.submit_fg, hovered, 4.5),
                ("text on pressed accent", c.submit_fg, pressed, 4.5),
                (
                    "main button is the accent",
                    c.submit_fg,
                    c.bg_icon_button_contrast,
                    4.5,
                ),
                (
                    "progress on its track",
                    c.border_active,
                    c.surface_base,
                    3.0,
                ),
            ];
            for bg in [c.page, c.bg_base, c.layer_01] {
                checks.extend([
                    ("text", c.text_base, bg, 4.5),
                    ("secondary text", c.text_muted, bg, 4.5),
                    ("placeholder", c.text_faint, bg, 4.5),
                    ("accent text", c.text_accent, bg, 4.5),
                    ("error text", c.danger.fg, bg, 4.5),
                    ("warning text", c.warning.fg, bg, 4.5),
                    ("success text", c.success.fg, bg, 4.5),
                    ("accent", c.bg_accent, bg, 3.0),
                    ("input edge", input_edge, bg, 3.0),
                    ("button edge", button_edge, bg, 3.0),
                    ("control edge", c.border_weak, bg, 3.0),
                    ("outline button edge", c.border_muted, bg, 3.0),
                    ("hovered edge", c.border_hover, bg, 3.0),
                    ("error edge", c.danger.border, bg, 3.0),
                    ("focus ring", c.border_focus, bg, 3.0),
                ]);
            }
            for (what, a, b, least) in checks {
                let got = ratio(a, b);
                if got < least {
                    failures.push(format!("dark={dark} {what}: {got:.2} < {least}"));
                }
            }
        }
        assert!(failures.is_empty(), "{failures:#?}");
    }

    #[test]
    fn the_kit_is_cached() {
        assert!(std::ptr::eq(kit(true), kit(true)));
        assert!(!std::ptr::eq(kit(true), kit(false)));
    }

    #[cfg(windows)]
    #[test]
    fn windows_text_is_set_in_segoe_ui() {
        let text = rune::text::TextSystem::new(&[], FONT_FAMILIES);
        assert_eq!(
            text.resolved_family(rune::tok::Family::Sans).as_deref(),
            Some("Segoe UI")
        );
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "needs the Japanese and Korean fonts that desktop Windows installs"]
    fn japanese_and_korean_titles_fall_back_to_their_own_fonts() {
        let mut text = rune::text::TextSystem::new(&[], FONT_FAMILIES);
        let mut family = |title: &str| {
            let layout = text.layout_rich(title, &[], kit(false).ty.ui, 1.0, None);
            rune::text::resolved_family_of(&rune::text::TextLayout::Single(layout))
        };
        assert_eq!(family("Title").as_deref(), Some("Segoe UI"));
        assert_eq!(family("夜に駆ける").as_deref(), Some("Yu Gothic"));
        assert_eq!(family("밤편지").as_deref(), Some("Malgun Gothic"));
    }
}
