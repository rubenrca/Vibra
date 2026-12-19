//! Explorer loading, selection, tree rendering, and file/folder creation.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{
    AnyElement, Context, MouseButton, SharedString, Window, div, prelude::*, px, svg, uniform_list,
};

use crate::ports::files::FileEntryKind;
use crate::ports::git::GitFileStatus;
use crate::ui::theme::{colors, frame_hover, frame_selected};

use super::files::{
    aggregate_dir_statuses, collect_project_files, file_tree_icon, file_tree_icon_color,
    git_status_color, git_status_trailing, relative_repo_path,
};
use super::{
    ProjectFileRow, RenamePrompt, RenamePromptKind, RightSidebarMode, WorkspaceView,
    sidebar_tooltip,
};

#[derive(Default)]
pub(super) struct ExplorerState {
    pub(super) expanded: HashSet<PathBuf>,
    pub(super) root: Option<PathBuf>,
    pub(super) rows: Arc<Vec<ProjectFileRow>>,
    pub(super) selected: Option<PathBuf>,
    pub(super) error: Option<SharedString>,
    pub(super) request_id: u64,
    load: Option<gpui::Task<()>>,
    pub(super) watch: Option<super::files::FilesWatch>,
}

/// An Explorer drag carries a reference only. Moving the pointer never
/// opens a preview or changes the file's location on disk.
#[derive(Clone)]
pub(super) struct ExplorerPath(pub(super) PathBuf);

impl WorkspaceView {
    pub(super) fn drop_paths_in_pane(
        &mut self,
        id: uuid::Uuid,
        paths: &[PathBuf],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if paths.is_empty() {
            return;
        }
        if self.chats.contains_key(&id) {
            self.insert_chat_paths(id, paths, cx);
        } else if let Some(terminal) = self.terminals.get(&id) {
            // A filename must never inject a return or an escape sequence.
            let mut text = String::new();
            for path in paths {
                let Some(name) = path.to_str().filter(|s| !s.contains(char::is_control)) else {
                    self.explorer.error = Some(
                        "This path contains characters a terminal cannot paste safely.".into(),
                    );
                    cx.notify();
                    return;
                };
                text.push_str(&crate::domain::work_items::shell_argument(name));
                text.push(' ');
            }
            terminal.update(cx, |terminal, cx| terminal.paste_drop(text, paths, cx));
        } else {
            return;
        }
        self.select_terminal(id, window, cx);
    }

    /// Refresh the Explorer from the stable project root.
    pub(super) fn refresh_project_files(&mut self, cx: &mut Context<Self>) {
        self.explorer.request_id = self.explorer.request_id.wrapping_add(1);
        let Some(root) = self.explorer.root.clone() else {
            self.explorer.load = None;
            return;
        };
        self.explorer.expanded.insert(root.clone());
        if self
            .explorer
            .selected
            .as_ref()
            .is_some_and(|path| !path.starts_with(&root))
        {
            self.explorer.selected = None;
        }
        let request_id = self.explorer.request_id;
        let expanded = self.explorer.expanded.clone();
        let show_hidden = self.settings.show_hidden_files;
        let port = self.file_port.clone();
        let task = cx.background_spawn(async move {
            let mut rows = Vec::new();
            let result = collect_project_files(
                port.as_ref(),
                &root,
                &root,
                0,
                &expanded,
                show_hidden,
                &mut rows,
            );
            (result, rows)
        });
        self.explorer.load = Some(cx.spawn(async move |this, cx| {
            let (result, rows) = task.await;
            let _ = this.update(cx, |this, cx| {
                if request_id != this.explorer.request_id {
                    return;
                }
                this.explorer.rows = Arc::new(rows);
                match result {
                    Ok(()) => {
                        this.explorer.error = None;
                        if this
                            .explorer
                            .selected
                            .as_ref()
                            .is_some_and(|path| !path.exists())
                        {
                            this.explorer.selected = None;
                        }
                    }
                    Err(error) => {
                        this.explorer.error = Some(error.to_string().into());
                    }
                }
                cx.notify();
            });
        }));
    }

    pub(super) fn toggle_directory(&mut self, path: &Path, cx: &mut Context<Self>) {
        if !self.explorer.expanded.remove(path) {
            self.explorer.expanded.insert(path.to_path_buf());
        }
        self.explorer.selected = Some(path.to_path_buf());
        self.refresh_project_files(cx);
        cx.notify();
    }

    pub(super) fn select_file_path(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.explorer.selected = Some(path);
        cx.notify();
    }

    pub(super) fn open_project_file(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_file_path(path.clone(), cx);
        self.close_palette(cx);
        let (git_root, _) = self.diff_view.read(cx).status_index();
        let relative = git_root
            .as_deref()
            .and_then(|root| relative_repo_path(&path, root));
        let changed = relative.is_some_and(|relative| {
            self.diff_view
                .update(cx, |diff, cx| diff.select_path_if_changed(&relative, cx))
        });
        if changed {
            self.right_sidebar_mode = RightSidebarMode::Diff;
        } else {
            let port = self.file_port.clone();
            self.diff_view
                .update(cx, |diff, cx| diff.open_file_preview(path, port, cx));
        }
        self.activate_review_tab(window, cx);
    }

    pub(super) fn files_sidebar_content(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let rows = Arc::clone(&self.explorer.rows);
        let selected_path = self.explorer.selected.clone();
        let file_error = self.explorer.error.clone();
        let project_root = self.project_root();
        let (git_root, git_statuses) = self.diff_view.read(cx).status_index();
        let status_root = git_root.unwrap_or_else(|| project_root.clone());
        let dir_statuses: HashMap<String, _> = aggregate_dir_statuses(&git_statuses)
            .into_iter()
            .map(|(path, status)| (path.to_owned(), status))
            .collect();

        div()
            .id("project-files-content")
            .flex_1()
            .min_h(px(0.0))
            .flex()
            .flex_col()
            .overflow_hidden()
            .child(self.explorer_toolbar(cx))
            // File tree
            .child(
                div()
                    .id("project-file-tree")
                    .flex_1()
                    .min_h(px(0.0))
                    .flex()
                    .flex_col()
                    .px(px(8.0))
                    .pt_1()
                    .pb_2()
                    .child(
                        uniform_list(
                            "project-file-rows",
                            rows.len(),
                            cx.processor(
                                move |this, range: std::ops::Range<usize>, _window, cx| {
                                    range
                                        .map(|index| {
                                            let row = &rows[index];
                                            let path = &row.entry.path;
                                            let selected = selected_path.as_ref() == Some(path);
                                            let is_directory =
                                                row.entry.kind == FileEntryKind::Directory;
                                            let rel = relative_repo_path(path, &status_root);
                                            let status = if is_directory {
                                                rel.as_deref()
                                                    .and_then(|rel| dir_statuses.get(rel).copied())
                                            } else {
                                                rel.as_ref()
                                                    .and_then(|rel| git_statuses.get(rel).copied())
                                            };
                                            this.project_file_row(row, selected, status, cx)
                                        })
                                        .collect()
                                },
                            ),
                        )
                        .flex_1()
                        .min_h(px(0.0))
                        .w_full(),
                    ),
            )
            .when_some(file_error, |panel, error| {
                panel.child(
                    div()
                        .mx_2()
                        .mb_1()
                        .p_2()
                        .rounded(px(5.0))
                        .bg(colors().diff_deleted_bg)
                        .text_size(px(11.5))
                        .text_color(colors().danger)
                        .child(error),
                )
            })
            .into_any_element()
    }

    fn project_file_row(
        &self,
        row: &ProjectFileRow,
        selected: bool,
        status: Option<GitFileStatus>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let path = row.entry.path.clone();
        let is_directory = row.entry.kind == FileEntryKind::Directory;
        let icon_color = if is_directory {
            status.map(git_status_color).unwrap_or(colors().folder)
        } else {
            file_tree_icon_color(row.entry.kind, &row.entry.name)
        };
        let name_color = status.map(git_status_color).unwrap_or(if is_directory {
            colors().foreground
        } else {
            colors().muted
        });
        let depth = row.depth;
        let expanded = row.expanded;
        let id = SharedString::from(format!("file-row-{}", path.to_string_lossy()));
        let name = row.entry.name.clone();
        let kind = row.entry.kind;
        let ghost = super::DragGhost::new(
            crate::ui::theme::CONTROL_RADIUS,
            colors().terminal,
            move || {
                div()
                    .h(px(26.0))
                    .px(px(8.0))
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .text_size(px(12.5))
                    .text_color(colors().foreground)
                    .child(file_tree_icon(kind, expanded, &name, icon_color))
                    .child(div().flex_1().truncate().min_w(px(0.0)).child(name.clone()))
                    .into_any_element()
            },
        );
        div()
            .id(id.clone())
            .debug_selector(move || id.to_string())
            .relative()
            .child(ghost.measure())
            .on_drag(ExplorerPath(path.clone()), move |_, _, _, cx| {
                ghost.preview(cx)
            })
            .h(px(26.0))
            .w_full()
            .flex()
            .items_center()
            .pr_2()
            .mb(px(1.0))
            .rounded(px(crate::ui::theme::CONTROL_RADIUS))
            .cursor_pointer()
            .bg(if selected {
                frame_selected()
            } else {
                gpui::rgba(0x00000000)
            })
            .when(!selected, |row| row.hover(|item| item.bg(frame_hover())))
            .on_click(
                cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                    if is_directory {
                        if event.click_count() == 1 {
                            this.toggle_directory(&path, cx);
                        }
                    } else {
                        this.open_project_file(path.clone(), window, cx);
                    }
                }),
            )
            // Indent + soft guide for nested rows.
            .child(
                div()
                    .w(px(6.0 + depth as f32 * 12.0))
                    .h_full()
                    .flex_none()
                    .relative()
                    .when(depth > 0, |indent| {
                        indent.child(
                            div()
                                .absolute()
                                .left(px(6.0 + (depth as f32 - 1.0) * 12.0 + 5.0))
                                .top_0()
                                .bottom_0()
                                .w(px(1.0))
                                .bg(colors().indent_guide),
                        )
                    }),
            )
            // Expand chevron (folders) or spacer (files).
            .child(
                div()
                    .w(px(12.0))
                    .h(px(16.0))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(is_directory, |slot| {
                        slot.child(
                            gpui::svg()
                                .path(if expanded {
                                    "chrome-icons/chevron-down.svg"
                                } else {
                                    "chrome-icons/chevron-right.svg"
                                })
                                .size(px(9.0))
                                .flex_none()
                                .text_color(colors().subtle),
                        )
                    }),
            )
            // Folder / file icon.
            .child(
                div()
                    .w(px(16.0))
                    .h(px(16.0))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(icon_color)
                    .child(file_tree_icon(
                        row.entry.kind,
                        expanded,
                        &row.entry.name,
                        icon_color,
                    )),
            )
            .child(
                div()
                    .min_w(px(0.0))
                    .flex_1()
                    .truncate()
                    .pl_1()
                    .text_size(px(12.5))
                    .font_weight(if selected || is_directory {
                        gpui::FontWeight::MEDIUM
                    } else {
                        gpui::FontWeight::NORMAL
                    })
                    .text_color(if selected && status.is_none() {
                        colors().foreground
                    } else {
                        name_color
                    })
                    .child(row.entry.name.clone()),
            )
            .when_some(status.map(git_status_trailing), |row, trailing| {
                row.child(trailing)
            })
            .into_any_element()
    }

    /// Folder that new entries go into: the selected folder, the selected
    /// file's folder, or the project root.
    fn new_entry_directory(&self) -> PathBuf {
        let root = self.project_root();
        let selected = self
            .explorer
            .selected
            .as_ref()
            .filter(|path| path.starts_with(&root));
        let Some(selected) = selected else {
            return root;
        };
        let is_directory = self
            .explorer
            .rows
            .iter()
            .find(|row| &row.entry.path == selected)
            .is_some_and(|row| row.entry.kind == FileEntryKind::Directory);
        if is_directory {
            selected.clone()
        } else {
            selected
                .parent()
                .map(Path::to_path_buf)
                .filter(|parent| parent.starts_with(&root))
                .unwrap_or(root)
        }
    }

    fn begin_new_entry(&mut self, folder: bool, cx: &mut Context<Self>) {
        let directory = self.new_entry_directory();
        self.context_menu = None;
        self.close_palette(cx);
        self.rename_prompt = Some(RenamePrompt {
            kind: if folder {
                RenamePromptKind::NewFolder { directory }
            } else {
                RenamePromptKind::NewFile { directory }
            },
            value: String::new(),
        });
        cx.notify();
    }

    /// Called from the name prompt; keeps the prompt open on errors.
    pub(super) fn confirm_new_entry(
        &mut self,
        directory: PathBuf,
        name: &str,
        folder: bool,
        cx: &mut Context<Self>,
    ) {
        match self
            .file_port
            .create_entry(&self.project_root(), &directory, name, folder)
        {
            Ok(path) => {
                self.rename_prompt = None;
                self.persistence_error = None;
                let mut parent = path.parent();
                while let Some(directory) = parent {
                    self.explorer.expanded.insert(directory.to_path_buf());
                    if directory == self.project_root() {
                        break;
                    }
                    parent = directory.parent();
                }
                if folder {
                    self.explorer.expanded.insert(path.clone());
                }
                self.explorer.selected = Some(path);
                self.refresh_project_files(cx);
            }
            Err(error) => self.persistence_error = Some(error.to_string().into()),
        }
        cx.notify();
    }

    fn collapse_file_tree(&mut self, cx: &mut Context<Self>) {
        let root = self.project_root();
        self.explorer.expanded.retain(|path| *path == root);
        self.refresh_project_files(cx);
    }

    pub(super) fn explorer_toolbar(&self, cx: &mut Context<Self>) -> AnyElement {
        let name = self
            .snapshot
            .selected_project()
            .map(|project| project.name.clone())
            .unwrap_or_default();
        let action = |id: &'static str, icon: &'static str, label: &'static str| {
            div()
                .id(SharedString::from(id))
                .group("explorer-action")
                .size(px(24.0))
                .flex_none()
                .rounded(px(5.0))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .text_color(colors().subtle)
                .hover(|button| button.bg(frame_hover()).text_color(colors().foreground))
                .tooltip(move |_, cx| sidebar_tooltip(label, cx))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    svg()
                        .path(icon)
                        .size(px(14.0))
                        .flex_none()
                        .text_color(colors().muted)
                        .group_hover("explorer-action", |icon| {
                            icon.text_color(colors().foreground)
                        }),
                )
        };
        div()
            .h(px(34.0))
            .w_full()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(2.0))
            .pl_3()
            .pr_2()
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .truncate()
                    .text_size(px(12.5))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(colors().muted)
                    .child(name),
            )
            .child(
                action(
                    "explorer-new-file",
                    "chrome-icons/file-plus.svg",
                    "New file",
                )
                .on_click(cx.listener(|this, _, _, cx| this.begin_new_entry(false, cx))),
            )
            .child(
                action(
                    "explorer-new-folder",
                    "chrome-icons/folder-plus.svg",
                    "New folder",
                )
                .on_click(cx.listener(|this, _, _, cx| this.begin_new_entry(true, cx))),
            )
            .child(
                action(
                    "explorer-collapse",
                    "chrome-icons/collapse-all.svg",
                    "Collapse folders",
                )
                .on_click(cx.listener(|this, _, _, cx| this.collapse_file_tree(cx))),
            )
            .child(
                action("explorer-refresh", "chrome-icons/refresh.svg", "Refresh")
                    .on_click(cx.listener(|this, _, _, cx| this.refresh_project_files(cx))),
            )
            .into_any_element()
    }
}
