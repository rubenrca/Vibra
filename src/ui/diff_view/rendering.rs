//! Review toolbar, metadata, empty states, and scroll container.

use super::{DiffView, GitPanelMode};
use crate::ui::diff_rows::DiffLayout;
use crate::ui::theme::{TOOL_HEADER_HEIGHT, colors, floating_surface};
use crate::ui::workspace_view::sidebar_tooltip;
use gpui::{
    Context, DispatchPhase, Div, IntoElement, ScrollWheelEvent, Stateful, Window, canvas, div,
    list, prelude::*, px,
};

/// The review can occupy either a full tab or half of a split. Use the
/// actual pane width, so a large window with a narrow split stays usable.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) enum ToolbarLayout {
    Wide,
    #[default]
    Compact,
    Icons,
}

impl ToolbarLayout {
    fn for_width(width: f32, comments: bool) -> Self {
        if width >= if comments { 694.0 } else { 496.0 } {
            Self::Wide
        } else if width >= if comments { 420.0 } else { 340.0 } {
            Self::Compact
        } else {
            Self::Icons
        }
    }
}

impl DiffView {
    pub(super) fn review_toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let comments = self.notes.comments.len();
        let split = self.layout.is_split();
        let layout = self.toolbar_layout;
        let labels = layout == ToolbarLayout::Wide;
        let entity = cx.weak_entity();
        div()
            .id("review-toolbar")
            .debug_selector(|| "review-toolbar".into())
            .relative()
            .w_full()
            .overflow_x_scroll()
            .flex_none()
            .h(px(TOOL_HEADER_HEIGHT))
            .child(
                canvas(
                    move |bounds, window, cx| {
                        let next = ToolbarLayout::for_width(bounds.size.width.into(), comments > 0);
                        if next != layout {
                            window.defer(cx, move |_, cx| {
                                let _ = entity.update(cx, |view, cx| {
                                    view.toolbar_layout = next;
                                    cx.notify();
                                });
                            });
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .flex()
            .items_center()
            .gap_1()
            .px_2()
            .border_b_1()
            .border_color(colors().border_subtle)
            .when(layout != ToolbarLayout::Icons, |bar| {
                bar.child(self.review_summary())
            })
            .when(labels, |bar| bar.child(div().w(px(8.0)).flex_none()))
            .child(
                crate::ui::tab_style::track(colors().panel)
                    .child(Self::segment_button(
                        "diff-layout-unified",
                        "chrome-icons/diff-unified.svg",
                        "Unified",
                        labels,
                        !split,
                        cx.listener(|this, _, _, cx| this.set_layout(DiffLayout::Unified, cx)),
                    ))
                    .child(Self::segment_button(
                        "diff-layout-split",
                        "chrome-icons/diff-split.svg",
                        "Split",
                        labels,
                        split,
                        cx.listener(|this, _, _, cx| this.set_layout(DiffLayout::Split, cx)),
                    )),
            )
            .child(
                div()
                    .w(px(1.0))
                    .h(px(14.0))
                    .mx(px(4.0))
                    .flex_none()
                    .bg(colors().border_subtle),
            )
            .child(Self::segment_button(
                "diff-wrap",
                "chrome-icons/wrap.svg",
                "Wrap",
                labels,
                self.wrap,
                cx.listener(|this, _, _, cx| this.toggle_wrap(cx)),
            ))
            .child(div().flex_1())
            .child(Self::toolbar_icon_button(
                "diff-expand-all",
                "chrome-icons/unfold-vertical.svg",
                "Expand all files",
                true,
                cx.listener(|this, _, _, cx| this.expand_all(cx)),
            ))
            .child(Self::toolbar_icon_button(
                "diff-collapse-all",
                "chrome-icons/fold-vertical.svg",
                "Collapse all files",
                !self.expanded.is_empty(),
                cx.listener(|this, _, _, cx| this.collapse_all(cx)),
            ))
            .when(
                self.external.is_none() && !self.embedded && self.review_focused,
                |bar| {
                    bar.child(Self::toolbar_icon_button(
                        "review-show-beside-terminal",
                        "chrome-icons/split-view.svg",
                        "Show beside the current tab",
                        true,
                        cx.listener(|this, _, _, cx| this.set_review_focused(false, cx)),
                    ))
                },
            )
            .when(comments > 0, |bar| {
                bar.child(
                    div()
                        .id("review-clear-comments")
                        .tooltip(|_, cx| sidebar_tooltip("Clear review comments", cx))
                        .flex_none()
                        .size(px(24.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(5.0))
                        .cursor_pointer()
                        .hover(|button| button.bg(colors().hover))
                        .child(
                            gpui::svg()
                                .path("chrome-icons/close.svg")
                                .size(px(12.0))
                                .text_color(colors().muted),
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.clear_review_comments();
                            cx.notify();
                        })),
                )
                .child(
                    div()
                        .id("review-send")
                        .tooltip(|_, cx| sidebar_tooltip("Send review comments to agent", cx))
                        .flex_none()
                        .h(px(24.0))
                        .px_2()
                        .flex()
                        .items_center()
                        .gap(px(5.0))
                        .rounded(px(6.0))
                        .bg(colors().accent)
                        .text_size(px(11.0))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(colors().background)
                        .cursor_pointer()
                        .child(
                            gpui::svg()
                                .path("chrome-icons/send.svg")
                                .size(px(11.0))
                                .text_color(colors().background),
                        )
                        .when(labels, |b| {
                            b.child(format!(
                                "Send {comments} comment{} to agent",
                                if comments == 1 { "" } else { "s" }
                            ))
                        })
                        .on_click(cx.listener(|this, _, _, cx| this.send_review(cx))),
                )
            })
    }

    fn toolbar_icon_button(
        id: &'static str,
        icon: &'static str,
        hint: &'static str,
        enabled: bool,
        on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
    ) -> Stateful<Div> {
        div()
            .id(id)
            .group(id)
            .tooltip(move |_, cx| sidebar_tooltip(hint, cx))
            .debug_selector(move || id.into())
            .flex_none()
            .size(px(26.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(6.0))
            .when(!enabled, |button| button.opacity(0.4))
            .when(enabled, |button| {
                button
                    .cursor_pointer()
                    .hover(|button| button.bg(colors().hover))
                    .on_click(on_click)
            })
            .child(
                gpui::svg()
                    .path(icon)
                    .size(px(14.0))
                    .text_color(colors().subtle)
                    .when(enabled, |icon| {
                        icon.group_hover(id, |icon| icon.text_color(colors().foreground))
                    }),
            )
    }

    fn segment_button(
        id: &'static str,
        icon: &'static str,
        label: &'static str,
        show_label: bool,
        active: bool,
        on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
    ) -> Stateful<Div> {
        crate::ui::tab_style::lifted_tab(div().id(id), active, colors().panel, 22.0)
            .flex_none()
            .px(px(8.0))
            .gap(px(4.0))
            .cursor_pointer()
            .text_size(px(10.5))
            .child(gpui::svg().path(icon).size(px(12.0)).text_color(if active {
                colors().foreground
            } else {
                colors().muted
            }))
            .when(show_label, |b| b.child(label))
            .tooltip(move |_, cx| sidebar_tooltip(label, cx))
            .on_click(on_click)
    }

    pub(super) fn message(&self, text: &'static str) -> Div {
        if !self.review_expanded {
            return div()
                .flex_1()
                .min_h(px(0.0))
                .px_3()
                .py_3()
                .text_size(px(12.0))
                .line_height(px(18.0))
                .text_color(colors().subtle)
                .child(text);
        }
        div()
            .flex_1()
            .min_h(px(0.0))
            .flex()
            .items_center()
            .justify_center()
            .p_8()
            .child(
                div()
                    .max_w(px(260.0))
                    .text_center()
                    .text_size(px(13.0))
                    .line_height(px(20.0))
                    .text_color(colors().subtle)
                    .child(text),
            )
    }

    /// The single virtualized review list, its pinned header, and the wheel
    /// capture that routes horizontal gestures to the code plane.
    pub(super) fn review_list(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        self.sync_rows();
        self.sync_horizontal_metrics(window);
        // GPUI holds ListState mutably while rendering rows. Capture the last
        // viewport now so fold animations never borrow it from that callback.
        let viewport_height = f32::from(self.list_state.viewport_bounds().size.height);
        let sticky = self.sticky_header().and_then(|(file, offset)| {
            let change = self.row_files.get(file)?.clone();
            Some(
                div()
                    .absolute()
                    .top(px(offset))
                    .left_0()
                    .right_0()
                    .bg(floating_surface(colors().panel))
                    .child(self.file_header(&change, None, cx)),
            )
        });
        let view = cx.entity().downgrade();
        let line_height = self.metrics().line_height;
        div()
            .relative()
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .overflow_hidden()
            .child(
                list(
                    self.list_state.clone(),
                    cx.processor(move |this, ix: usize, _, cx| {
                        this.render_row(ix, viewport_height, cx)
                    }),
                )
                .size_full(),
            )
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, _| {
                        window.on_mouse_event(
                            move |event: &ScrollWheelEvent, phase, _window, cx| {
                                if phase != DispatchPhase::Capture
                                    || !bounds.contains(&event.position)
                                {
                                    return;
                                }
                                let delta = event.delta.pixel_delta(px(line_height));
                                // Keep trackpad gestures on their dominant axis:
                                // sideways drift must never scroll the files.
                                if delta.x.abs() <= delta.y.abs() {
                                    return;
                                }
                                let _ = view.update(cx, |this, cx| {
                                    this.scroll_code_horizontally(f32::from(delta.x), cx);
                                });
                                cx.stop_propagation();
                            },
                        );
                    },
                )
                .absolute()
                .inset_0(),
            )
            .children(sticky)
    }
}

impl DiffView {
    pub(super) fn empty_message(&self) -> Option<&'static str> {
        if self.external.is_some() {
            return self
                .snapshot
                .as_ref()?
                .changes
                .is_empty()
                .then_some("This pull request has no changed files.");
        }
        match self.mode {
            GitPanelMode::Worktree => {
                if self.snapshot.is_none() && self.refreshing && !self.snapshot_settled {
                    Some("Reading repository…")
                } else if self.snapshot.is_none() {
                    Some("No Git repository in this space.")
                } else if self
                    .snapshot
                    .as_ref()
                    .is_some_and(|snapshot| snapshot.changes.is_empty())
                {
                    Some("No uncommitted changes")
                } else {
                    None
                }
            }
            GitPanelMode::Branch => {
                if self.branch_error.is_some() && self.branch_changes.is_none() {
                    Some("Select available branches and try again.")
                } else if self.branch_changes.is_none()
                    && (self.branch_refreshing || (self.refreshing && !self.snapshot_settled))
                {
                    Some("Comparing with the base branch…")
                } else if self.snapshot.is_none() && self.branch_changes.is_none() {
                    Some("No Git repository in this space.")
                } else if self
                    .branch_changes
                    .as_ref()
                    .is_some_and(|changes| changes.base.is_empty())
                {
                    Some("No base branch (main, master, or upstream) to compare.")
                } else if self
                    .branch_changes
                    .as_ref()
                    .is_some_and(|changes| changes.snapshot.changes.is_empty())
                {
                    Some("No changes on this branch")
                } else if self.branch_changes.is_none() {
                    Some("Comparing with the base branch…")
                } else {
                    None
                }
            }
            GitPanelMode::ChatTurn => {
                if self.turn_error.is_some() || (self.turn_settled && self.turn_changes.is_none()) {
                    Some("The saved Git snapshots for this response are no longer available.")
                } else if self.turn_changes.is_none() {
                    Some("Loading changes from this response…")
                } else {
                    None
                }
            }
            GitPanelMode::LatestTurn => {
                if !self.turn_settled {
                    Some("Reading the latest agent turn…")
                } else if self.turn_error.is_some() && self.turn_changes.is_none() {
                    Some("Could not compare the latest turn.")
                } else if self.turn_baseline.is_none() && self.snapshot.is_none() {
                    Some("No Git repository in this space.")
                } else if self.turn_baseline.is_none() {
                    Some("Changes will appear when an agent works in this repository.")
                } else if self
                    .turn_changes
                    .as_ref()
                    .is_none_or(|changes| changes.snapshot.changes.is_empty())
                {
                    Some(
                        if self
                            .turn_baseline
                            .as_ref()
                            .is_some_and(|turn| turn.end == super::TurnEnd::Live)
                        {
                            "The agent hasn’t changed any files yet."
                        } else {
                            "No files changed during this turn."
                        },
                    )
                } else {
                    None
                }
            }
            GitPanelMode::History if self.selected_commit.is_some() => {
                if self.commit_changes.is_none() && self.commit_refreshing {
                    Some("Loading commit changes…")
                } else if self.commit_changes.is_none() {
                    Some("Could not load this commit. Retry or return to history.")
                } else if self
                    .commit_changes
                    .as_ref()
                    .is_some_and(|changes| changes.snapshot.changes.is_empty())
                {
                    Some("This commit has no file changes.")
                } else {
                    None
                }
            }
            GitPanelMode::History => {
                if self.history.is_none()
                    && (self.history_refreshing || (self.refreshing && !self.snapshot_settled))
                {
                    Some("Loading history…")
                } else if self.history.is_none() && self.snapshot.is_none() {
                    Some("No Git repository in this space.")
                } else if self
                    .history
                    .as_ref()
                    .is_some_and(|history| history.commits.is_empty())
                {
                    Some("This repository has no commits yet.")
                } else if self.history.is_none() {
                    Some("Loading history…")
                } else {
                    None
                }
            }
        }
    }
}
