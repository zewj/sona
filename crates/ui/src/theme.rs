//! Design tokens: one dark theme, and the kit controls dressed in it.

use rune::tok::TextStyle;
use rune::{Color, Shadow, Spring};
use rune_kit::{Kit, PaletteFocus, PaletteSeed};
use std::sync::OnceLock;

/// Bundled so the window looks the same on every system. For `AppSpec::fonts`.
pub const FONTS: &[&[u8]] = &[
    include_bytes!("../assets/Inter-Regular.ttf"),
    include_bytes!("../assets/Inter-Medium.ttf"),
    include_bytes!("../assets/Inter-SemiBold.ttf"),
    include_bytes!("../assets/JetBrainsMono-Medium.ttf"),
];
/// For `AppSpec::families`.
pub const FONT_FAMILIES: (&str, &str) = ("Inter", "JetBrains Mono");

pub struct Colors {
    pub canvas: Color,
    pub panel: Color,
    pub card: Color,
    /// Dividers and the edges of panels.
    pub hairline: Color,
    /// The edge of something under the pointer.
    pub hairline_strong: Color,
    pub text: Color,
    pub text_secondary: Color,
    /// The dimmest colour that is still readable as small text.
    pub text_muted: Color,
    /// For icons and shapes only: too dim for reading.
    pub faint: Color,
    pub accent: Color,
    pub on_accent: Color,
    pub danger: Color,
    /// Only for the health dots.
    pub success: Color,
}

pub struct Space {
    pub xs: f32,
    pub sm: f32,
    pub md: f32,
    pub lg: f32,
    pub xl: f32,
}

pub struct Radii {
    pub cover: f32,
    pub control: f32,
    pub card: f32,
}

pub struct Typography {
    pub heading: TextStyle,
    pub title: TextStyle,
    pub body: TextStyle,
    pub label: TextStyle,
    pub small: TextStyle,
    /// Speeds, times, percentages and bitrates, so digits never shift.
    pub number: TextStyle,
}

pub struct Motion {
    pub row: Spring,
    pub panel: Spring,
}

pub struct Theme {
    pub c: Colors,
    pub space: Space,
    pub radius: Radii,
    pub ty: Typography,
    pub motion: Motion,
    /// Dresses Rune's ready-made controls.
    pub kit: Kit,
}

pub fn theme() -> &'static Theme {
    // Translucent tokens depend on how the window blends.
    static THEMES: [OnceLock<Theme>; 2] = [const { OnceLock::new() }; 2];
    THEMES[rune::theme::blends_srgb() as usize].get_or_init(build)
}

fn build() -> Theme {
    let c = Colors {
        canvas: Color::srgb(0x0E0F12),
        panel: Color::srgb(0x14161B),
        card: Color::srgb(0x1B1E26),
        hairline: Color::WHITE.alpha(0.06),
        hairline_strong: Color::WHITE.alpha(0.14),
        text: Color::srgb(0xF2F4F8),
        text_secondary: Color::srgb(0x9AA3B2),
        text_muted: Color::srgb(0x7F899B),
        faint: Color::srgb(0x646D7E),
        accent: Color::srgb(0xFF6B35),
        on_accent: Color::srgb(0x0E0F12),
        danger: Color::srgb(0xFF7A7A),
        success: Color::srgb(0x6FBF8F),
    };
    let radius = Radii {
        cover: 6.0,
        control: 8.0,
        card: 12.0,
    };
    let kit = kit(&c, &radius);
    Theme {
        c,
        space: Space {
            xs: 4.0,
            sm: 8.0,
            md: 12.0,
            lg: 16.0,
            xl: 24.0,
        },
        radius,
        ty: Typography {
            heading: TextStyle::new(18.0, 600.0).lh(24.0).tracking(-0.2),
            title: TextStyle::new(14.0, 600.0).lh(20.0),
            body: TextStyle::new(14.0, 400.0).lh(20.0),
            label: TextStyle::new(13.0, 500.0).lh(18.0),
            small: TextStyle::new(12.0, 400.0).lh(16.0),
            number: TextStyle::new(12.0, 500.0).lh(16.0).mono(),
        },
        motion: Motion {
            row: Spring::new(0.32, 0.0),
            panel: Spring::new(0.36, 0.08),
        },
        kit,
    }
}

fn kit(tokens: &Colors, radius: &Radii) -> Kit {
    let seed = PaletteSeed {
        bg: tokens.canvas,
        fg: tokens.text,
        accent: tokens.accent,
    };
    let mut kit = Kit::from_palette_focus(seed, PaletteFocus::Ink);
    kit.radius.sm = radius.cover;
    kit.radius.md = radius.control;
    kit.radius.lg = radius.card;

    let c = &mut kit.c;
    c.text_accent = tokens.accent;
    c.icon_accent = tokens.accent;
    c.bg_icon_button_contrast = tokens.accent;
    c.submit_fg = tokens.on_accent;
    c.submit_icon = tokens.on_accent;
    c.submit_highlight = Color::TRANSPARENT;
    // Dark labels stay readable because the accent only gets lighter.
    c.submit_hover = Color::WHITE.alpha(0.12);
    c.contrast_pressed = Color::WHITE.alpha(0.20);
    c.knob_on = tokens.on_accent;
    // The kit's progress bar and focus ring.
    c.border_active = tokens.accent;
    c.border_focus = tokens.accent;

    c.text_base = tokens.text;
    c.text_muted = tokens.text_secondary;
    c.text_weak = tokens.text_secondary;
    c.text_faint = tokens.text_muted;
    c.icon_muted = tokens.text_secondary;
    c.std_icon = tokens.text_secondary;

    c.border_base = tokens.hairline;
    c.border_muted = tokens.hairline_strong;
    c.border_weak = tokens.hairline_strong;
    c.border_strong = tokens.hairline_strong;
    c.std_border = tokens.hairline_strong;
    c.border_hover = tokens.faint;

    c.danger.fg = tokens.danger;
    c.danger.icon = tokens.danger;
    c.danger.border = tokens.danger;

    kit.ring = Some(|c| c.border_strong);
    let outline = vec![Shadow {
        spread: 1.0,
        color: tokens.hairline_strong,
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
    fn colours_meet_wcag_contrast_on_every_surface() {
        assert!((ratio(Color::WHITE, Color::BLACK) - 21.0).abs() < 0.01);
        let t = theme();
        let (c, k) = (&t.c, &t.kit.c);
        let mut checks = vec![
            ("text on accent", c.on_accent, c.accent, 4.5),
            (
                "text on hovered accent",
                k.submit_fg,
                over(k.submit_hover, c.accent),
                4.5,
            ),
            (
                "text on pressed accent",
                k.submit_fg,
                over(k.contrast_pressed, c.accent),
                4.5,
            ),
            ("error on error fill", k.danger.fg, k.danger.bg, 4.5),
        ];
        for bg in [c.canvas, c.panel, c.card] {
            checks.extend([
                ("text", c.text, bg, 4.5),
                ("secondary text", c.text_secondary, bg, 4.5),
                ("muted text", c.text_muted, bg, 4.5),
                ("placeholder", k.text_faint, bg, 4.5),
                ("accent text", c.accent, bg, 4.5),
                ("error text", c.danger, bg, 4.5),
                ("icon", c.faint, bg, 3.0),
                ("focus ring", k.border_focus, bg, 3.0),
            ]);
        }
        let failures: Vec<_> = checks
            .into_iter()
            .filter(|(_, a, b, least)| ratio(*a, *b) < *least)
            .map(|(what, a, b, least)| format!("{what}: {:.2} < {least}", ratio(a, b)))
            .collect();
        assert!(failures.is_empty(), "{failures:#?}");
    }

    #[test]
    fn both_bundled_fonts_are_used() {
        let text = rune::text::TextSystem::new(FONTS, FONT_FAMILIES);
        let family = |f| text.resolved_family(f);
        assert_eq!(family(rune::tok::Family::Sans).as_deref(), Some("Inter"));
        assert_eq!(
            family(rune::tok::Family::Mono).as_deref(),
            Some("JetBrains Mono")
        );
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "needs the Japanese and Korean fonts that desktop Windows installs"]
    fn japanese_and_korean_titles_fall_back_to_their_own_fonts() {
        let mut text = rune::text::TextSystem::new(FONTS, FONT_FAMILIES);
        let mut family = |title: &str| {
            let layout = text.layout_rich(title, &[], theme().ty.title, 1.0, None);
            rune::text::resolved_family_of(&rune::text::TextLayout::Single(layout))
        };
        assert_eq!(family("夜に駆ける").as_deref(), Some("Yu Gothic"));
        assert_eq!(family("밤편지").as_deref(), Some("Malgun Gothic"));
    }
}
