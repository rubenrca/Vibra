use std::borrow::Cow;

use gpui::{
    AnyElement, AssetSource, IntoElement, ParentElement, Rgba, SharedString, Styled, div,
    prelude::*, px,
};

use crate::infrastructure::automation::{AgentAttention, AgentRuntimeState};
use crate::ui::theme::colors;
use crate::ui::tiles::{Tile, tile_width};

macro_rules! bundled_assets {
    ($(($key:literal, $rel:literal)),+ $(,)?) => {
        impl AssetSource for VibraAssets {
            fn load(&self, path: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
                Ok(match path {
                    $(
                        $key => Some(Cow::Borrowed(include_bytes!(concat!(
                            "../../Resources/",
                            $rel
                        )))),
                    )+
                    _ => None,
                })
            }

            fn list(&self, path: &str) -> anyhow::Result<Vec<SharedString>> {
                const ASSETS: &[&str] = &[$($key),+];
                let prefix = path.trim_matches('/');
                Ok(ASSETS
                    .iter()
                    .copied()
                    .filter(|asset| prefix.is_empty() || asset.starts_with(prefix))
                    .map(SharedString::from)
                    .collect())
            }
        }
    };
}

/// Bundled agent brand marks served through GPUI's asset source.
pub struct VibraAssets;

bundled_assets! {
    ("space-marks/drift.svg", "SpaceMarks/drift.svg"),
    ("space-marks/fan.svg", "SpaceMarks/fan.svg"),
    ("space-marks/fold.svg", "SpaceMarks/fold.svg"),
    ("space-marks/halo.svg", "SpaceMarks/halo.svg"),
    ("space-marks/lens.svg", "SpaceMarks/lens.svg"),
    ("space-marks/pleat.svg", "SpaceMarks/pleat.svg"),
    ("space-marks/silk.svg", "SpaceMarks/silk.svg"),
    ("space-marks/split.svg", "SpaceMarks/split.svg"),
    ("space-marks/sweep.svg", "SpaceMarks/sweep.svg"),
    ("space-marks/veil.svg", "SpaceMarks/veil.svg"),
    ("tile-marks/amp.svg", "TileMarks/amp.svg"),
    ("tile-marks/bash.svg", "TileMarks/bash.svg"),
    ("tile-marks/btop.svg", "TileMarks/btop.svg"),
    ("tile-marks/bun.svg", "TileMarks/bun.svg"),
    ("tile-marks/changes.svg", "TileMarks/changes.svg"),
    ("tile-marks/cluster.svg", "TileMarks/cluster.svg"),
    ("tile-marks/containers.svg", "TileMarks/containers.svg"),
    ("tile-marks/cursor.svg", "TileMarks/cursor.svg"),
    ("tile-marks/database.svg", "TileMarks/database.svg"),
    ("tile-marks/editor.svg", "TileMarks/editor.svg"),
    ("tile-marks/fish.svg", "TileMarks/fish.svg"),
    ("tile-marks/gemini.svg", "TileMarks/gemini.svg"),
    ("tile-marks/git.svg", "TileMarks/git.svg"),
    ("tile-marks/goose.svg", "TileMarks/goose.svg"),
    ("tile-marks/htop.svg", "TileMarks/htop.svg"),
    ("tile-marks/k9s.svg", "TileMarks/k9s.svg"),
    ("tile-marks/monitor.svg", "TileMarks/monitor.svg"),
    ("tile-marks/nano.svg", "TileMarks/nano.svg"),
    ("tile-marks/neovim.svg", "TileMarks/neovim.svg"),
    ("tile-marks/node.svg", "TileMarks/node.svg"),
    ("tile-marks/opencode.svg", "TileMarks/opencode.svg"),
    ("tile-marks/pi.svg", "TileMarks/pi.svg"),
    ("tile-marks/prompt.svg", "TileMarks/prompt.svg"),
    ("tile-marks/python.svg", "TileMarks/python.svg"),
    ("tile-marks/rust.svg", "TileMarks/rust.svg"),
    ("tile-marks/ssh.svg", "TileMarks/ssh.svg"),
    ("tile-marks/turbo.svg", "TileMarks/turbo.svg"),
    ("tile-marks/vim.svg", "TileMarks/vim.svg"),
    ("tile-marks/vite.svg", "TileMarks/vite.svg"),
    ("tile-marks/zsh.svg", "TileMarks/zsh.svg"),
    ("chrome-icons/copy.svg", "ChromeIcons/copy.svg"),
    ("chrome-icons/artifact.svg", "ChromeIcons/artifact.svg"),
    ("chrome-icons/move-to-tab.svg", "ChromeIcons/move-to-tab.svg"),
    ("chrome-icons/coffee.svg", "ChromeIcons/coffee.svg"),
    ("chrome-icons/coffee-steam.svg", "ChromeIcons/coffee-steam.svg"),
    ("chrome-icons/git-merge.svg", "ChromeIcons/git-merge.svg"),
    ("chrome-icons/issue-canceled.svg", "ChromeIcons/issue-canceled.svg"),
    ("chrome-icons/issue-closed.svg", "ChromeIcons/issue-closed.svg"),
    ("chrome-icons/issue-open.svg", "ChromeIcons/issue-open.svg"),
    ("chrome-icons/filter.svg", "ChromeIcons/filter.svg"),
    ("chrome-icons/github.svg", "ChromeIcons/github.svg"),
    ("agent-marks/aider.svg", "AgentMarks/aider.svg"),
    ("agent-marks/amp.svg", "AgentMarks/amp.svg"),
    ("agent-marks/claude.svg", "AgentMarks/claude.svg"),
    ("agent-marks/codex.svg", "AgentMarks/codex.svg"),
    ("agent-marks/cursor.svg", "AgentMarks/cursor.svg"),
    ("agent-marks/gemini.svg", "AgentMarks/gemini.svg"),
    ("agent-marks/goose.svg", "AgentMarks/goose.svg"),
    ("agent-marks/grok.svg", "AgentMarks/grok.svg"),
    ("agent-marks/opencode.svg", "AgentMarks/opencode.svg"),
    ("agent-marks/pi.svg", "AgentMarks/pi.svg"),
    ("file-icons/folder.svg", "FileIcons/folder.svg"),
    ("file-icons/folder-open.svg", "FileIcons/folder-open.svg"),
    ("file-icons/file.svg", "FileIcons/file.svg"),
    ("chrome-icons/files.svg", "ChromeIcons/files.svg"),
    ("chrome-icons/terminal.svg", "ChromeIcons/terminal.svg"),
    ("chrome-icons/prompt.svg", "ChromeIcons/prompt.svg"),
    ("chrome-icons/folder.svg", "ChromeIcons/folder.svg"),
    ("chrome-icons/plus.svg", "ChromeIcons/plus.svg"),
    ("chrome-icons/paperclip.svg", "ChromeIcons/paperclip.svg"),
    ("chrome-icons/ellipsis.svg", "ChromeIcons/ellipsis.svg"),
    ("chrome-icons/git-branch.svg", "ChromeIcons/git-branch.svg"),
    ("chrome-icons/open-external.svg", "ChromeIcons/open-external.svg"),
    ("chrome-icons/chevron-down.svg", "ChromeIcons/chevron-down.svg"),
    ("chrome-icons/chevron-up.svg", "ChromeIcons/chevron-up.svg"),
    ("chrome-icons/fold-vertical.svg", "ChromeIcons/fold-vertical.svg"),
    ("chrome-icons/unfold-vertical.svg", "ChromeIcons/unfold-vertical.svg"),
    ("chrome-icons/chevron-right.svg", "ChromeIcons/chevron-right.svg"),
    ("chrome-icons/chevron-left.svg", "ChromeIcons/chevron-left.svg"),
    ("chrome-icons/diff-split.svg", "ChromeIcons/diff-split.svg"),
    ("chrome-icons/diff-unified.svg", "ChromeIcons/diff-unified.svg"),
    ("chrome-icons/wrap.svg", "ChromeIcons/wrap.svg"),
    ("chrome-icons/comment.svg", "ChromeIcons/comment.svg"),
    ("chrome-icons/send.svg", "ChromeIcons/send.svg"),
    ("chrome-icons/close.svg", "ChromeIcons/close.svg"),
    ("chrome-icons/search.svg", "ChromeIcons/search.svg"),
    ("chrome-icons/inbox.svg", "ChromeIcons/inbox.svg"),
    ("chrome-icons/palette.svg", "ChromeIcons/palette.svg"),
    ("chrome-icons/shield.svg", "ChromeIcons/shield.svg"),
    ("chrome-icons/sun.svg", "ChromeIcons/sun.svg"),
    ("chrome-icons/moon.svg", "ChromeIcons/moon.svg"),
    ("chrome-icons/settings.svg", "ChromeIcons/settings.svg"),
    ("chrome-icons/check.svg", "ChromeIcons/check.svg"),
    ("chrome-icons/git-pull-request.svg", "ChromeIcons/git-pull-request.svg"),
    ("chrome-icons/git-commit.svg", "ChromeIcons/git-commit.svg"),
    ("chrome-icons/maximize.svg", "ChromeIcons/maximize.svg"),
    ("chrome-icons/phone.svg", "ChromeIcons/phone.svg"),
    ("chrome-icons/desktop.svg", "ChromeIcons/desktop.svg"),
    ("chrome-icons/eye.svg", "ChromeIcons/eye.svg"),
    ("chrome-icons/history.svg", "ChromeIcons/history.svg"),
    ("chrome-icons/code.svg", "ChromeIcons/code.svg"),
    ("chrome-icons/minimize.svg", "ChromeIcons/minimize.svg"),
    ("chrome-icons/refresh.svg", "ChromeIcons/refresh.svg"),
    ("chrome-icons/sparkles.svg", "ChromeIcons/sparkles.svg"),
    ("chrome-icons/minus.svg", "ChromeIcons/minus.svg"),
    ("chrome-icons/file-plus.svg", "ChromeIcons/file-plus.svg"),
    ("chrome-icons/folder-plus.svg", "ChromeIcons/folder-plus.svg"),
    ("chrome-icons/collapse-all.svg", "ChromeIcons/collapse-all.svg"),
    ("chrome-icons/grip.svg", "ChromeIcons/grip.svg"),
    ("chrome-icons/split-view.svg", "ChromeIcons/split-view.svg"),
    ("chrome-icons/panel-left.svg", "ChromeIcons/panel-left.svg"),
    ("chrome-icons/panel-right.svg", "ChromeIcons/panel-right.svg"),
    ("chrome-icons/pin.svg", "ChromeIcons/pin.svg"),
    ("chrome-icons/pin-off.svg", "ChromeIcons/pin-off.svg"),
    ("chrome-icons/pencil.svg", "ChromeIcons/pencil.svg"),
    ("chrome-icons/folder-open.svg", "ChromeIcons/folder-open.svg"),
    ("chrome-icons/trash.svg", "ChromeIcons/trash.svg"),
    ("chrome-icons/rows.svg", "ChromeIcons/rows.svg"),
    ("chrome-icons/worktree.svg", "ChromeIcons/worktree.svg"),
    ("chrome-icons/repository.svg", "ChromeIcons/repository.svg"),
    ("chrome-icons/activity.svg", "ChromeIcons/activity.svg"),
    ("chrome-icons/arrow-up.svg", "ChromeIcons/arrow-up.svg"),
}

pub fn agent_status_color(
    state: Option<AgentRuntimeState>,
    attention: Option<AgentAttention>,
) -> Option<Rgba> {
    match (state, attention) {
        (Some(AgentRuntimeState::Waiting), Some(AgentAttention::Permission)) => {
            Some(colors().danger)
        }
        (Some(AgentRuntimeState::Waiting), _) => Some(colors().warning),
        (Some(AgentRuntimeState::Working), _) => Some(colors().accent),
        (Some(AgentRuntimeState::Idle), _) => Some(colors().subtle),
        (None, _) => None,
    }
}

pub fn agent_tile(kind: Option<&str>, size: f32) -> gpui::Div {
    kind.and_then(Tile::agent)
        .unwrap_or(Tile::TERMINAL)
        .render(size)
}

pub fn icon_tile(path: &'static str, size: f32) -> gpui::Div {
    Tile::tool(path).render(size)
}

/// Tiles a stack shows: the front one and up to two peeking out behind it.
const STACK_DEPTH: usize = 3;
/// How far each tile behind peeks out past the one in front of it.
const STACK_PEEK: f32 = 6.0;
/// How much smaller each tile behind is than the one in front of it.
const STACK_SHRINK: f32 = 2.0;
/// How high the leading tile arcs, against its size, on its way to the back.
const STACK_LIFT: f32 = 0.4;

/// A tile placed in a stack. Slot 0 is the front and 1 and 2 sit behind it;
/// a fractional slot is on its way between them. `lift` raises it.
struct PlacedTile {
    face: Tile,
    slot: f32,
    lift: f32,
}

/// Draws `tiles` back to front, `count` slots wide, with the status dot on
/// the front slot ringed in `surface`.
fn placed_stack(
    mut tiles: Vec<PlacedTile>,
    count: usize,
    size: f32,
    status: Option<(Rgba, f32)>,
    surface: gpui::Hsla,
) -> AnyElement {
    tiles.sort_by(|a, b| b.slot.total_cmp(&a.slot));
    let last = (count.max(1) - 1) as f32;
    let width = tile_width(size);
    let tiles = tiles.into_iter().map(|tile| {
        let tile_size = size - STACK_SHRINK * tile.slot;
        // Only a stack fans out. Follow the slot through the focus animation.
        let tilt = -5.0 * (last - tile.slot).clamp(0.0, 1.0);
        let opacity = (1.0 - 0.06 * tile.slot.min(2.0)) * (1.0 + last - tile.slot).clamp(0.0, 1.0);
        tile.face
            .render_at_angle(tile_size, tilt)
            .absolute()
            .left(px(width + STACK_PEEK * tile.slot - tile_width(tile_size)))
            .top(px((size - tile_size) / 2.0 - tile.lift))
            .opacity(opacity)
    });
    div()
        .relative()
        .flex_none()
        .w(px(width + STACK_PEEK * last))
        .h(px(size))
        .children(tiles)
        .when_some(status, |stack, (color, opacity)| {
            stack.child(
                div()
                    .absolute()
                    .top(px(-2.0))
                    .left(px(width - 7.0))
                    .size(px(9.0))
                    .rounded_full()
                    .border(px(1.0))
                    .border_color(surface)
                    .bg(color)
                    .opacity(opacity),
            )
        })
        .into_any_element()
}

/// The dot for an agent's state; an idle agent shows none.
fn stack_status(
    state: Option<AgentRuntimeState>,
    attention: Option<AgentAttention>,
) -> Option<Rgba> {
    match state {
        Some(AgentRuntimeState::Idle) | None => None,
        _ => agent_status_color(state, attention),
    }
}

/// A tab's panes as a stack of tiles: the focused one in front, up to two
/// more peeking out behind it. A dot on the front tile tells what its agent
/// is doing, ringed in `surface` (the color the tab sits on).
pub fn agent_tile_stack(
    faces: &[Tile],
    state: Option<AgentRuntimeState>,
    attention: Option<AgentAttention>,
    surface: impl Into<gpui::Hsla>,
    size: f32,
) -> AnyElement {
    let count = faces.len().clamp(1, STACK_DEPTH);
    let tiles = (0..count)
        .map(|index| PlacedTile {
            face: faces.get(index).copied().unwrap_or(Tile::TERMINAL),
            slot: index as f32,
            lift: 0.0,
        })
        .collect();
    let status = stack_status(state, attention).map(|color| (color, 1.0));
    placed_stack(tiles, count, size, status, surface.into())
}

/// The stack `progress` (0 to 1) of the way from `from` to `to`, each a
/// tab's panes front first. Every tile slides from its old slot to its new
/// one, so the pane taking focus comes forward while the one that led arcs
/// up and over the others on its way back. A pane new to the stack rises in
/// from behind it.
pub fn agent_tile_stack_shuffle<Id: PartialEq>(
    from: &[(Id, Tile)],
    to: &[(Id, Tile)],
    progress: f32,
    state: Option<AgentRuntimeState>,
    attention: Option<AgentAttention>,
    surface: impl Into<gpui::Hsla>,
    size: f32,
) -> AnyElement {
    let count = to.len().clamp(1, STACK_DEPTH);
    let behind = STACK_DEPTH as f32;
    let tiles = to
        .iter()
        .take(count)
        .enumerate()
        .map(|(index, (id, face))| {
            let end = index as f32;
            let start = from
                .iter()
                .position(|(previous, _)| previous == id)
                .map_or(behind, |slot| (slot as f32).min(behind));
            let leaving_front = start == 0.0 && end > 0.0;
            PlacedTile {
                face: *face,
                slot: start + (end - start) * progress,
                lift: if leaving_front {
                    STACK_LIFT * size * (std::f32::consts::PI * progress).sin()
                } else {
                    0.0
                },
            }
        })
        .collect();
    let status = stack_status(state, attention).map(|color| (color, progress));
    placed_stack(tiles, count, size, status, surface.into())
}

/// The pane menu uses the same tile as the tab and its drag preview.
pub fn pane_badge(
    face: Tile,
    state: Option<AgentRuntimeState>,
    attention: Option<AgentAttention>,
) -> AnyElement {
    div()
        .h(px(18.0))
        .flex_none()
        .flex()
        .items_center()
        .gap(px(4.0))
        .child(face.render(16.0))
        .when_some(agent_status_color(state, attention), |badge, color| {
            badge.child(div().size(px(4.0)).flex_none().rounded_full().bg(color))
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permission_uses_danger_instead_of_waiting_warning() {
        assert_eq!(
            agent_status_color(
                Some(AgentRuntimeState::Waiting),
                Some(AgentAttention::Permission)
            ),
            Some(colors().danger)
        );
        assert_eq!(
            agent_status_color(Some(AgentRuntimeState::Waiting), None),
            Some(colors().warning)
        );
    }

    #[test]
    fn assets_load_embedded_marks() {
        let assets = VibraAssets;
        let bytes = assets
            .load("agent-marks/claude.svg")
            .unwrap()
            .expect("claude mark should be embedded");
        assert!(bytes.starts_with(b"<svg") || bytes.starts_with(b"<?xml"));
        let files = assets
            .load("chrome-icons/files.svg")
            .unwrap()
            .expect("files tab icon should be embedded");
        assert!(files.starts_with(b"<svg") || files.starts_with(b"<?xml"));
        assert!(assets.load("missing.svg").unwrap().is_none());
    }
}
