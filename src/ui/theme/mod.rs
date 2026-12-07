//! App color roles and built-in palettes.
//!
//! UI code reads the active palette through [`colors`]. Preference resolution
//! (theme id + light/dark/system) lives in [`resolve`] / [`apply_preference`].
//! User Warp YAML / Ghostty files load from `~/.vibra/themes`.

use std::sync::atomic::{AtomicBool, AtomicU32};
use std::sync::{OnceLock, RwLock};

use gpui::{Hsla, Rgba, WindowAppearance, WindowBackgroundAppearance, rgb, rgba};

pub use crate::domain::appearance::{AppearanceMode, InterfaceStyle};

mod legibility;
mod palettes;
mod user;
use crate::ports::terminal::TerminalRgb;
pub use palettes::built_in_themes;
#[cfg(test)]
pub(crate) use palettes::{DEFAULT_THEME_ID, midnight_light, moss_dark};
use palettes::{midnight_dark, seed, theme_from_seed};
pub use user::{refresh_user_themes, user_themes, user_themes_directory};

pub use crate::ports::terminal::TerminalPalette;
use crate::ui::theme_import::ImportedScheme;

/// Family name of the bundled JetBrains Mono Variable font.
pub const MONO_FONT: &str = "JetBrains Mono";

static TRANSLUCENT: AtomicBool = AtomicBool::new(true);
static GLASS: AtomicBool = AtomicBool::new(false);
/// How much of the desktop shows through, as `f32` bits: see
/// [`set_transparency_level`].
static TRANSPARENCY_LEVEL: AtomicU32 = AtomicU32::new(0.5f32.to_bits());

/// Whether surfaces let the native backdrop show through. Only dark palettes
/// do: the desktop washes out light ones. The window setting can turn it off,
/// and platforms without a native backdrop are always opaque.
pub fn translucent() -> bool {
    cfg!(target_os = "macos")
        && TRANSLUCENT.load(std::sync::atomic::Ordering::Relaxed)
        && colors().is_dark()
}

pub fn set_translucent(enabled: bool) {
    TRANSLUCENT.store(enabled, std::sync::atomic::Ordering::Relaxed);
}

/// How much of the desktop a translucent window lets through, from 0.0
/// (every fill solid) to 1.0 (each at its thinnest).
pub fn set_transparency_level(level: f32) {
    let level = if level.is_finite() {
        level.clamp(0.0, 1.0)
    } else {
        0.5
    };
    TRANSPARENCY_LEVEL.store(level.to_bits(), std::sync::atomic::Ordering::Relaxed);
}

fn transparency_level() -> f32 {
    f32::from_bits(TRANSPARENCY_LEVEL.load(std::sync::atomic::Ordering::Relaxed))
}

/// How much a fill covers at the current transparency level: all of it at
/// 0.0, down to `thinnest` at 1.0.
fn cover(thinnest: f32) -> f32 {
    1.0 - (1.0 - thinnest) * transparency_level()
}

/// Whether the Glass style is in effect. It is made of the desktop showing
/// through, so it needs a translucent window: light palettes and a solid
/// window keep the Classic look whatever the setting says.
pub fn glass() -> bool {
    translucent() && GLASS.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn set_interface_style(style: InterfaceStyle) {
    GLASS.store(
        style == InterfaceStyle::Glass,
        std::sync::atomic::Ordering::Relaxed,
    );
}

/// Whether Glass sits on the system's Liquid Glass rather than the blur it
/// falls back to before macOS 26.
fn native_glass() -> bool {
    glass() && crate::infrastructure::window::native_glass_available()
}

/// Native window backdrop that matches [`translucent`] and [`glass`]. Liquid
/// Glass is a view of Vibra's own under a transparent window.
pub fn window_background() -> WindowBackgroundAppearance {
    if native_glass() {
        WindowBackgroundAppearance::Transparent
    } else if translucent() {
        WindowBackgroundAppearance::Blurred
    } else {
        WindowBackgroundAppearance::Opaque
    }
}

// Each fill below is given at full transparency; the transparency level
// scales it from solid toward that (see `cover`). The default level, halfway,
// gives Classic a window fill of 0.85. In Glass it gives a frame of frosted
// glass that lets about a quarter of the desktop through, under cards that
// stay nearly solid, as Rex does by default.

/// How much of the window fill covers the blurred desktop in Classic.
const CLASSIC_WINDOW_ALPHA: f32 = 0.7;
/// In Glass, over Liquid Glass that is itself tinted with the palette
/// ([`GLASS_TINT_ALPHA`]): the two cover about as much as Classic's fill,
/// but the glass keeps the desktop's color and light.
const GLASS_WINDOW_ALPHA: f32 = 0.0;
/// In Glass before macOS 26, over the plain blur.
const GLASS_BLUR_WINDOW_ALPHA: f32 = 0.4;
/// How strongly Liquid Glass leans toward the palette's window color.
const GLASS_TINT_ALPHA: f32 = 0.2;
/// A card's own fill in Glass, painted over the frame. With the frame under
/// it, a card covers the desktop about as much as in Classic, so terminals
/// and code read the same: the desktop shows through the frame, barely
/// through the cards.
const GLASS_CARD_ALPHA: f32 = 0.7;

/// The color Liquid Glass leans toward: the palette's window color.
pub fn glass_tint() -> Rgba {
    with_alpha(colors().background, cover(GLASS_TINT_ALPHA))
}

/// One continuous window fill over the native backdrop: denser in Classic,
/// thinner over Glass. Keep this separate from floating fills, which need
/// more opacity for readability.
pub fn window_surface() -> Hsla {
    let mut color: Hsla = colors().background.into();
    if native_glass() {
        color.a *= cover(GLASS_WINDOW_ALPHA);
    } else if glass() {
        color.a *= cover(GLASS_BLUR_WINDOW_ALPHA);
    } else if translucent() {
        color.a *= cover(CLASSIC_WINDOW_ALPHA);
    }
    color
}

/// Main panels tint the continuous window base. Never paint another full fill
/// here: stacking those layers would hide the native backdrop.
pub fn surface(color: impl Into<Hsla>) -> Hsla {
    surface_tint(color.into().into(), colors().background).into()
}

/// The frame the workspace cards float on: titlebar, sidebars, the gaps
/// between panes, and the status bar all share this one tone.
pub fn frame() -> Rgba {
    colors().sidebar
}

/// How much ink washes over the frame, against the cards.
pub(super) const FRAME_WASH: f32 = 0.05;

/// Sets the sidebar tone a step off the terminal, so cards read as floating
/// on it: lighter than the cards in dark palettes, darker in light ones.
/// Every palette gets the same step, whatever its own sidebar was. The step
/// stays small so the cards never read as holes in the frame.
pub(super) fn with_floating_frame(mut theme: Theme) -> Theme {
    theme.sidebar = mix(theme.terminal, theme.foreground, FRAME_WASH);
    theme
}

/// `surface` raised toward the viewer by `step` (1.0 is a selected control):
/// toward the foreground in dark palettes, toward white in light ones.
pub fn lift(surface: Rgba, step: f32) -> Rgba {
    let theme = colors();
    if theme.is_dark() {
        mix(surface, theme.foreground, 0.13 * step)
    } else {
        mix(surface, rgb(0xffffff), (0.9 * step).min(1.0))
    }
}

/// How far a hovered row or control rises, against a selected one's 1.0.
pub const HOVER_LIFT: f32 = 0.5;

/// A row or control under the pointer on the frame.
pub fn frame_hover() -> Rgba {
    surface_tint(lift(frame(), HOVER_LIFT), frame())
}

/// A selected row or control on the frame.
pub fn frame_selected() -> Rgba {
    surface_tint(lift(frame(), 1.0), frame())
}

/// Paint the frame once, directly over the window base. Chrome inside it
/// stays unfilled so the layers never stack.
pub fn frame_surface() -> Hsla {
    surface(frame())
}

/// A card's fill over the frame. Content inside a card tints relative to the
/// card's own color, never to the window base.
///
/// In Classic the card is a tint over the dense frame. Glass thins the frame
/// out, so a card paints its own color, partly see-through, to stay as
/// legible as in Classic.
pub fn card_surface(color: Rgba) -> Rgba {
    if glass() {
        Rgba {
            a: color.a * cover(GLASS_CARD_ALPHA),
            ..color
        }
    } else {
        surface_tint(color, frame())
    }
}

/// Text or a glyph drawn on a solid `fill`: white, unless near-black reads better.
pub fn content_on(fill: Rgba) -> Rgba {
    let (white, ink) = (rgb(0xffffff), rgb(0x1c1c1f));
    if legibility::contrast_ratio(white, fill) >= legibility::contrast_ratio(ink, fill) {
        white
    } else {
        ink
    }
}

/// Floating content needs its own fill to remain readable above other content.
/// Keep the 6% transparency at paint time; palette and foreground stay opaque.
pub fn floating_surface(color: impl Into<Hsla>) -> Hsla {
    let mut color = color.into();
    if translucent() {
        color.a *= 0.94;
    }
    color
}

/// Shared fill for app dialogs, menus, and tooltips, matching the sidebar tone.
/// Only the background is translucent; text and icons retain their full opacity.
pub fn popover_surface() -> Hsla {
    let mut color: Hsla = colors().sidebar.into();
    if translucent() {
        color.a *= 0.90;
    }
    color
}

/// Reproduce a nested surface as a tint over its parent instead of covering the
/// backdrop with another opaque fill. Equal colors need no additional paint.
pub fn surface_tint(color: Rgba, base: Rgba) -> Rgba {
    let channels = [(color.r, base.r), (color.g, base.g), (color.b, base.b)];
    let alpha = channels.iter().fold(0.0_f32, |alpha, &(target, base)| {
        alpha.max(if target > base {
            (target - base) / (1.0 - base)
        } else if target < base {
            (base - target) / base
        } else {
            0.0
        })
    });
    if alpha == 0.0 {
        return rgba(0x00000000);
    }
    let channel =
        |target: f32, base: f32| ((target - base * (1.0 - alpha)) / alpha).clamp(0.0, 1.0);
    Rgba {
        r: channel(color.r, base.r),
        g: channel(color.g, base.g),
        b: channel(color.b, base.b),
        a: alpha * color.a,
    }
}

/// Product color roles used across chrome, terminal shell, diffs, and editors.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Theme {
    pub background: Rgba,
    pub terminal: Rgba,
    pub titlebar: Rgba,
    pub sidebar: Rgba,
    pub panel: Rgba,
    pub elevated: Rgba,
    pub hover: Rgba,
    pub selection: Rgba,
    pub border_subtle: Rgba,
    pub foreground: Rgba,
    pub muted: Rgba,
    pub subtle: Rgba,
    pub success: Rgba,
    pub danger: Rgba,
    pub warning: Rgba,
    pub accent: Rgba,
    pub diff_added: Rgba,
    pub diff_added_bg: Rgba,
    pub diff_deleted: Rgba,
    pub diff_deleted_bg: Rgba,
    pub diff_hunk_bg: Rgba,
    /// Gutter behind line numbers in the diff viewer.
    pub gutter: Rgba,
    /// Soft vertical indent guides in the file tree.
    pub indent_guide: Rgba,
    /// Default folder icon tint.
    pub folder: Rgba,
    /// Git-modified name tint.
    pub git_modified: Rgba,
    /// Git-added / untracked name tint.
    pub git_added: Rgba,
    /// Git-deleted / conflict name tint.
    pub git_deleted: Rgba,
    /// Authentic terminal colors when the palette ships them.
    pub terminal_colors: Option<TerminalPalette>,
    /// Code colors when the palette ships them; otherwise they derive from
    /// the accent and status roles.
    pub syntax: Option<SyntaxColors>,
}

/// Code and Markdown colors a palette ships with its surfaces.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SyntaxColors {
    pub keyword: Rgba,
    pub function: Rgba,
    pub string: Rgba,
    pub type_name: Rgba,
    /// Markup element names.
    pub tag: Rgba,
    pub number: Rgba,
    pub comment: Rgba,
    pub property: Rgba,
    /// Attributes, decorators and annotations.
    pub meta: Rgba,
    pub heading: Rgba,
    pub link: Rgba,
}

impl Theme {
    pub fn is_dark(self) -> bool {
        relative_luminance(self.background) < 0.5
    }

    /// Links in rendered Markdown: the palette's own link color, or its accent.
    pub fn link(self) -> Rgba {
        self.syntax.map_or(self.accent, |syntax| syntax.link)
    }

    pub fn overlay(self) -> Rgba {
        let mut color = mix(self.background, rgb(0x000000), 0.4);
        color.a = if self.is_dark() { 0.36 } else { 0.20 };
        color
    }

    pub fn terminal_palette(self) -> TerminalPalette {
        self.terminal_colors
            .unwrap_or_else(|| self.synthesize_terminal_palette())
    }

    fn synthesize_terminal_palette(self) -> TerminalPalette {
        let dark = self.is_dark();
        let black = if dark {
            mix(self.terminal, self.foreground, 0.10)
        } else {
            mix(self.foreground, self.terminal, 0.14)
        };
        let white = if dark {
            mix(self.foreground, self.terminal, 0.08)
        } else {
            mix(self.terminal, self.foreground, 0.10)
        };
        let magenta = mix(
            self.danger,
            rgb(if dark { 0xc084fc } else { 0x7c3aed }),
            0.48,
        );
        let cyan = mix(
            self.accent,
            rgb(if dark { 0x22d3ee } else { 0x0e7490 }),
            0.42,
        );
        let normal = [
            black,
            self.danger,
            self.success,
            self.warning,
            self.accent,
            magenta,
            cyan,
            white,
        ];
        let lift = |color: Rgba| {
            if dark {
                mix(color, rgb(0xffffff), 0.16)
            } else {
                mix(color, rgb(0x000000), 0.12)
            }
        };
        let mut ansi = [TerminalRgb::new(0, 0, 0); 16];
        for (index, color) in normal.into_iter().enumerate() {
            ansi[index] = to_terminal_rgb(color);
            ansi[index + 8] = to_terminal_rgb(lift(color));
        }
        TerminalPalette {
            background: to_terminal_rgb(self.terminal),
            foreground: to_terminal_rgb(self.foreground),
            cursor: to_terminal_rgb(self.foreground),
            ansi,
        }
    }
}

pub(crate) fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let t = t.clamp(0.0, 1.0);
    Rgba {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
    }
}

pub(super) fn relative_luminance(color: Rgba) -> f32 {
    0.2126 * color.r + 0.7152 * color.g + 0.0722 * color.b
}

pub(super) fn with_alpha(mut color: Rgba, alpha: f32) -> Rgba {
    color.a = alpha.clamp(0.0, 1.0);
    color
}

/// Blend a soft 12% stroke over the actual surface, including its backdrop.
/// A fixed near-background color can disappear as the translucent window moves.
pub(super) fn subtle_border(foreground: Rgba) -> Rgba {
    with_alpha(foreground, 0.12)
}

pub fn to_terminal_rgb(color: Rgba) -> TerminalRgb {
    TerminalRgb::new(
        (color.r * 255.0).round().clamp(0.0, 255.0) as u8,
        (color.g * 255.0).round().clamp(0.0, 255.0) as u8,
        (color.b * 255.0).round().clamp(0.0, 255.0) as u8,
    )
}

#[cfg(test)]
pub fn terminal_palette() -> TerminalPalette {
    colors().terminal_palette()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeTone {
    Light,
    Dark,
}

impl ThemeTone {
    pub fn from_system_dark(system_dark: bool) -> Self {
        if system_dark { Self::Dark } else { Self::Light }
    }

    pub fn from_window_appearance(appearance: WindowAppearance) -> Self {
        match appearance {
            WindowAppearance::Light | WindowAppearance::VibrantLight => Self::Light,
            WindowAppearance::Dark | WindowAppearance::VibrantDark => Self::Dark,
        }
    }
}

/// A dual-mode palette shown as one card in Settings.
#[derive(Debug, Clone)]
pub struct ThemeFamily {
    pub id: String,
    pub label: String,
    pub light: Theme,
    pub dark: Theme,
}

impl ThemeFamily {
    pub fn colors(&self, tone: ThemeTone) -> Theme {
        match tone {
            ThemeTone::Light => self.light,
            ThemeTone::Dark => self.dark,
        }
    }

    /// Three swatches for the settings preview (sidebar, surface, accent).
    pub fn preview(&self, tone: ThemeTone) -> [Rgba; 3] {
        let colors = self.colors(tone);
        [colors.sidebar, colors.panel, colors.accent]
    }
}

fn pretty_label(raw: &str) -> String {
    raw.replace(['-', '_'], " ")
        .split_whitespace()
        .map(|word| {
            let mut characters = word.chars();
            match characters.next() {
                Some(first) => format!("{}{}", first.to_uppercase(), characters.as_str()),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn scheme_is_dark(scheme: &ImportedScheme) -> bool {
    scheme.dark.unwrap_or_else(|| {
        let red = ((scheme.background >> 16) & 0xff) as f32 / 255.0;
        let green = ((scheme.background >> 8) & 0xff) as f32 / 255.0;
        let blue = (scheme.background & 0xff) as f32 / 255.0;
        0.2126 * red + 0.7152 * green + 0.0722 * blue < 0.5
    })
}

fn theme_from_scheme(scheme: &ImportedScheme) -> Theme {
    let accent = scheme
        .accent
        .or(scheme.ansi[4])
        .unwrap_or(scheme.foreground);
    let danger = scheme.ansi[1].unwrap_or(0xdc2626);
    let success = scheme.ansi[2].unwrap_or(0x16a34a);
    let warning = scheme.ansi[3].unwrap_or(0xca8a04);
    let mut spec = seed(
        scheme.background,
        scheme.foreground,
        accent,
        danger,
        success,
        warning,
    );
    if let Some(cursor) = scheme.cursor.or(scheme.accent) {
        spec = spec.with_cursor(cursor);
    }
    if scheme.ansi.iter().any(Option::is_some) {
        let synthesized = theme_from_seed(spec).synthesize_terminal_palette();
        let mut ansi = [0u32; 16];
        for (index, color) in scheme.ansi.into_iter().enumerate() {
            ansi[index] = color.unwrap_or_else(|| {
                let rgb = synthesized.ansi[index];
                (u32::from(rgb.red) << 16) | (u32::from(rgb.green) << 8) | u32::from(rgb.blue)
            });
        }
        spec = spec.with_terminal(ansi);
    }
    legibility::legible(with_floating_frame(theme_from_seed(spec)))
}

/// Palettes retired for the workspace presets, each mapped to its closest one
/// so a saved choice keeps its hue.
const RETIRED_THEMES: [(&str, &str); 3] = [
    ("cinder", "ember"),
    ("violet", "orchid"),
    ("bloom", "rosewood"),
];

fn find_family(id: &str) -> Option<ThemeFamily> {
    let id = RETIRED_THEMES
        .iter()
        .find_map(|&(retired, preset)| (retired == id).then_some(preset))
        .unwrap_or(id);
    built_in_themes()
        .iter()
        .find(|family| family.id == id)
        .cloned()
        .or_else(|| user::find_user_theme(id))
}

fn family_by_id(id: &str) -> ThemeFamily {
    find_family(id).unwrap_or_else(|| built_in_themes()[0].clone())
}

/// Resolve known legacy IDs while retaining preferences for temporarily missing files.
pub(crate) fn available_theme_id(id: &str) -> Option<String> {
    find_family(id).map(|family| family.id)
}

pub fn canonicalize_theme_id(id: &str) -> String {
    family_by_id(id).id
}

pub fn resolve_tone(mode: AppearanceMode, system_dark: bool) -> ThemeTone {
    match mode {
        AppearanceMode::Light => ThemeTone::Light,
        AppearanceMode::Dark => ThemeTone::Dark,
        AppearanceMode::System => ThemeTone::from_system_dark(system_dark),
    }
}

pub fn resolve(theme_id: &str, mode: AppearanceMode, system_dark: bool) -> Theme {
    family_by_id(theme_id).colors(resolve_tone(mode, system_dark))
}

// ---------------------------------------------------------------------------
// Active palette (shared by all views during paint)
// ---------------------------------------------------------------------------

fn active_slot() -> &'static RwLock<Theme> {
    static SLOT: OnceLock<RwLock<Theme>> = OnceLock::new();
    SLOT.get_or_init(|| RwLock::new(midnight_dark()))
}

/// Colors currently painted by the app shell.
///
/// One `RwLock` read per thread per generation — later calls reuse a
/// thread-local copy until [`set_active`] bumps the generation.
pub fn colors() -> Theme {
    use std::cell::Cell;
    use std::sync::atomic::Ordering;

    thread_local! {
        static CACHED: Cell<Option<(u64, Theme)>> = const { Cell::new(None) };
    }

    let generation = theme_generation().load(Ordering::Acquire);
    CACHED.with(|cached| {
        if let Some((cached_generation, theme)) = cached.get()
            && cached_generation == generation
        {
            return theme;
        }
        let theme = *active_slot()
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        cached.set(Some((generation, theme)));
        theme
    })
}

fn theme_generation() -> &'static std::sync::atomic::AtomicU64 {
    use std::sync::atomic::AtomicU64;
    static GENERATION: AtomicU64 = AtomicU64::new(1);
    &GENERATION
}

pub fn generation() -> u64 {
    theme_generation().load(std::sync::atomic::Ordering::Acquire)
}

pub fn set_active(theme: Theme) {
    *active_slot()
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = theme;
    let generation = theme_generation().fetch_add(1, std::sync::atomic::Ordering::Release) + 1;
    crate::infrastructure::publish_terminal_palette(generation, theme.terminal_palette());
}

/// Resolve preference and install it as the active palette. Returns the result.
pub fn apply_preference(theme_id: &str, mode: AppearanceMode, system_dark: bool) -> Theme {
    let theme = resolve(theme_id, mode, system_dark);
    set_active(theme);
    theme
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn surface_tints_preserve_colors_when_composited() {
        for theme in [midnight_dark(), midnight_light()] {
            for base in [
                theme.background,
                theme.panel,
                theme.sidebar,
                rgb(0),
                rgb(0xffffff),
            ] {
                for target in [base, theme.elevated, theme.selection, theme.diff_added_bg] {
                    let tint = surface_tint(target, base);
                    assert!((0.0..=1.0).contains(&tint.a));
                    for (channel, base, target) in [
                        (tint.r, base.r, target.r),
                        (tint.g, base.g, target.g),
                        (tint.b, base.b, target.b),
                    ] {
                        let composited = channel * tint.a + base * (1.0 - tint.a);
                        assert!((composited - target).abs() < 0.00001);
                    }
                }
            }
        }
    }

    #[test]
    fn catalog_ids_are_unique_and_default_resolves() {
        let mut seen = std::collections::HashSet::new();
        for family in built_in_themes() {
            assert!(
                seen.insert(family.id.clone()),
                "duplicate theme id {}",
                family.id
            );
            assert!(!family.label.is_empty());
            assert!(!family.id.starts_with("user:"));
        }
        assert_eq!(canonicalize_theme_id("missing"), DEFAULT_THEME_ID);
        for (retired, preset) in RETIRED_THEMES {
            assert!(!seen.contains(retired), "{retired} is still listed");
            assert_eq!(available_theme_id(retired).as_deref(), Some(preset));
        }
        assert_eq!(
            resolve(DEFAULT_THEME_ID, AppearanceMode::Dark, true).background,
            midnight_dark().background
        );
        assert_eq!(
            resolve(DEFAULT_THEME_ID, AppearanceMode::Light, false).background,
            midnight_light().background
        );
        assert_eq!(
            resolve("moss", AppearanceMode::System, true).accent,
            moss_dark().accent
        );
        assert!(built_in_themes().len() >= 30);
        for id in [
            "nord",
            "gruvbox",
            "catppuccin",
            "tokyo",
            "warp",
            "flexoki",
            "tokyo-storm",
            "catppuccin-frappe",
        ] {
            assert!(seen.contains(id), "missing theme id {id}");
        }
        assert!(resolve("nord", AppearanceMode::Dark, true).is_dark());
        assert!(!resolve("nord", AppearanceMode::Light, false).is_dark());
        assert!(resolve("gruvbox", AppearanceMode::Dark, true).is_dark());
        assert!(!resolve("solarized", AppearanceMode::Light, false).is_dark());
    }

    #[test]
    fn popular_palettes_keep_authentic_ansi() {
        let nord = resolve("nord", AppearanceMode::Dark, true).terminal_palette();
        assert_eq!(nord.ansi[0], TerminalRgb::new(0x3b, 0x42, 0x52));
        assert_eq!(nord.ansi[1], TerminalRgb::new(0xbf, 0x61, 0x6a));
        assert_eq!(nord.ansi[5], TerminalRgb::new(0xb4, 0x8e, 0xad));
        let gruvbox = resolve("gruvbox", AppearanceMode::Dark, true).terminal_palette();
        assert_eq!(gruvbox.ansi[5], TerminalRgb::new(0xb1, 0x62, 0x86));
        assert!(
            resolve("midnight", AppearanceMode::Dark, true)
                .terminal_colors
                .is_none()
        );
    }

    /// Both tests below swap the process-wide palette; run them one at a time.
    static ACTIVE_PALETTE: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn active_palette_round_trips() {
        let _guard = ACTIVE_PALETTE
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let before = colors();
        set_active(moss_dark());
        assert_eq!(colors().accent, moss_dark().accent);
        set_active(before);
    }

    #[test]
    fn surfaces_turn_opaque_when_translucency_is_off() {
        let _guard = ACTIVE_PALETTE
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let before = TRANSLUCENT.load(std::sync::atomic::Ordering::Relaxed);
        let palette = colors();
        set_active(midnight_dark());
        let background: Hsla = colors().background.into();

        set_translucent(false);
        assert!(!translucent());
        assert_eq!(window_background(), WindowBackgroundAppearance::Opaque);
        assert_eq!(window_surface().a, background.a);
        assert_eq!(floating_surface(colors().panel).a, colors().panel.a);
        assert_eq!(popover_surface().a, Hsla::from(colors().sidebar).a);

        set_translucent(true);
        // Platforms without a native backdrop stay opaque whatever the setting says.
        assert_eq!(translucent(), cfg!(target_os = "macos"));
        if translucent() {
            assert_eq!(window_background(), WindowBackgroundAppearance::Blurred);
            assert!(window_surface().a < background.a);
            assert!(floating_surface(colors().panel).a < colors().panel.a);
            assert!(popover_surface().a < Hsla::from(colors().sidebar).a);
        }

        // Light palettes stay solid with the setting on.
        set_active(midnight_light());
        assert!(!translucent());
        assert_eq!(window_background(), WindowBackgroundAppearance::Opaque);
        assert_eq!(window_surface().a, 1.0);

        set_active(palette);
        set_translucent(before);
    }

    #[test]
    fn transparency_level_scales_the_window_fill_from_solid() {
        let _guard = ACTIVE_PALETTE
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let translucent_before = TRANSLUCENT.load(std::sync::atomic::Ordering::Relaxed);
        let glass_before = GLASS.load(std::sync::atomic::Ordering::Relaxed);
        let level_before = TRANSPARENCY_LEVEL.load(std::sync::atomic::Ordering::Relaxed);
        let palette = colors();
        set_active(midnight_dark());
        set_translucent(true);
        set_interface_style(InterfaceStyle::Classic);
        let solid = colors().background.a;

        set_transparency_level(0.0);
        assert_eq!(window_surface().a, solid);
        // The default, halfway, keeps Classic's familiar fill.
        set_transparency_level(0.5);
        let half = window_surface().a;
        assert!((half - 0.85 * solid).abs() < 1e-5);
        set_transparency_level(1.0);
        assert!(window_surface().a < half);
        // Out-of-range and broken values never leave the range.
        set_transparency_level(4.0);
        assert_eq!(transparency_level(), 1.0);
        set_transparency_level(f32::NAN);
        assert_eq!(transparency_level(), 0.5);

        set_active(palette);
        set_translucent(translucent_before);
        GLASS.store(glass_before, std::sync::atomic::Ordering::Relaxed);
        TRANSPARENCY_LEVEL.store(level_before, std::sync::atomic::Ordering::Relaxed);
    }

    #[test]
    fn glass_thins_the_frame_and_keeps_cards_legible() {
        let _guard = ACTIVE_PALETTE
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let translucent_before = TRANSLUCENT.load(std::sync::atomic::Ordering::Relaxed);
        let glass_before = GLASS.load(std::sync::atomic::Ordering::Relaxed);
        let palette = colors();
        set_active(midnight_dark());
        set_translucent(true);

        set_interface_style(InterfaceStyle::Classic);
        assert!(!glass());
        let classic_window = window_surface().a;
        let classic_card = card_surface(colors().terminal);

        set_interface_style(InterfaceStyle::Glass);
        assert_eq!(glass(), cfg!(target_os = "macos"));
        if glass() {
            assert!(window_surface().a < classic_window);
            let card = card_surface(colors().terminal);
            assert_eq!((card.r, card.g, card.b), {
                let terminal = colors().terminal;
                (terminal.r, terminal.g, terminal.b)
            });
            assert!(card.a > classic_card.a);
            assert!(card.a < 1.0);
            assert!(glass_tint().a < 1.0);
            let expected = if crate::infrastructure::window::native_glass_available() {
                WindowBackgroundAppearance::Transparent
            } else {
                WindowBackgroundAppearance::Blurred
            };
            assert_eq!(window_background(), expected);
        }

        // Glass needs the translucent window: solid and light ones stay Classic.
        set_translucent(false);
        assert!(!glass());
        assert_eq!(window_background(), WindowBackgroundAppearance::Opaque);
        set_translucent(true);
        set_active(midnight_light());
        assert!(!glass());
        assert_eq!(window_surface().a, 1.0);

        set_active(palette);
        set_translucent(translucent_before);
        GLASS.store(glass_before, std::sync::atomic::Ordering::Relaxed);
    }

    #[test]
    fn terminal_palette_follows_the_active_theme() {
        let _guard = ACTIVE_PALETTE
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let before = colors();
        set_active(moss_dark());
        let moss = terminal_palette();
        assert_eq!(moss.background, to_terminal_rgb(moss_dark().terminal));
        assert_eq!(moss.foreground, to_terminal_rgb(moss_dark().foreground));
        assert_ne!(moss.background, to_terminal_rgb(midnight_dark().terminal));

        set_active(midnight_light());
        let light = terminal_palette();
        assert_eq!(light.background, to_terminal_rgb(midnight_light().terminal));
        assert_eq!(
            light.foreground,
            to_terminal_rgb(midnight_light().foreground)
        );
        assert_ne!(light.background, moss.background);
        assert!(midnight_light().overlay().a > 0.0);
        assert!(midnight_dark().is_dark());
        assert!(!midnight_light().is_dark());
        set_active(before);
    }
}
