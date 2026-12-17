//! Project branch and Keep Awake controls.

use std::path::PathBuf;
use std::time::Duration;

use gpui::{AnyElement, Context, Div, Timer, div, prelude::*, px, svg};

use crate::ports::git::GitBranchSummary;
use crate::ui::theme::{colors, frame_surface};

use super::{RightSidebarMode, WorkspaceView, sidebar_tooltip};

const STATUS_POLL: Duration = Duration::from_secs(4);
const STATUS_BAR_HEIGHT: f32 = 36.0;

/// Status items stay flat: hovering one lights its icon and label, never a
/// box, so nothing solid sits against the window's rounder bottom corners.
const STATUS_ITEM_HEIGHT: f32 = 22.0;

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

    /// Refreshes branch chrome and diff counts for the visible project list.
    pub(super) fn start_status_poll(&mut self, cx: &mut Context<Self>) {
        self._status_task = Some(cx.spawn(async move |this, cx| {
            loop {
                let Ok((target, roots, port)) = this.update(cx, |this, _| {
                    let target = (this.right_sidebar_allowed() && this.has_project_context())
                        .then(|| this.project_root());
                    let mut roots = this
                        .snapshot
                        .projects
                        .iter()
                        .filter_map(|project| project.directory().map(PathBuf::from))
                        .collect::<Vec<_>>();
                    roots.sort();
                    roots.dedup();
                    this.project_diff_stats
                        .retain(|root, _| roots.contains(root));
                    this.project_branches.retain(|root, _| roots.contains(root));
                    if !this.settings.left_sidebar_visible {
                        roots.retain(|root| Some(root) == target.as_ref());
                    }
                    (target, roots, this.git_port.clone())
                }) else {
                    break;
                };
                if target.is_none() && roots.is_empty() {
                    Timer::after(STATUS_POLL).await;
                    continue;
                }
                let (summary, stats) = cx
                    .background_spawn(async move {
                        let stats = roots
                            .into_iter()
                            .map(|root| {
                                let stats = port.snapshot(&root).ok().flatten().map(|snapshot| {
                                    super::projects::ProjectDiffStats {
                                        additions: snapshot.additions,
                                        deletions: snapshot.deletions,
                                    }
                                });
                                // The snapshot just filled the branch cache.
                                let branch = port
                                    .branch_summary(&root)
                                    .ok()
                                    .flatten()
                                    .map(|summary| summary.branch);
                                (root, stats, branch)
                            })
                            .collect::<Vec<_>>();
                        // Snapshots populate the branch cache, so reuse it when possible.
                        let summary = target.map(|root| {
                            let summary = port.branch_summary(&root).ok().flatten();
                            (root, summary)
                        });
                        (summary, stats)
                    })
                    .await;
                if this
                    .update(cx, |this, cx| {
                        if let Some((root, summary)) = summary {
                            this.apply_branch_summary(root, summary, cx);
                        }
                        for (root, stats, branch) in stats {
                            this.apply_project_branch(root.clone(), branch, cx);
                            this.apply_project_diff_stats(root, stats, cx);
                        }
                    })
                    .is_err()
                {
                    break;
                }
                Timer::after(STATUS_POLL).await;
            }
        }));
    }

    pub(super) fn apply_branch_summary(
        &mut self,
        root: PathBuf,
        summary: Option<GitBranchSummary>,
        cx: &mut Context<Self>,
    ) {
        // Keep the request's root even on failure. A late failed request must
        // not erase the current project's successful result.
        if !self.has_project_context() || root != self.project_root() {
            return;
        }
        let summary = summary.map(|summary| (root, summary));
        if self.branch_summary != summary {
            self.branch_summary = summary;
            cx.notify();
        }
    }

    pub(super) fn current_branch_summary(&self) -> Option<&GitBranchSummary> {
        self.branch_summary
            .as_ref()
            .filter(|(root, _)| self.has_project_context() && *root == self.project_root())
            .map(|(_, summary)| summary)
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

        let summary = self.current_branch_summary();
        let changes = self
            .snapshot
            .selected_project_id
            .and_then(|id| self.project_diff_stats(id))
            .filter(|stats| stats.additions > 0 || stats.deletions > 0);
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
