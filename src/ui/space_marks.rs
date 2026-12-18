//! A name gives a space the same mark in the sidebar, menus and Activity.
use std::sync::OnceLock;
use std::time::Instant;

use gpui::{Div, Transformation, div, prelude::*, px, rgb, size, svg};

use crate::ui::theme::{colors, with_alpha};
use crate::ui::tiles::{Finish, tile_width};

/// What the agents in a space are doing, as its mark shows it. Later states
/// outrank earlier ones when a space runs several agents.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SpaceActivity {
    /// No agent runs in the space: no badge.
    Quiet,
    /// An agent is open but done: a steady dot.
    Idle,
    /// An agent is working: the badge pulses slowly.
    Working,
    /// An agent waits for an answer or a permission: the badge pulses fast.
    NeedsYou,
}

impl SpaceActivity {
    /// The badge moves only while an agent works or waits.
    pub fn moves(self) -> bool {
        matches!(self, Self::Working | Self::NeedsYou)
    }

    fn speed(self) -> f32 {
        match self {
            Self::Working => 0.64,
            Self::NeedsYou => 1.4,
            Self::Quiet | Self::Idle => 0.0,
        }
    }
}

// The first two colors shade the entire tile. GPUI tints the transparent
// vector artwork with the third, preserving its gradients and overlapping folds.
const PALETTES: [(Finish, u32); 10] = [
    (Finish(0xff7852, 0xac1659), 0xffe2a1),
    (Finish(0xffab2d, 0xdd3526), 0xfff1ad),
    (Finish(0xffda61, 0xdf671b), 0xfffbd3),
    (Finish(0x91db39, 0x08694f), 0xe5ff9a),
    (Finish(0x31d4ab, 0x034c67), 0xbcffd6),
    (Finish(0x23d8e4, 0x16368d), 0xadfff4),
    (Finish(0x458bff, 0x222780), 0x98f5ff),
    (Finish(0x916aff, 0x352096), 0xffbfe8),
    (Finish(0xd164ef, 0x4a179e), 0xffcee3),
    (Finish(0xff699a, 0x9b155f), 0xffdbaf),
];

const PATTERNS: [&str; 10] = [
    "space-marks/silk.svg",
    "space-marks/fold.svg",
    "space-marks/halo.svg",
    "space-marks/pleat.svg",
    "space-marks/drift.svg",
    "space-marks/split.svg",
    "space-marks/lens.svg",
    "space-marks/sweep.svg",
    "space-marks/veil.svg",
    "space-marks/fan.svg",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SpaceMark {
    path: &'static str,
    orientation: usize,
    finish: Finish,
    highlight: u32,
}

impl SpaceMark {
    fn for_name(name: &str) -> Self {
        let mut random = Mulberry32(fnv1a(name));
        let path = PATTERNS[random.index(PATTERNS.len())];
        let orientation = random.index(4);
        let (finish, highlight) = PALETTES[random.index(PALETTES.len())];
        Self {
            path,
            orientation,
            finish,
            highlight,
        }
    }
}

pub fn space_tile(name: &str, activity: SpaceActivity, height: f32) -> Div {
    let mark = SpaceMark::for_name(name);
    // Reflections preserve the 5:4 aspect ratio and the rounded clip in each SVG.
    let x = if mark.orientation & 1 == 0 { 1. } else { -1. };
    let y = if mark.orientation & 2 == 0 { 1. } else { -1. };
    let pattern = svg()
        .path(mark.path)
        .with_transformation(Transformation::scale(size(x, y)))
        .w(px(tile_width(height)))
        .h(px(height))
        .flex_none()
        .text_color(rgb(mark.highlight))
        .into_any_element();
    let tile = mark.finish.tile(height, 0., pattern);
    let color = match activity {
        SpaceActivity::Quiet => return tile,
        SpaceActivity::Idle => colors().subtle,
        SpaceActivity::Working => colors().accent,
        SpaceActivity::NeedsYou => colors().warning,
    };
    // Keep activity in the corner so the artwork remains visible.
    let mut badge = div()
        .absolute()
        .top(px(-2.))
        .right(px(-2.))
        .size(px(9.))
        .rounded_full()
        .bg(color)
        .border_1()
        .border_color(colors().background);
    if activity.moves() {
        let phase = (clock_seconds() * f64::from(activity.speed())).fract() as f32;
        let spread = 4. * phase;
        badge = badge.child(
            div()
                .absolute()
                .top(px(-1. - spread))
                .left(px(-1. - spread))
                .size(px(9. + 2. * spread))
                .rounded_full()
                .border(px(1.5))
                .border_color(with_alpha(color, 0.9 * (1. - phase))),
        );
    }
    tile.child(badge)
}

/// Seconds on one clock shared by every tile, so pulses keep their place
/// between frames.
fn clock_seconds() -> f64 {
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    EPOCH.get_or_init(Instant::now).elapsed().as_secs_f64()
}

/// FNV-1a over UTF-8: stable across launches and Rust releases.
fn fnv1a(text: &str) -> u32 {
    text.bytes().fold(0x811c_9dc5_u32, |hash, byte| {
        (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
    })
}

/// Mulberry32, matching the prototype's generator bit for bit.
struct Mulberry32(u32);

impl Mulberry32 {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x6d2b_79f5);
        let a = self.0;
        let mut t = (a ^ (a >> 15)).wrapping_mul(1 | a);
        t = t.wrapping_add((t ^ (t >> 7)).wrapping_mul(61 | t)) ^ t;
        f64::from(t ^ (t >> 14)) / 4_294_967_296.0
    }

    fn index(&mut self, len: usize) -> usize {
        ((self.next() * len as f64) as usize).min(len - 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_spaces_draw_from_the_same_pool_and_keep_their_colors() {
        for (name, pattern, color) in [
            ("~", 5, 4),
            ("Alpha", 6, 8),
            ("Alpha-api", 5, 4),
            ("Beta-api", 7, 3),
            ("Studio", 3, 7),
            ("Ñandú", 9, 0),
        ] {
            let mark = SpaceMark::for_name(name);
            assert_eq!(mark.path, PATTERNS[pattern], "{name}");
            assert_eq!((mark.finish, mark.highlight), PALETTES[color], "{name}");
            assert_eq!(mark, SpaceMark::for_name(name));
        }
        let orientations: std::collections::HashSet<_> = (0..64)
            .map(|i| SpaceMark::for_name(&format!("space-{i}")).orientation)
            .collect();
        assert_eq!(orientations.len(), 4);
    }

    #[test]
    fn all_space_patterns_are_bundled() {
        use crate::ui::agent_marks::VibraAssets;
        use gpui::AssetSource;
        for path in PATTERNS {
            assert!(VibraAssets.load(path).unwrap().is_some(), "{path}");
        }
    }

    #[test]
    fn only_working_and_waiting_spaces_move() {
        assert!(SpaceActivity::Working.moves());
        assert!(SpaceActivity::NeedsYou.moves());
        assert!(!SpaceActivity::Idle.moves());
        assert!(!SpaceActivity::Quiet.moves());
        assert!(SpaceActivity::NeedsYou.speed() > SpaceActivity::Working.speed());
    }
}
