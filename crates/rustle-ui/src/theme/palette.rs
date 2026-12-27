//! Cached semantic palettes authored in OKLCH. Each selectable theme is a small
//! recipe expanded into the full palette so every theme keeps the same contrast
//! guarantees.
use crate::color::{Oklcha, mix};
use iced::{Color, Theme, theme::palette as iced_palette};
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

/// Selectable application themes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeId {
    /// Rustle's original cyan-teal night palette.
    #[default]
    Midnight,
    Ember,
    NeonBloom,
    Aurora,
    Royal,
    Crimson,
    DeepSea,
    SolarGold,
    Forest,
    Mono,
    /// Rustle's original cyan-teal day palette.
    Daybreak,
    Sakura,
    Cafe,
    Glacier,
    Lavender,
}

#[derive(Debug, Clone, Copy)]
struct Recipe {
    dark: bool,
    neutral_hue: f32,
    neutral_chroma: f32,
    accent_hue: f32,
    accent_chroma: f32,
    accent_lightness: f32,
    lift: f32,
}

const fn recipe(
    dark: bool,
    neutral_hue: f32,
    neutral_chroma: f32,
    accent_hue: f32,
    accent_chroma: f32,
    accent_lightness: f32,
    lift: f32,
) -> Recipe {
    Recipe {
        dark,
        neutral_hue,
        neutral_chroma,
        accent_hue,
        accent_chroma,
        accent_lightness,
        lift,
    }
}

impl ThemeId {
    pub const ALL: [Self; 15] = [
        Self::Midnight,
        Self::Ember,
        Self::NeonBloom,
        Self::Aurora,
        Self::Royal,
        Self::Crimson,
        Self::DeepSea,
        Self::SolarGold,
        Self::Forest,
        Self::Mono,
        Self::Daybreak,
        Self::Sakura,
        Self::Cafe,
        Self::Glacier,
        Self::Lavender,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Midnight => "Midnight",
            Self::Ember => "Ember",
            Self::NeonBloom => "Neon Bloom",
            Self::Aurora => "Aurora",
            Self::Royal => "Royal",
            Self::Crimson => "Crimson",
            Self::DeepSea => "Deep Sea",
            Self::SolarGold => "Solar Gold",
            Self::Forest => "Forest",
            Self::Mono => "Mono",
            Self::Daybreak => "Daybreak",
            Self::Sakura => "Sakura",
            Self::Cafe => "Cafe",
            Self::Glacier => "Glacier",
            Self::Lavender => "Lavender",
        }
    }

    pub const fn is_dark(self) -> bool {
        matches!(
            self,
            Self::Midnight
                | Self::Ember
                | Self::NeonBloom
                | Self::Aurora
                | Self::Royal
                | Self::Crimson
                | Self::DeepSea
                | Self::SolarGold
                | Self::Forest
                | Self::Mono
        )
    }

    /// Dark variant used by the full-screen lyrics surface, whose cover-art
    /// backdrop expects light text even when the app uses a light theme.
    pub const fn lyrics_variant(self) -> Self {
        match self {
            Self::Daybreak => Self::Midnight,
            Self::Sakura => Self::NeonBloom,
            Self::Cafe => Self::Ember,
            Self::Glacier => Self::DeepSea,
            Self::Lavender => Self::Royal,
            other => other,
        }
    }

    const fn recipe(self) -> Recipe {
        match self {
            Self::Midnight => recipe(true, 185.0, 0.006, 185.0, 0.14, 0.76, 0.0),
            Self::Ember => recipe(true, 55.0, 0.012, 58.0, 0.155, 0.78, 0.0),
            Self::NeonBloom => recipe(true, 325.0, 0.016, 345.0, 0.19, 0.72, 0.0),
            Self::Aurora => recipe(true, 165.0, 0.012, 152.0, 0.155, 0.80, 0.0),
            Self::Royal => recipe(true, 282.0, 0.016, 296.0, 0.16, 0.72, 0.0),
            Self::Crimson => recipe(true, 18.0, 0.010, 27.0, 0.19, 0.71, 0.0),
            Self::DeepSea => recipe(true, 245.0, 0.014, 248.0, 0.13, 0.70, 0.0),
            Self::SolarGold => recipe(true, 80.0, 0.010, 90.0, 0.15, 0.84, 0.0),
            Self::Forest => recipe(true, 145.0, 0.012, 135.0, 0.12, 0.72, -0.01),
            Self::Mono => recipe(true, 0.0, 0.0, 0.0, 0.0, 0.86, -0.035),
            Self::Daybreak => recipe(false, 185.0, 0.006, 185.0, 0.09, 0.46, 0.0),
            Self::Sakura => recipe(false, 340.0, 0.008, 352.0, 0.14, 0.50, -0.008),
            Self::Cafe => recipe(false, 70.0, 0.014, 60.0, 0.10, 0.48, -0.02),
            Self::Glacier => recipe(false, 225.0, 0.010, 240.0, 0.11, 0.48, 0.0),
            Self::Lavender => recipe(false, 290.0, 0.010, 300.0, 0.13, 0.48, 0.0),
        }
    }
}

/// Motion pattern drawn by the ambient backdrop shader.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AtmospherePattern {
    /// Undulating aurora curtains with drifting color pools.
    Aurora,
    /// Warm rising embers and soft bokeh haze.
    Ember,
    /// Synthwave sun, horizon line and perspective grid.
    Neon,
}

impl AtmospherePattern {
    pub const fn id(self) -> f32 {
        match self {
            Self::Aurora => 0.0,
            Self::Ember => 1.0,
            Self::Neon => 2.0,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Aurora => "Aurora",
            Self::Ember => "Ember",
            Self::Neon => "Neon",
        }
    }
}

/// Animated atmosphere behind a theme: pattern plus three OKLCH accent glows.
#[derive(Debug, Clone, Copy)]
pub struct Atmosphere {
    pub pattern: AtmospherePattern,
    pub colors: [Oklcha; 3],
    pub dark: bool,
}

impl Atmosphere {
    /// Gamut-mapped opaque sRGB colors for gradients and previews.
    pub fn srgb(self) -> [Color; 3] {
        self.colors.map(Oklcha::to_color)
    }

    /// Linear RGB colors consumed by the ambient shader.
    pub fn linear(self) -> [[f32; 3]; 3] {
        self.srgb().map(|c| {
            [
                srgb_to_linear(c.r),
                srgb_to_linear(c.g),
                srgb_to_linear(c.b),
            ]
        })
    }
}

fn srgb_to_linear(channel: f32) -> f32 {
    if channel <= 0.04045 {
        channel / 12.92
    } else {
        ((channel + 0.055) / 1.055).powf(2.4)
    }
}

/// Linear RGB equivalent of a palette color.
pub fn linear_rgb(color: Color) -> [f32; 3] {
    [
        srgb_to_linear(color.r),
        srgb_to_linear(color.g),
        srgb_to_linear(color.b),
    ]
}

const fn oklch(l: f32, c: f32, h: f32) -> Oklcha {
    Oklcha::new(l, c, h, 1.0)
}

const fn atmo_recipe(pattern: AtmospherePattern, colors: [Oklcha; 3], dark: bool) -> Atmosphere {
    Atmosphere {
        pattern,
        colors,
        dark,
    }
}

impl ThemeId {
    /// Atmosphere assigned to this theme. Dark themes use mid-luminance glows so
    /// translucent glass chrome stays above the muted-text contrast floor.
    pub const fn atmosphere(self) -> Atmosphere {
        use AtmospherePattern::{Aurora, Ember, Neon};
        match self {
            Self::Midnight => atmo_recipe(
                Aurora,
                [
                    oklch(0.74, 0.13, 190.0),
                    oklch(0.66, 0.16, 215.0),
                    oklch(0.60, 0.17, 275.0),
                ],
                true,
            ),
            Self::Ember => atmo_recipe(
                Ember,
                [
                    oklch(0.80, 0.16, 60.0),
                    oklch(0.66, 0.19, 30.0),
                    oklch(0.58, 0.16, 10.0),
                ],
                true,
            ),
            Self::NeonBloom => atmo_recipe(
                Neon,
                [
                    oklch(0.74, 0.24, 345.0),
                    oklch(0.66, 0.24, 310.0),
                    oklch(0.80, 0.14, 210.0),
                ],
                true,
            ),
            Self::Aurora => atmo_recipe(
                Aurora,
                [
                    oklch(0.74, 0.13, 150.0),
                    oklch(0.66, 0.11, 200.0),
                    oklch(0.62, 0.16, 305.0),
                ],
                true,
            ),
            Self::Royal => atmo_recipe(
                Neon,
                [
                    oklch(0.72, 0.18, 300.0),
                    oklch(0.84, 0.14, 88.0),
                    oklch(0.58, 0.17, 262.0),
                ],
                true,
            ),
            Self::Crimson => atmo_recipe(
                Ember,
                [
                    oklch(0.68, 0.21, 26.0),
                    oklch(0.76, 0.16, 52.0),
                    oklch(0.52, 0.18, 5.0),
                ],
                true,
            ),
            Self::DeepSea => atmo_recipe(
                Aurora,
                [
                    oklch(0.70, 0.15, 245.0),
                    oklch(0.73, 0.12, 205.0),
                    oklch(0.54, 0.17, 272.0),
                ],
                true,
            ),
            Self::SolarGold => atmo_recipe(
                Ember,
                [
                    oklch(0.86, 0.16, 92.0),
                    oklch(0.80, 0.15, 68.0),
                    oklch(0.66, 0.16, 40.0),
                ],
                true,
            ),
            Self::Forest => atmo_recipe(
                Aurora,
                [
                    oklch(0.78, 0.14, 134.0),
                    oklch(0.70, 0.12, 168.0),
                    oklch(0.62, 0.13, 105.0),
                ],
                true,
            ),
            Self::Mono => atmo_recipe(
                Aurora,
                [
                    oklch(0.50, 0.0, 0.0),
                    oklch(0.40, 0.0, 0.0),
                    oklch(0.56, 0.0, 0.0),
                ],
                true,
            ),
            Self::Daybreak => atmo_recipe(
                Aurora,
                [
                    oklch(0.74, 0.11, 200.0),
                    oklch(0.84, 0.12, 85.0),
                    oklch(0.76, 0.10, 235.0),
                ],
                false,
            ),
            Self::Sakura => atmo_recipe(
                Ember,
                [
                    oklch(0.78, 0.15, 355.0),
                    oklch(0.82, 0.12, 25.0),
                    oklch(0.76, 0.13, 310.0),
                ],
                false,
            ),
            Self::Cafe => atmo_recipe(
                Ember,
                [
                    oklch(0.76, 0.12, 70.0),
                    oklch(0.70, 0.14, 52.0),
                    oklch(0.84, 0.08, 88.0),
                ],
                false,
            ),
            Self::Glacier => atmo_recipe(
                Aurora,
                [
                    oklch(0.78, 0.11, 235.0),
                    oklch(0.82, 0.09, 205.0),
                    oklch(0.80, 0.10, 268.0),
                ],
                false,
            ),
            Self::Lavender => atmo_recipe(
                Neon,
                [
                    oklch(0.76, 0.14, 300.0),
                    oklch(0.82, 0.11, 325.0),
                    oklch(0.74, 0.13, 268.0),
                ],
                false,
            ),
        }
    }
}

/// Atmosphere assigned to a theme.
pub fn atmosphere(id: ThemeId) -> Atmosphere {
    id.atmosphere()
}

#[derive(Debug)]
pub struct Palette {
    pub canvas: Color,
    pub sidebar: Color,
    pub surface: Color,
    pub raised: Color,
    pub hover: Color,
    pub border: Color,
    pub control_border: Color,
    pub text: Color,
    pub secondary: Color,
    pub muted: Color,
    pub accent: Color,
    pub accent_hover: Color,
    pub accent_pressed: Color,
    pub on_accent: Color,
    pub accent_subtle: Color,
    pub success: Color,
    pub warning: Color,
    pub danger: Color,
    pub danger_hover: Color,
    pub info: Color,
    pub dark: bool,
}

fn color(l: f32, c: f32, h: f32) -> Color {
    Oklcha::new(l, c, h, 1.0).to_color()
}

// canvas, sidebar, surface, raised, hover, border, control_border, text, secondary, muted
const DARK_LADDER: [f32; 10] = [0.105, 0.16, 0.20, 0.25, 0.28, 0.38, 0.56, 0.96, 0.80, 0.71];
const LIGHT_LADDER: [f32; 10] = [0.99, 0.975, 0.95, 0.99, 0.91, 0.82, 0.59, 0.20, 0.37, 0.47];

impl Palette {
    fn from_recipe(r: Recipe) -> Self {
        let ladder = if r.dark { DARK_LADDER } else { LIGHT_LADDER };
        let neutral = |index: usize| {
            let base = ladder[index];
            let l = if index < 6 {
                (base + r.lift).clamp(0.03, 0.98)
            } else {
                base
            };
            color(l, r.neutral_chroma, r.neutral_hue)
        };
        let choose = |d: f32, l: f32| if r.dark { d } else { l };
        let accent = color(r.accent_lightness, r.accent_chroma, r.accent_hue);
        Self {
            canvas: neutral(0),
            sidebar: neutral(1),
            surface: neutral(2),
            raised: neutral(3),
            hover: neutral(4),
            border: neutral(5),
            control_border: neutral(6),
            text: neutral(7),
            secondary: neutral(8),
            muted: neutral(9),
            accent,
            accent_hover: color(
                r.accent_lightness - 0.06,
                r.accent_chroma * choose(1.0, 0.89),
                r.accent_hue,
            ),
            accent_pressed: color(
                r.accent_lightness - 0.11,
                r.accent_chroma * choose(0.86, 0.78),
                r.accent_hue,
            ),
            on_accent: on_color(accent),
            accent_subtle: color(
                choose(0.28, 0.92),
                r.accent_chroma * choose(0.25, 0.333),
                r.accent_hue,
            ),
            success: color(choose(0.76, 0.44), 0.13, 150.0),
            warning: color(choose(0.82, 0.45), 0.13, 85.0),
            danger: color(choose(0.72, 0.49), 0.18, 25.0),
            danger_hover: color(choose(0.78, 0.43), 0.17, 25.0),
            info: color(choose(0.76, 0.48), 0.12, 240.0),
            dark: r.dark,
        }
    }

    fn iced(&self) -> iced_palette::Palette {
        use iced_palette::{Background, Pair, Swatch};
        let pair = |color, text| Pair { color, text };
        let background = |color| pair(color, self.text);
        let swatch = |base: Color| Swatch {
            base: pair(base, on_color(base)),
            weak: pair(mix(self.surface, base, 0.14), self.text),
            strong: pair(base, on_color(base)),
        };
        iced_palette::Palette {
            background: Background {
                base: background(self.canvas),
                weakest: background(self.sidebar),
                weaker: background(self.surface),
                weak: background(self.raised),
                neutral: background(self.hover),
                strong: background(self.border),
                stronger: pair(self.control_border, on_color(self.control_border)),
                strongest: pair(self.muted, on_color(self.muted)),
            },
            primary: Swatch {
                base: pair(self.accent, self.on_accent),
                weak: pair(self.accent_subtle, self.text),
                strong: pair(self.accent_hover, on_color(self.accent_hover)),
            },
            secondary: Swatch {
                base: background(self.surface),
                weak: background(self.sidebar),
                strong: background(self.hover),
            },
            success: swatch(self.success),
            warning: swatch(self.warning),
            danger: swatch(self.danger),
            is_dark: self.dark,
        }
    }
}

/// Opaque endpoint foregrounds are mathematical neutral tokens (L=0 and L=1).
pub fn on_color(background: Color) -> Color {
    if background.relative_contrast(Color::BLACK) >= background.relative_contrast(Color::WHITE) {
        Color::BLACK
    } else {
        Color::WHITE
    }
}

static PALETTES: LazyLock<[Palette; 15]> =
    LazyLock::new(|| ThemeId::ALL.map(|id| Palette::from_recipe(id.recipe())));

pub fn palette(id: ThemeId) -> &'static Palette {
    &PALETTES[id as usize]
}

/// Four-corner OKLCH gradient behind the lyrics surface when no cover art is
/// loaded. Reproduces Rustle's original teal gradient for Midnight.
pub fn backdrop(id: ThemeId) -> [Oklcha; 4] {
    let r = id.lyrics_variant().recipe();
    let h = r.accent_hue;
    let c = r.accent_chroma;
    [
        Oklcha::new(0.36, c * 0.32, h, 1.0),
        Oklcha::new(0.40, c * 0.39, h + 25.0, 1.0),
        Oklcha::new(0.28, c * 0.25, h + 45.0, 1.0),
        Oklcha::new(0.23, c * 0.18, h, 1.0),
    ]
}

fn palette_index(theme: &Theme) -> Option<usize> {
    let canvas = theme.palette().background.base.color;
    PALETTES.iter().position(|p| p.canvas == canvas)
}

pub fn colors(theme: &Theme) -> &'static Palette {
    if let Some(index) = palette_index(theme) {
        &PALETTES[index]
    } else if theme.palette().is_dark {
        palette(ThemeId::Midnight)
    } else {
        palette(ThemeId::Daybreak)
    }
}

fn make_theme(id: ThemeId) -> Theme {
    let p = palette(id);
    let seed = iced_palette::Seed {
        background: p.canvas,
        text: p.text,
        primary: p.accent,
        success: p.success,
        warning: p.warning,
        danger: p.danger,
    };
    Theme::custom_with_fn(format!("Kora {}", id.name()), seed, |_| p.iced())
}

static THEMES: LazyLock<[Theme; 15]> = LazyLock::new(|| ThemeId::ALL.map(make_theme));

pub fn application(id: ThemeId) -> Theme {
    THEMES[id as usize].clone()
}

fn meter_ramp(p: &Palette) -> [Color; 256] {
    std::array::from_fn(|i| {
        let t = i as f32 / 255.0;
        if t < 0.5 {
            mix(p.info, p.accent, t * 2.0)
        } else if t < 0.8 {
            mix(p.accent, p.warning, (t - 0.5) / 0.3)
        } else {
            mix(p.warning, p.danger, (t - 0.8) / 0.2)
        }
    })
}
static METERS: LazyLock<[[Color; 256]; 15]> =
    LazyLock::new(|| std::array::from_fn(|i| meter_ramp(&PALETTES[i])));
pub fn meter(theme: &Theme, level: f32) -> Color {
    let i = (level.clamp(0.0, 1.0) * 255.0).round() as usize;
    let index = palette_index(theme).unwrap_or_else(|| {
        if theme.palette().is_dark {
            ThemeId::Midnight as usize
        } else {
            ThemeId::Daybreak as usize
        }
    });
    METERS[index][i]
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn semantic_contrast_and_custom_modes() {
        for id in ThemeId::ALL {
            let theme = application(id);
            assert_eq!(theme.palette().is_dark, id.is_dark(), "{id:?}");
            let p = colors(&theme);
            assert_eq!(p.canvas, palette(id).canvas, "{id:?}");
            for bg in [
                p.canvas,
                p.sidebar,
                p.surface,
                p.raised,
                p.hover,
                p.accent_subtle,
            ] {
                for fg in [p.text, p.secondary, p.muted] {
                    assert!(fg.relative_contrast(bg) >= 4.5, "{id:?}, {fg:?} on {bg:?}");
                }
            }
            for bg in [
                p.accent,
                p.accent_hover,
                p.accent_pressed,
                p.danger,
                p.danger_hover,
                p.success,
                p.warning,
                p.info,
            ] {
                assert!(on_color(bg).relative_contrast(bg) >= 4.5, "{id:?}, {bg:?}");
            }
            assert!(p.on_accent.relative_contrast(p.accent_hover) >= 4.5);
            assert!(p.on_accent.relative_contrast(p.accent_pressed) >= 4.5);
            assert!(p.control_border.relative_contrast(p.surface) >= 3.0);
        }
    }

    #[test]
    fn theme_table_matches_enum_discriminants() {
        for (index, id) in ThemeId::ALL.iter().enumerate() {
            assert_eq!(*id as usize, index);
        }
    }

    #[test]
    fn theme_canvases_are_distinct() {
        for (i, a) in ThemeId::ALL.iter().enumerate() {
            for b in &ThemeId::ALL[i + 1..] {
                assert_ne!(
                    palette(*a).canvas,
                    palette(*b).canvas,
                    "{a:?} and {b:?} share a canvas"
                );
            }
        }
    }

    fn luminance(rgb: [f32; 3]) -> f32 {
        0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2]
    }

    #[test]
    fn atmosphere_table_covers_every_theme() {
        for id in ThemeId::ALL {
            let a = id.atmosphere();
            assert_eq!(a.dark, id.is_dark(), "{id:?}");
            assert!(
                matches!(a.pattern.id(), 0.0..=2.0),
                "{:?} invalid pattern",
                id
            );
            for c in a.srgb() {
                assert!(c.a == 1.0, "{id:?} atmosphere color must be opaque");
            }
            for rgb in a.linear() {
                for v in rgb {
                    assert!((0.0..=1.0).contains(&v), "{id:?} linear {v}");
                }
            }
        }
    }

    #[test]
    fn atmosphere_keeps_muted_text_above_glass_contrast_floor() {
        // Mirrors the shader composite at the brightest allowed glow:
        // dark = base + 0.30 * rgb under 82% main glass,
        // light = mix(base, rgb, 0.8) under 70% main glass.
        for id in ThemeId::ALL {
            let p = palette(id);
            let a = id.atmosphere();
            let base = linear_rgb(p.canvas);
            let peak = a
                .linear()
                .into_iter()
                .max_by(|x, y| luminance(*x).total_cmp(&luminance(*y)))
                .unwrap();
            let (glass_alpha, under) = if a.dark {
                (
                    0.82,
                    std::array::from_fn::<f32, 3, _>(|i| base[i] + 0.30 * peak[i]),
                )
            } else {
                (
                    0.70,
                    std::array::from_fn::<f32, 3, _>(|i| base[i] * 0.2 + peak[i] * 0.8),
                )
            };
            let bg = std::array::from_fn::<f32, 3, _>(|i| {
                glass_alpha * base[i] + (1.0 - glass_alpha) * under[i]
            });
            let bg_color = Color::from_linear_rgba(bg[0], bg[1], bg[2], 1.0);
            let contrast = p.muted.relative_contrast(bg_color);
            assert!(contrast >= 4.5, "{id:?} muted on glass is {contrast:.2}");
        }
    }

    #[test]
    fn midnight_backdrop_keeps_original_teal_gradient() {
        let corners = backdrop(ThemeId::Midnight);
        let expected = [
            Oklcha::new(0.36, 0.045, 185.0, 1.0),
            Oklcha::new(0.40, 0.055, 210.0, 1.0),
            Oklcha::new(0.28, 0.035, 230.0, 1.0),
            Oklcha::new(0.23, 0.025, 185.0, 1.0),
        ];
        for (actual, expected) in corners.into_iter().zip(expected) {
            for (a, e) in actual.lab().into_iter().zip(expected.lab()) {
                assert!((a - e).abs() < 1e-3, "{a} vs {e}");
            }
        }
    }
}
