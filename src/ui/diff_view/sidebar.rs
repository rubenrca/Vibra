//! Compact file navigation for the Changes sidebar.

use gpui::{AnyElement, Context, FontWeight, SharedString, div, prelude::*, px, svg, uniform_list};

use super::{DiffView, GitFileChange, GitPanelMode, git_status_badge};
use crate::ui::theme::{CONTROL_RADIUS, MONO_FONT, colors, frame_hover, frame_selected};
use crate::ui::workspace_view::sidebar_tooltip;

const FILE_ROW_HEIGHT: f32 = 28.0;

impl DiffView {
    /// Browsing files opens a diff without modifying the working tree or the index.
    pub(super) fn compact_file_list(&self, cx: &mut Context<Self>) -> AnyElement {
        let message = self.empty_message().or_else(|| {
            (self.mode == GitPanelMode::History && self.selected_commit.is_none())
                .then_some("Select a commit to browse its changes.")
        });
        if let Some(message) = message {
            return compact_message(message);
        }
        let files = self.ordered_file_refs().cloned().collect::<Vec<_>>();
        if files.is_empty() {
            return compact_message("No file changes.");
        }
        uniform_list(
            "git-compact-file-rows",
            files.len(),
            cx.processor(move |this, range: std::ops::Range<usize>, _window, cx| {
                range
                    .filter_map(|index| files.get(index))
                    .map(|file| this.compact_file_row(file, cx))
                    .collect()
            }),
        )
        .flex_1()
        .min_h(px(0.0))
        .w_full()
        .px(px(6.0))
        .into_any_element()
    }

    fn compact_file_row(&self, file: &GitFileChange, cx: &mut Context<Self>) -> AnyElement {
        let (name, parent) = Self::path_parts(&file.path);
        let selected = self.selected_review_path.as_deref() == Some(file.path.as_str());
        let path = file.path.clone();
        let counts = self.document(&file.path).map_or(
            (file.additions.unwrap_or(0), file.deletions.unwrap_or(0)),
            |document| (document.diff.additions, document.diff.deletions),
        );

        div()
            .id(SharedString::from(format!("git-file-index-{}", file.path)))
            .debug_selector({
                let path = path.clone();
                move || format!("git-file-index-{path}")
            })
            .h(px(FILE_ROW_HEIGHT))
            .w_full()
            .flex()
            .items_center()
            .gap(px(6.0))
            .px_2()
            .overflow_hidden()
            .cursor_pointer()
            .rounded(px(CONTROL_RADIUS))
            .when(selected, |row| row.bg(frame_selected()))
            .when(!selected, |row| row.hover(|row| row.bg(frame_hover())))
            .tooltip({
                let path = path.clone();
                move |_, cx| sidebar_tooltip(path.clone(), cx)
            })
            .child(
                div()
                    .w(px(14.0))
                    .flex_none()
                    .font_family(MONO_FONT)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(11.0))
                    .text_color(Self::status_color(file.status))
                    .child(git_status_badge(file.status)),
            )
            .child(
                div()
                    .min_w(px(0.0))
                    .flex_1()
                    .flex()
                    .items_baseline()
                    .gap(px(6.0))
                    .overflow_hidden()
                    .child(
                        div()
                            .min_w(px(0.0))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(12.5))
                            .text_color(colors().foreground)
                            .child(name),
                    )
                    .when(!parent.is_empty(), |row| {
                        row.child(
                            div()
                                .min_w(px(0.0))
                                .flex_1()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .text_size(px(11.0))
                                .text_color(colors().subtle)
                                .child(parent),
                        )
                    }),
            )
            .when(counts.0 > 0, |row| {
                row.child(
                    div()
                        .flex_none()
                        .font_family(MONO_FONT)
                        .text_size(px(10.5))
                        .text_color(colors().diff_added)
                        .child(format!("+{}", counts.0)),
                )
            })
            .when(counts.1 > 0, |row| {
                row.child(
                    div()
                        .flex_none()
                        .font_family(MONO_FONT)
                        .text_size(px(10.5))
                        .text_color(colors().diff_deleted)
                        .child(format!("−{}", counts.1)),
                )
            })
            .on_click(cx.listener(move |this, _, window, cx| {
                this.open_review_path(path.clone(), window, cx);
            }))
            .into_any_element()
    }
}

fn compact_message(message: &'static str) -> AnyElement {
    let clean = message == "No uncommitted changes";
    div()
        .flex_1()
        .min_h(px(0.0))
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(7.0))
        .overflow_hidden()
        .px(px(18.0))
        .text_center()
        .child(
            svg()
                .path(if clean {
                    "chrome-icons/check.svg"
                } else {
                    "chrome-icons/git-branch.svg"
                })
                .size(px(19.0))
                .text_color(if clean {
                    colors().success
                } else {
                    colors().subtle
                }),
        )
        .when(clean, |panel| {
            panel.child(
                div()
                    .text_size(px(13.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(colors().foreground)
                    .child("No changes"),
            )
        })
        .child(
            div()
                .text_size(px(12.0))
                .line_height(px(18.0))
                .text_color(colors().subtle)
                .child(if clean {
                    "The working tree is clean."
                } else {
                    message
                }),
        )
        .into_any_element()
}

/// The Changes sidebar. A separate view observes the shared review so the
/// panel updates without mounting DiffView twice or repainting the entire
/// workspace on every code scroll.
pub(crate) struct DiffFileIndexView {
    review: gpui::Entity<DiffView>,
    /// Only the file list, for a page that already shows what is compared.
    files_only: bool,
    _subscription: gpui::Subscription,
}

impl DiffFileIndexView {
    pub(crate) fn new(review: gpui::Entity<DiffView>, cx: &mut Context<Self>) -> Self {
        let subscription = cx.observe(&review, |_, _, cx| cx.notify());
        Self {
            review,
            files_only: false,
            _subscription: subscription,
        }
    }

    pub(crate) fn files_only(mut self) -> Self {
        self.files_only = true;
        self
    }
}

impl gpui::Render for DiffFileIndexView {
    fn render(&mut self, _window: &mut gpui::Window, cx: &mut Context<Self>) -> impl IntoElement {
        let files_only = self.files_only;
        self.review.update(cx, |review, cx| {
            if files_only {
                div()
                    .size_full()
                    .pt_1()
                    .flex()
                    .flex_col()
                    .child(review.compact_file_list(cx))
                    .into_any_element()
            } else {
                review.changes_panel(cx)
            }
        })
    }
}
