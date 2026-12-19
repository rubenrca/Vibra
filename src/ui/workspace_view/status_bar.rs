//! Project branch and Keep Awake controls.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use gpui::{AnyElement, Context, Div, Task, Timer, div, prelude::*, px, svg};

use crate::ports::git::GitRepositorySnapshot;
use crate::ui::theme::{colors, frame_surface};

use super::{RightSidebarMode, WorkspaceView, sidebar_tooltip};

const STATUS_POLL: Duration = Duration::from_secs(4);
const STATUS_BAR_HEIGHT: f32 = 36.0;

/// Status items stay flat: hovering one lights its icon and label, never a
/// box, so nothing solid sits against the window's rounder bottom corners.
const STATUS_ITEM_HEIGHT: f32 = 22.0;

#[derive(Default)]
pub(super) struct GitStatus {
    branches: HashMap<PathBuf, String>,
    poll: Option<Task<()>>,
    agent_branches: Option<Task<()>>,
}

impl WorkspaceView {
    fn toggle_keep_awake(&mut self, cx: &mut Context<Self>) {
        self.keep_awake_error = self
            .keep_awake
            .set_enabled(!self.keep_awake.is_enabled())
            .err()
            .map(|error| error.to_string().into());
        // A failed retry should show its error even after the banner was dismissed.
        if let Some(error) = &self.keep_awake_error {
            self.dismissed_banner_errors.remove(error);
        }
        cx.notify();
    }

    /// The footer and Files share the worktree request. Background branches
    /// have their own job so a slow checkout cannot delay the active project.
    pub(super) fn sync_status_poll(&mut self, cx: &mut Context<Self>) {
        if !self.window_is_active || !self.right_sidebar_allowed() || !self.has_project_context() {
            self.git_status.poll = None;
            self.git_status.agent_branches = None;
        } else if self.git_status.poll.is_none() {
            self.git_status.poll = Some(cx.spawn(async move |this, cx| {
                let mut labels = Instant::now();
                loop {
                    let tick = this.update(cx, |this, cx| {
                        this.diff_view.update(cx, |view, cx| view.poll(cx));
                        this.poll_agent_branches(cx);
                        // Agent labels show elapsed minutes. Reuse this clock.
                        if labels.elapsed() >= Duration::from_secs(30) {
                            labels = Instant::now();
                            if this.settings.left_sidebar_visible
                                && !this.agent_state_since.is_empty()
                            {
                                cx.notify();
                            }
                        }
                    });
                    if tick.is_err() {
                        break;
                    }
                    Timer::after(STATUS_POLL).await;
                }
            }));
        }
    }

    fn poll_agent_branches(&mut self, cx: &mut Context<Self>) {
        if self.git_status.agent_branches.is_some() {
            return;
        }
        let roots = self.agent_branch_roots();
        if roots.is_empty() {
            self.git_status.branches.clear();
            return;
        }
        let port = self.git_port.clone();
        self.git_status.agent_branches = Some(cx.spawn(async move |this, cx| {
            let branches = cx
                .background_spawn(async move {
                    roots
                        .into_iter()
                        .filter_map(|root| {
                            let branch = port.branch_name(&root).ok()??;
                            Some((root, branch))
                        })
                        .collect::<HashMap<_, _>>()
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.git_status.agent_branches = None;
                let visible = this.agent_branch_roots();
                let mut branches = branches;
                branches.retain(|root, _| visible.contains(root));
                if this.git_status.branches != branches {
                    this.git_status.branches = branches;
                    cx.notify();
                }
            });
        }));
    }

    pub(super) fn agent_branch_roots(&self) -> HashSet<PathBuf> {
        if !self.window_is_active
            || !self.settings.left_sidebar_visible
            || !self.right_sidebar_allowed()
        {
            return Default::default();
        }
        let selected = self.project_root();
        self.snapshot
            .projects
            .iter()
            .filter_map(|project| {
                let root = Path::new(project.directory()?);
                (root != selected
                    && project
                        .terminal_sessions()
                        .any(|session| self.has_agent_card(session)))
                .then(|| root.to_owned())
            })
            .collect()
    }

    /// Files, Changes and the footer all read the same accepted worktree.
    pub(super) fn current_worktree<'a>(
        &self,
        cx: &'a gpui::App,
    ) -> Option<&'a GitRepositorySnapshot> {
        let (root, snapshot) = self.diff_view.read(cx).worktree();
        snapshot.filter(|_| self.has_project_context() && self.project_root() == root)
    }

    pub(super) fn project_branch(
        &self,
        project: &crate::domain::workspace::ProjectSnapshot,
        cx: &gpui::App,
    ) -> Option<String> {
        let path = Path::new(project.directory()?);
        let (root, snapshot) = self.diff_view.read(cx).worktree();
        if path == root {
            return Some(snapshot?.summary.as_ref()?.branch.clone());
        }
        self.git_status.branches.get(path).cloned()
    }

    /// The workspace has exactly one footer. Its bounds never depend on the
    /// visibility, width, scroll offset or transition of either side panel.
    pub(super) fn workspace_footer(&self, cx: &mut Context<Self>) -> AnyElement {
        let status = div()
            .min_w(px(0.0))
            .flex_1()
            .flex()
            .items_center()
            .justify_end()
            .gap(px(2.0));
        div()
            .debug_selector(|| "workspace-footer".into())
            .h(px(STATUS_BAR_HEIGHT))
            .w_full()
            .flex_none()
            .flex()
            .items_center()
            .bg(frame_surface())
            .px(px(10.0))
            .gap(px(16.0))
            .text_size(px(11.5))
            .text_color(colors().muted)
            .child(
                super::titlebar::titlebar_button("nav-settings", true)
                    .debug_selector(|| "nav-settings".into())
                    .tooltip(|_, cx| sidebar_tooltip("Settings · ⌘,", cx))
                    .on_click(cx.listener(|this, _, window, cx| this.open_settings(window, cx)))
                    .child(super::titlebar::titlebar_icon("chrome-icons/settings.svg")),
            )
            .when_some(self.snapshot.selected_project(), |bar, project| {
                let root = self.project_root();
                bar.child(
                    div()
                        .id("footer-folder")
                        .group("footer-folder")
                        .debug_selector(|| "footer-folder".into())
                        .h(px(24.0))
                        .min_w(px(0.0))
                        .max_w(gpui::relative(0.4))
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .cursor_pointer()
                        .hover(|item| item.text_color(colors().foreground))
                        .tooltip(move |_, cx| {
                            sidebar_tooltip(format!("{} · Open Files", root.display()), cx)
                        })
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.set_right_sidebar_mode(RightSidebarMode::Files, cx);
                            this.focus_selected_terminal(window, cx);
                        }))
                        .child(
                            svg()
                                .path("chrome-icons/folder.svg")
                                .size(px(14.0))
                                .flex_none()
                                .text_color(colors().muted)
                                .group_hover("footer-folder", |i| {
                                    i.text_color(colors().foreground)
                                }),
                        )
                        .child(div().min_w(px(0.0)).truncate().child(project.name.clone())),
                )
            })
            .child(self.status_controls(status, cx))
            .into_any_element()
    }

    fn status_controls(&self, row: Div, cx: &mut Context<Self>) -> Div {
        let keep_awake = self.keep_awake.is_enabled();
        // GPUI allows a single hover style per element, so styled items start from `base`.
        // Each item is its own hover group, which its icon follows.
        let base = |id: &'static str| {
            div()
                .id(id)
                .debug_selector(move || id.into())
                .group(id)
                .h(px(STATUS_ITEM_HEIGHT))
                .px(px(7.0))
                .flex()
                .items_center()
                .gap(px(6.0))
                .cursor_pointer()
        };
        let item =
            move |id: &'static str| base(id).hover(|item| item.text_color(colors().foreground));
        let icon = |path: &'static str| {
            svg()
                .path(path)
                .size(px(14.0))
                .flex_none()
                .text_color(colors().muted)
        };
        let dot = |color| div().size(px(6.0)).flex_none().rounded_full().bg(color);
        let divider = || {
            div()
                .w(px(1.0))
                .h(px(14.0))
                .mx(px(4.0))
                .flex_none()
                .bg(colors().border_subtle)
        };

        let snapshot = self.current_worktree(cx);
        let summary = snapshot.and_then(|s| s.summary.as_ref());
        let changes = snapshot.filter(|s| s.additions > 0 || s.deletions > 0);
        row.when_some(summary, |bar, summary| {
            bar.child(
                item("status-branch")
                    .min_w(px(0.0))
                    .tooltip({
                        let branch = summary.branch.clone();
                        move |_, cx| sidebar_tooltip(format!("{branch} · Open Changes"), cx)
                    })
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.set_right_sidebar_mode(RightSidebarMode::Diff, cx);
                        this.focus_selected_terminal(window, cx);
                    }))
                    .child(
                        icon("chrome-icons/git-branch.svg").group_hover("status-branch", |icon| {
                            icon.text_color(colors().foreground)
                        }),
                    )
                    .child(
                        div()
                            .min_w(px(0.0))
                            .truncate()
                            .child(summary.branch.clone()),
                    )
                    .when_some(changes, |item, stats| {
                        item.child(
                            div()
                                .text_color(colors().success)
                                .child(format!("+{}", stats.additions)),
                        )
                        .child(
                            div()
                                .text_color(colors().danger)
                                .child(format!("−{}", stats.deletions)),
                        )
                    })
                    .when(summary.dirty && changes.is_none(), |item| {
                        item.child(dot(colors().warning))
                    })
                    .when(summary.ahead > 0, |item| {
                        item.child(format!("↑{}", summary.ahead))
                    })
                    .when(summary.behind > 0, |item| {
                        item.child(format!("↓{}", summary.behind))
                    }),
            )
            .child(divider())
        })
        .child(
            base("status-keep-awake")
                .flex_none()
                .map(|item| {
                    if keep_awake {
                        // The accent alone marks it as running: a filled pill
                        // here would sit right in the window's rounded corner.
                        let accent = colors().accent;
                        item.text_color(accent)
                            .child(icon("chrome-icons/coffee-steam.svg").text_color(accent))
                            .child("Awake")
                    } else {
                        item.px(px(5.0)).child(
                            icon("chrome-icons/coffee.svg")
                                .group_hover("status-keep-awake", |icon| {
                                    icon.text_color(colors().foreground)
                                }),
                        )
                    }
                })
                .tooltip(move |_, cx| {
                    sidebar_tooltip(
                        if keep_awake {
                            "Keep Awake is on · Click to allow sleep"
                        } else {
                            "Keep Awake · Prevent your Mac from sleeping"
                        },
                        cx,
                    )
                })
                .on_click(cx.listener(|this, _, _, cx| this.toggle_keep_awake(cx))),
        )
    }
}
