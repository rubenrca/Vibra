//! Read-only review of an agent turn, the working tree or a branch.
//! Selecting a file or a commit opens its diff in the workspace.

use gpui::{
    AnyElement, Context, SharedString, UniformListScrollHandle, div, prelude::*, px, relative, svg,
    uniform_list,
};
use std::time::{Duration, Instant};

use super::{DiffView, DiffViewEvent, GitPanelMode};
use crate::ports::git::GitCommit;
use crate::ui::theme::{MONO_FONT, colors, frame_hover, frame_selected, mix};
use crate::ui::workspace_view::sidebar_tooltip;

const GRAPH_ROW_HEIGHT: f32 = 42.0;
const GRAPH_FADE_HEIGHT: f32 = 26.0;
const GRAPH_REFRESH_INTERVAL: Duration = Duration::from_secs(10);

pub(super) struct ChangesPanelState {
    graph_open: bool,
    pub(super) graph_expanded: bool,
    graph_refreshed_at: Option<Instant>,
    graph_scroll: UniformListScrollHandle,
}

impl ChangesPanelState {
    pub(super) fn new() -> Self {
        Self {
            graph_open: true,
            graph_expanded: false,
            graph_refreshed_at: None,
            graph_scroll: UniformListScrollHandle::new(),
        }
    }

    pub(super) fn reset_project(&mut self) {
        *self = Self {
            graph_open: self.graph_open,
            ..Self::new()
        };
    }
}

impl DiffView {
    /// Keeps the Changes graph fresh without reloading history on every poll.
    pub(super) fn refresh_graph(&mut self, force: bool, cx: &mut Context<Self>) {
        if !self.changes.graph_open {
            return;
        }
        let recent = self
            .changes
            .graph_refreshed_at
            .is_some_and(|at| at.elapsed() < GRAPH_REFRESH_INTERVAL);
        if recent && !force && self.history.is_some() {
            return;
        }
        self.changes.graph_refreshed_at = Some(Instant::now());
        self.refresh_history(false, cx);
    }

    pub(crate) fn set_review_focused(&mut self, focused: bool, cx: &mut Context<Self>) {
        if self.review_focused != focused {
            self.review_focused = focused;
            cx.emit(DiffViewEvent::Changed);
            cx.notify();
        }
    }

    pub(super) fn open_commit_from_graph(&mut self, commit: GitCommit, cx: &mut Context<Self>) {
        let previous = self
            .return_to_scope
            .or_else(|| (self.mode != GitPanelMode::History).then_some(self.mode));
        self.changes.graph_expanded = false;
        if self.mode != GitPanelMode::History {
            self.set_mode(GitPanelMode::History, cx);
        }
        self.return_to_scope = previous;
        self.select_commit(commit, cx);
    }

    /// Counts for the review toolbar: `7 files +149 −10`.
    pub(super) fn review_summary(&self) -> impl IntoElement {
        let (files, additions, deletions) = self.change_summary();
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(6.0))
            .px_1()
            .text_size(px(12.0))
            .child(
                div()
                    .text_color(colors().foreground)
                    .child(format!("{files} file{}", if files == 1 { "" } else { "s" })),
            )
            .when(additions > 0, |row| {
                row.child(
                    div()
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(colors().diff_added)
                        .child(format!("+{additions}")),
                )
            })
            .when(deletions > 0, |row| {
                row.child(
                    div()
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(colors().diff_deleted)
                        .child(format!("−{deletions}")),
                )
            })
    }

    pub(crate) fn changes_panel(&self, cx: &mut Context<Self>) -> AnyElement {
        let history = self.mode == GitPanelMode::History;
        let show_history =
            history && self.selected_commit.is_none() && self.empty_message().is_none();
        let show_graph = !history || self.return_to_scope.is_some();
        let error = match self.mode {
            GitPanelMode::Branch => self.branch_error.clone().or_else(|| self.error.clone()),
            GitPanelMode::LatestTurn | GitPanelMode::ChatTurn => {
                self.turn_error.clone().or_else(|| self.error.clone())
            }
            GitPanelMode::History => self.commit_error.clone().or_else(|| self.error.clone()),
            GitPanelMode::Worktree => self.error.clone(),
        };
        div()
            .id("git-changes-panel")
            .debug_selector(|| "git-changes-panel".into())
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .when(!self.changes.graph_expanded || !show_graph, |panel| {
                panel
                    .child(self.scope_tabs(cx))
                    .when(self.mode == GitPanelMode::Branch, |panel| {
                        panel.child(self.branch_controls(cx))
                    })
                    .when_some(self.selected_commit.as_ref(), |panel, commit| {
                        panel.child(self.commit_controls(commit, cx))
                    })
                    .when_some(error, |panel, error| {
                        panel.child(
                            div()
                                .flex_none()
                                .px_3()
                                .py_2()
                                .text_size(px(11.5))
                                .line_height(px(16.0))
                                .text_color(colors().danger)
                                .child(error),
                        )
                    })
                    .when(!show_history && self.empty_message().is_none(), |panel| {
                        panel.child(self.scope_summary())
                    })
                    .map(|panel| {
                        if show_history {
                            panel.child(self.history_list(cx))
                        } else {
                            panel.child(self.compact_file_list(cx))
                        }
                    })
            })
            .when(show_graph, |panel| panel.child(self.graph_section(cx)))
            .into_any_element()
    }

    fn scope_tabs(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let modes = [
            (
                GitPanelMode::LatestTurn,
                "Last turn",
                "All edits made during the last agent turn, including concurrent changes",
            ),
            (GitPanelMode::Worktree, "Local", "All uncommitted changes"),
            (
                GitPanelMode::Branch,
                "Branch",
                "Compare branches or the working tree",
            ),
        ];
        let surface = colors().terminal;
        div()
            .debug_selector(|| "git-scope-track".into())
            .w_full()
            .flex_none()
            .flex()
            .px(px(12.0))
            .pt(px(12.0))
            .pb(px(6.0))
            .child(
                crate::ui::tab_style::track(surface)
                    .flex_1()
                    .min_w(px(0.0))
                    .children(modes.map(|(mode, label, hint)| {
                        let selected = self.mode == mode;
                        crate::ui::tab_style::lifted_tab(
                            div()
                                .id(SharedString::from(format!("git-scope-{mode:?}")))
                                .debug_selector(move || format!("git-scope-{mode:?}")),
                            selected,
                            surface,
                            24.0,
                        )
                        .flex_1()
                        .flex_basis(px(0.0))
                        .min_w(px(0.0))
                        .justify_center()
                        .cursor_pointer()
                        .text_size(px(11.5))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .tooltip(move |_, cx| sidebar_tooltip(hint, cx))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.return_to_scope = None;
                            this.set_mode(mode, cx);
                        }))
                        .child(label)
                    })),
            )
    }

    fn scope_summary(&self) -> impl IntoElement {
        let (_, additions, deletions) = self.change_summary();
        let label = match self.mode {
            GitPanelMode::LatestTurn => self
                .turn_baseline
                .as_ref()
                .map(|turn| {
                    format!(
                        "{} · {}",
                        turn.agent,
                        super::elapsed_label(turn.started.elapsed())
                    )
                })
                .unwrap_or_else(|| "Last turn".into()),
            GitPanelMode::ChatTurn => "Files in this response".into(),
            GitPanelMode::Worktree => "Changed files".into(),
            GitPanelMode::Branch => "Branch changes".into(),
            GitPanelMode::History => "Files in commit".into(),
        };
        div()
            .h(px(32.0))
            .px(px(14.0))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(7.0))
            .text_size(px(11.5))
            .text_color(colors().subtle)
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .truncate()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(label),
            )
            .when(additions > 0, |row| {
                row.child(
                    div()
                        .font_family(MONO_FONT)
                        .text_color(colors().diff_added)
                        .child(format!("+{additions}")),
                )
            })
            .when(deletions > 0, |row| {
                row.child(
                    div()
                        .font_family(MONO_FONT)
                        .text_color(colors().diff_deleted)
                        .child(format!("−{deletions}")),
                )
            })
    }

    fn graph_section(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let open = self.changes.graph_open;
        let history = self.history.clone();
        let graph = self.history_graph.clone();
        let count = history.as_ref().map_or(0, |history| history.commits.len());
        let head = history.as_ref().map(|history| history.head.clone());
        let graph_width = Self::history_graph_width(graph.as_slice());
        let selected = self
            .selected_commit
            .as_ref()
            .map(|commit| commit.sha.clone());
        let scroll = self.changes.graph_scroll.clone();

        div()
            .w_full()
            .when(self.changes.graph_expanded, |section| {
                section.flex_1().min_h(px(0.0))
            })
            .when(!self.changes.graph_expanded, |section| {
                section.flex_none().when(open, |section| {
                    let height = 40.0 + GRAPH_ROW_HEIGHT * count.max(1) as f32;
                    section.h(relative(0.40)).max_h(px(height))
                })
            })
            .flex()
            .flex_col()
            .border_t_1()
            .border_color(colors().border_subtle)
            .child(
                div()
                    .h(px(36.0))
                    .flex_none()
                    .px(px(8.0))
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .id("git-graph-toggle")
                            .debug_selector(|| "git-graph-toggle".into())
                            .flex_1()
                            .h(px(28.0))
                            .px(px(5.0))
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .rounded(px(crate::ui::theme::CONTROL_RADIUS))
                            .cursor_pointer()
                            .hover(|row| row.bg(frame_hover()))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.changes.graph_expanded = false;
                                this.changes.graph_open = !this.changes.graph_open;
                                if this.changes.graph_open {
                                    this.refresh_graph(true, cx);
                                }
                                cx.notify();
                            }))
                            .child(
                                svg()
                                    .path(if open {
                                        "chrome-icons/chevron-down.svg"
                                    } else {
                                        "chrome-icons/chevron-right.svg"
                                    })
                                    .size(px(12.0))
                                    .text_color(colors().subtle),
                            )
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(colors().muted)
                                    .child("Commit graph"),
                            ),
                    )
                    .child({
                        let expanded = self.changes.graph_expanded;
                        crate::ui::workspace_view::icon_button(
                            "git-graph-expand",
                            if expanded {
                                "chrome-icons/minimize.svg"
                            } else {
                                "chrome-icons/maximize.svg"
                            },
                            24.0,
                            true,
                        )
                        .debug_selector(|| "git-graph-expand".into())
                        .cursor_pointer()
                        .tooltip(move |_, cx| {
                            sidebar_tooltip(
                                if expanded {
                                    "Restore file list"
                                } else {
                                    "Expand commit graph"
                                },
                                cx,
                            )
                        })
                        .hover(|button| button.bg(frame_hover()))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.changes.graph_expanded = !this.changes.graph_expanded;
                            this.changes.graph_open = true;
                            this.refresh_graph(true, cx);
                            cx.notify();
                        }))
                    }),
            )
            .when(open && count == 0, |section| {
                section.child(
                    div()
                        .px_3()
                        .py_2()
                        .text_size(px(12.0))
                        .text_color(colors().subtle)
                        .child(if self.history_refreshing {
                            "Loading history…"
                        } else {
                            "No commits yet."
                        }),
                )
            })
            .when(open && count > 0, |section| {
                // Fade the edge only when another row follows it. The last
                // commit must always be readable at the bottom of the list.
                let list_scroll = scroll.clone();
                section.child(
                    uniform_list(
                        "git-graph-rows",
                        count,
                        cx.processor(move |_this, range: std::ops::Range<usize>, _window, cx| {
                            let Some(history) = history.as_ref() else {
                                return Vec::new();
                            };
                            // The list records this frame's bounds and offset
                            // before it asks for rows.
                            let (list_height, scroll_top) = {
                                let state = scroll.0.borrow();
                                (
                                    f32::from(state.base_handle.bounds().size.height),
                                    f32::from(state.base_handle.offset().y),
                                )
                            };
                            range
                                .filter_map(|index| {
                                    let commit = history.commits.get(index)?;
                                    let is_head =
                                        head.as_deref().is_some_and(|head| commit.sha == head);
                                    let is_selected =
                                        selected.as_deref() == Some(commit.sha.as_str());
                                    let row_top = scroll_top + index as f32 * GRAPH_ROW_HEIGHT;
                                    let open_commit = commit.clone();
                                    Some(
                                        graph_row(
                                            commit,
                                            graph.get(index),
                                            graph_width,
                                            is_head,
                                            is_selected,
                                        )
                                        .when(index + 1 < count, |row| {
                                            row.opacity(graph_row_fade(row_top, list_height))
                                        })
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.open_commit_from_graph(open_commit.clone(), cx);
                                        }))
                                        .into_any_element(),
                                    )
                                })
                                .collect()
                        }),
                    )
                    .track_scroll(list_scroll)
                    .flex_1()
                    .min_h(px(0.0))
                    .w_full()
                    .pb(px(2.0)),
                )
            })
    }
}

fn graph_row(
    commit: &GitCommit,
    graph: Option<&crate::ui::git_graph::GitGraphRow>,
    graph_width: f32,
    is_head: bool,
    is_selected: bool,
) -> gpui::Stateful<gpui::Div> {
    let branch = commit
        .refs
        .iter()
        .find(|name| !name.contains('/'))
        .or_else(|| commit.refs.first())
        .cloned();
    div()
        .id(SharedString::from(format!("git-graph-{}", commit.sha)))
        .h(px(GRAPH_ROW_HEIGHT))
        .w_full()
        .flex_none()
        .flex()
        .items_center()
        .pl_2()
        .pr_3()
        .gap(px(6.0))
        .overflow_hidden()
        .cursor_pointer()
        .when(is_selected, |row| row.bg(frame_selected()))
        .hover(|row| row.bg(frame_hover()))
        .child(DiffView::graph_column(
            graph,
            graph_width,
            is_head,
            GRAPH_ROW_HEIGHT,
        ))
        .tooltip({
            let detail = format!(
                "{} · {}\n{}",
                commit.short_sha, commit.author, commit.subject
            );
            move |_, cx| sidebar_tooltip(detail.clone(), cx)
        })
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .flex_col()
                .gap(px(1.0))
                .child(
                    div()
                        .truncate()
                        .text_size(px(12.5))
                        .line_height(px(17.0))
                        .when(is_head, |s| s.font_weight(gpui::FontWeight::MEDIUM))
                        .text_color(colors().foreground)
                        .child(commit.subject.clone()),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .text_color(colors().subtle)
                        .text_size(px(10.5))
                        .line_height(px(14.0))
                        .child(
                            div()
                                .font_family(MONO_FONT)
                                .flex_none()
                                .child(commit.short_sha.clone()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.0))
                                .truncate()
                                .child(commit.author.clone()),
                        )
                        .when_some(branch, |row, branch| {
                            row.child(
                                div()
                                    .max_w(relative(0.42))
                                    .min_w(px(0.0))
                                    .h(px(15.0))
                                    .px(px(5.0))
                                    .rounded(px(4.0))
                                    .flex()
                                    .items_center()
                                    .bg(mix(colors().terminal, colors().accent, 0.13))
                                    .text_color(colors().accent)
                                    .child(div().min_w(px(0.0)).truncate().child(branch)),
                            )
                        }),
                ),
        )
}

/// Opacity of a graph row whose top sits `row_top` below the top of a list
/// `list_height` tall: full above the fade, none past the list's edge. A row
/// takes the fade's value at its middle, the average of a linear fade across it.
fn graph_row_fade(row_top: f32, list_height: f32) -> f32 {
    let middle = row_top + GRAPH_ROW_HEIGHT / 2.0;
    ((list_height - middle) / GRAPH_FADE_HEIGHT).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn graph_rows_fade_only_at_the_list_foot() {
        let height = 300.0;
        let clear_of_fade = height - GRAPH_FADE_HEIGHT - GRAPH_ROW_HEIGHT;
        assert_eq!(graph_row_fade(0.0, height), 1.0);
        assert_eq!(graph_row_fade(clear_of_fade, height), 1.0);
        assert_eq!(graph_row_fade(height, height), 0.0);

        let resting_at_edge = graph_row_fade(height - GRAPH_ROW_HEIGHT, height);
        assert!(resting_at_edge > 0.0 && resting_at_edge < 1.0);
        let lower = graph_row_fade(height - GRAPH_ROW_HEIGHT / 2.0, height);
        assert!(lower < resting_at_edge);
    }
}
