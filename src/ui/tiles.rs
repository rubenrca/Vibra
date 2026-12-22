//! Small, opaque icons shared by the tab strip, panels and sidebar.
use gpui::{
    AnyElement, BoxShadow, Div, IntoElement, ParentElement, PathBuilder, Styled, Transformation,
    canvas, div, img, linear_color_stop, linear_gradient, point, px, radians, rgb, svg,
};

use crate::domain::agents::AgentKind;
use crate::ui::theme::{colors, with_alpha};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Finish(pub u32, pub u32);

/// All callers specify height. Keep the extra width in layout, including
/// the status dot and the indentation of a space's child rows.
pub(super) fn tile_width(height: f32) -> f32 {
    (height * 1.25).round()
}

impl Finish {
    pub(super) fn tile(self, height: f32, angle: f32, mark: AnyElement) -> Div {
        let width = tile_width(height);
        let radius = height * 0.26;
        let face = linear_gradient(
            180.0,
            linear_color_stop(rgb(self.0), 0.0),
            linear_color_stop(rgb(self.1), 1.0),
        );
        let edge = if colors().is_dark() {
            with_alpha(rgb(0x000000), 0.85)
        } else {
            with_alpha(rgb(0x312838), 0.22)
        };
        let rim = with_alpha(rgb(0xffffff), 0.36);
        let tile = div()
            .relative()
            .w(px(width))
            .h(px(height))
            .flex_none()
            .flex()
            .items_center()
            .justify_center();

        // Most tiles are axis-aligned and can use the renderer's fast quad.
        if angle == 0.0 {
            return tile
                .rounded(px(radius))
                .bg(face)
                .border(px(0.5))
                .border_color(rim)
                .shadow(vec![
                    BoxShadow {
                        color: with_alpha(rgb(0x000000), 0.24).into(),
                        offset: point(px(0.), px(0.7)),
                        blur_radius: px(1.),
                        spread_radius: px(0.),
                    },
                    BoxShadow {
                        color: edge.into(),
                        offset: point(px(0.), px(0.)),
                        blur_radius: px(0.),
                        spread_radius: px(0.75),
                    },
                ])
                .child(mark);
        }

        // GPUI only transforms SVGs. Draw the rounded backing about the same
        // center as the glyph when a split pane tilts the front of a stack.
        let backing = canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let layer = |expand: f32| {
                    let x = width * 0.5 + expand;
                    let y = height * 0.5 + expand;
                    let r = radius + expand;
                    let at = |x, y| point(px(x), px(y));
                    let mut path = PathBuilder::fill();
                    path.move_to(at(-x + r, -y));
                    path.line_to(at(x - r, -y));
                    path.curve_to(at(x, -y + r), at(x, -y));
                    path.line_to(at(x, y - r));
                    path.curve_to(at(x - r, y), at(x, y));
                    path.line_to(at(-x + r, y));
                    path.curve_to(at(-x, y - r), at(-x, y));
                    path.line_to(at(-x, -y + r));
                    path.curve_to(at(-x + r, -y), at(-x, -y));
                    path.close();
                    path.rotate(angle);
                    path.translate(bounds.center());
                    path.build()
                };
                if let Ok(path) = layer(0.9) {
                    window.paint_path(path, edge);
                }
                if let Ok(path) = layer(0.) {
                    window.paint_path(
                        path,
                        crate::ui::theme::mix(rgb(self.0), rgb(0xffffff), 0.38),
                    );
                }
                if let Ok(path) = layer(-0.5) {
                    window.paint_path(path, face);
                }
            },
        )
        .absolute()
        .inset_0();
        tile.child(backing).child(mark)
    }
}

/// Keep only artwork in the tab animation cache. The theme is resolved at paint time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Tile {
    path: &'static str,
    finish: Finish,
    // SVG width relative to the tile height. GPUI preserves the viewBox aspect ratio.
    scale: f32,
    ink: Option<u32>,
}

impl Tile {
    const fn new(path: &'static str, top: u32, bottom: u32, scale: f32) -> Self {
        Self {
            path,
            finish: Finish(top, bottom),
            scale,
            ink: Some(0xffffff),
        }
    }

    const fn tinted(self, ink: u32) -> Self {
        Self {
            ink: Some(ink),
            ..self
        }
    }

    // The four shells share a monochrome finish and a 32 × 24 drawing grid.
    pub(crate) const TERMINAL: Self = Self::new("tile-marks/prompt.svg", 0x303030, 0x090909, 0.95);
    pub(crate) const ARTIFACT: Self =
        Self::new("chrome-icons/artifact.svg", 0x759df6, 0x414abe, 0.8);

    pub(crate) fn agent(name: &str) -> Option<Self> {
        let kind = AgentKind::ALL
            .into_iter()
            .find(|kind| kind.display_name().eq_ignore_ascii_case(name))?;
        Some(match kind {
            AgentKind::Aider => {
                Self::new("agent-marks/aider.svg", 0x255943, 0x103329, 0.56).tinted(0xaaffca)
            }
            AgentKind::Amp => Self::new("tile-marks/amp.svg", 0xff7344, 0xee412e, 0.87),
            AgentKind::Claude => Self::new("agent-marks/claude.svg", 0xff9264, 0xe36339, 0.63),
            AgentKind::Codex => {
                Self::new("agent-marks/codex.svg", 0xffffff, 0xe9e9e8, 0.63).tinted(0x111111)
            }
            AgentKind::Cursor => {
                Self::new("tile-marks/cursor.svg", 0xfdfbf8, 0xdedbd6, 0.67).tinted(0x211f1c)
            }
            AgentKind::Gemini => Self {
                ink: None,
                ..Self::new("tile-marks/gemini.svg", 0xffffff, 0xeeeef2, 0.67)
            },
            AgentKind::Goose => {
                Self::new("tile-marks/goose.svg", 0xfdfdfc, 0xe2e2df, 0.68).tinted(0x111111)
            }
            AgentKind::Grok => Self::new("agent-marks/grok.svg", 0x2b2b2b, 0x090909, 0.70),
            AgentKind::OpenCode => {
                Self::new("tile-marks/opencode.svg", 0xf9f9f9, 0xdddddf, 0.58).tinted(0x161619)
            }
            AgentKind::Pi => {
                Self::new("tile-marks/pi.svg", 0xffffff, 0xe8e8e9, 0.53).tinted(0x181819)
            }
        })
    }

    /// Match the foreground executable, never arbitrary terminal text or a user alias.
    pub(crate) fn program(process: &str) -> Self {
        let name = process.rsplit('/').next().unwrap_or(process);
        match name {
            "zsh" | "-zsh" => Self {
                path: "tile-marks/zsh.svg",
                ..Self::TERMINAL
            },
            "bash" | "-bash" => Self {
                path: "tile-marks/bash.svg",
                ..Self::TERMINAL
            },
            "fish" | "-fish" => Self {
                path: "tile-marks/fish.svg",
                ..Self::TERMINAL
            },
            "ssh" | "mosh" | "mosh-client" | "sftp" | "scp" => {
                Self::new("tile-marks/ssh.svg", 0x359dce, 0x147ac6, 0.68)
            }
            "nvim" | "neovim" => Self::new("tile-marks/neovim.svg", 0x33c1ee, 0x009fd0, 0.65),
            "vim" | "vi" | "vimdiff" => Self::new("tile-marks/vim.svg", 0x45ae5a, 0x1a8b44, 0.70),
            "nano" => Self::new("tile-marks/nano.svg", 0xf5f1ff, 0xe0d5ff, 0.69).tinted(0x311f62),
            "emacs" | "hx" | "helix" | "micro" => {
                Self::new("tile-marks/editor.svg", 0x896bd2, 0x413582, 0.72)
            }
            "git" | "lazygit" | "tig" | "gitui" => {
                Self::new("tile-marks/git.svg", 0xffffff, 0xeeeeee, 0.70).tinted(0xf32918)
            }
            "gh" => Self::new("chrome-icons/github.svg", 0xffffff, 0xe5e9ec, 0.66).tinted(0x212830),
            "docker" | "docker-compose" | "lazydocker" | "podman" => {
                Self::new("tile-marks/containers.svg", 0x758aff, 0x4361f3, 0.72).tinted(0x0d111e)
            }
            "k9s" => Self::new("tile-marks/k9s.svg", 0x507afa, 0x2247ec, 0.80),
            "kubectl" | "minikube" => Self::new("tile-marks/cluster.svg", 0x5c88ff, 0x294ae3, 0.67),
            "tmux" | "screen" | "zellij" => {
                Self::new("chrome-icons/split-view.svg", 0x399c86, 0x196453, 0.8)
            }
            "htop" => Self::new("tile-marks/htop.svg", 0x434642, 0x161c1a, 0.62).tinted(0x8ff287),
            "btop" => Self::new("tile-marks/btop.svg", 0x501e18, 0x140a0b, 0.65).tinted(0xfa6241),
            "top" | "btm" => {
                Self::new("tile-marks/monitor.svg", 0xf1f3f5, 0xc9cdd1, 0.66).tinted(0x181b21)
            }
            "bun" => Self::new("tile-marks/bun.svg", 0xfff9ee, 0xeee2d1, 0.68).tinted(0x4a3528),
            "vite" => Self::new("tile-marks/vite.svg", 0xaa5cf7, 0x6131e1, 0.77),
            "turbo" => Self::new("tile-marks/turbo.svg", 0x526bff, 0xe438b8, 0.66),
            "node" | "nodejs" | "npm" | "pnpm" | "npx" | "yarn" => {
                Self::new("tile-marks/node.svg", 0x8bd359, 0x579e30, 0.66)
            }
            "cargo" | "rustc" | "rustup" => {
                Self::new("tile-marks/rust.svg", 0xffaf73, 0xe97737, 0.76).tinted(0x221811)
            }
            "sqlite3" | "psql" | "mysql" | "mariadb" | "duckdb" | "redis-cli" | "mongosh" => {
                Self::new("tile-marks/database.svg", 0x4d95cf, 0x304f9a, 0.74)
            }
            "python" | "python3" | "ipython" | "Python" => {
                Self::new("tile-marks/python.svg", 0x448bc7, 0x2263a4, 0.67)
            }
            _ if name.strip_prefix("python3.").is_some_and(|minor| {
                !minor.is_empty() && minor.bytes().all(|b| b.is_ascii_digit())
            }) =>
            {
                Self::program("python")
            }
            _ => Self::TERMINAL,
        }
    }

    pub(crate) fn tool(path: &'static str) -> Self {
        match path {
            "chrome-icons/repository.svg" | "chrome-icons/activity.svg" => Self {
                path,
                scale: 0.75,
                ..Self::TERMINAL
            },
            "chrome-icons/git-commit.svg" => Self::new(path, 0xe77342, 0xab3735, 0.67),
            "chrome-icons/diff-unified.svg" => {
                Self::new("tile-marks/changes.svg", 0x59d274, 0x29a340, 0.63)
            }
            "chrome-icons/folder.svg" => Self::new(path, 0x45a5dd, 0x2368aa, 0.67),
            _ => Self::new(path, 0x75859d, 0x41516b, 0.67),
        }
    }

    pub(crate) fn render(self, size: f32) -> Div {
        self.render_at_angle(size, 0.)
    }

    pub(super) fn render_at_angle(self, size: f32, angle: f32) -> Div {
        let extent = px((size * self.scale).round());
        let mark = match self.ink {
            Some(ink) => svg()
                .path(self.path)
                .size(extent)
                .flex_none()
                .with_transformation(Transformation::rotate(radians(angle.to_radians())))
                .text_color(rgb(ink))
                .into_any_element(),
            None => img(self.path).size(extent).flex_none().into_any_element(),
        };
        self.finish.tile(size, angle, mark)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::agent_marks::VibraAssets;
    use gpui::AssetSource;

    #[test]
    fn all_tile_marks_are_embedded() {
        let agents = AgentKind::ALL.map(|agent| Tile::agent(agent.display_name()).unwrap());
        let programs = [
            "ssh", "nvim", "vi", "nano", "git", "gh", "docker", "kubectl", "tmux", "htop", "node",
            "cargo", "psql", "python", "zsh", "bash", "fish", "bun", "vite", "turbo", "top",
            "btop", "k9s", "hx",
        ]
        .map(Tile::program);
        assert!(!programs.contains(&Tile::TERMINAL));
        let tools = ["chrome-icons/repository.svg", "chrome-icons/activity.svg"].map(Tile::tool);
        for tile in agents
            .into_iter()
            .chain(programs)
            .chain(tools)
            .chain([Tile::TERMINAL])
        {
            assert!(
                VibraAssets.load(tile.path).unwrap().is_some(),
                "{}",
                tile.path
            );
        }
        assert_eq!(Tile::agent("Grok").unwrap().ink, Some(0xffffff));
        assert_eq!(Tile::agent("Agent"), None);
    }

    #[test]
    fn repository_and_activity_match_the_terminal_palette() {
        for path in ["chrome-icons/repository.svg", "chrome-icons/activity.svg"] {
            let tile = Tile::tool(path);
            assert_eq!(tile.path, path);
            assert_eq!(tile.finish, Tile::TERMINAL.finish);
            assert_eq!(tile.ink, Tile::TERMINAL.ink);
        }
    }

    #[test]
    fn shells_and_programs_keep_their_own_marks() {
        assert_eq!(Tile::TERMINAL.ink, Some(0xffffff));
        for shell in ["zsh", "bash", "fish"] {
            assert_eq!(Tile::program(shell), Tile::program(&format!("-{shell}")));
            let tile = Tile::program(shell);
            assert_ne!(tile.path, Tile::TERMINAL.path);
            assert_eq!(tile.finish, Tile::TERMINAL.finish);
            assert_eq!(tile.ink, Tile::TERMINAL.ink);
            assert_eq!(tile.scale, Tile::TERMINAL.scale);
        }
        for (left, right) in [
            ("nvim", "vim"),
            ("git", "gh"),
            ("k9s", "kubectl"),
            ("top", "btop"),
            ("bash", "zsh"),
        ] {
            assert_ne!(Tile::program(left).path, Tile::program(right).path);
        }
        assert_eq!(tile_width(20.), 25.);
    }

    #[test]
    fn program_tiles_require_an_executable_name() {
        assert_eq!(Tile::program("/usr/bin/ssh"), Tile::program("ssh"));
        assert_eq!(Tile::program("lazygit"), Tile::program("git"));
        assert_eq!(Tile::program("python3.14"), Tile::program("python"));
        for other in [
            "sh",
            "-ksh",
            "ssh-agent",
            "gitlab",
            "python3.old",
            "edit with nvim",
            "",
        ] {
            assert_eq!(Tile::program(other), Tile::TERMINAL, "{other}");
        }
    }
}
