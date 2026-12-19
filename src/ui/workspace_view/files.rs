use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use gpui::{AnyElement, Context, Div, Task, Timer, div, prelude::*, px, svg};
use notify::{EventKind, RecursiveMode, Watcher};

use super::{ProjectFileRow, RightSidebarMode};
use crate::ports::files::{FileEntryKind, FileSystemPort, SKIPPED_DIRECTORY_NAMES};
use crate::ports::git::{GitFileStatus, GitRepositorySnapshot};
use crate::ui::theme::{MONO_FONT, colors};

pub(crate) fn collect_project_files(
    port: &dyn FileSystemPort,
    root: &Path,
    directory: &Path,
    depth: usize,
    expanded: &HashSet<PathBuf>,
    show_hidden: bool,
    output: &mut Vec<ProjectFileRow>,
) -> anyhow::Result<()> {
    const MAX_VISIBLE_FILE_ROWS: usize = 5_000;
    if output.len() >= MAX_VISIBLE_FILE_ROWS {
        return Ok(());
    }
    for entry in port.list_directory_limited(
        root,
        directory,
        show_hidden,
        MAX_VISIBLE_FILE_ROWS - output.len(),
    )? {
        if output.len() >= MAX_VISIBLE_FILE_ROWS {
            break;
        }
        let child_path = (entry.kind == FileEntryKind::Directory && expanded.contains(&entry.path))
            .then(|| entry.path.clone());
        output.push(ProjectFileRow {
            entry,
            depth,
            expanded: child_path.is_some(),
        });
        if let Some(child_path) = child_path {
            collect_project_files(
                port,
                root,
                &child_path,
                depth + 1,
                expanded,
                show_hidden,
                output,
            )?;
        }
    }
    Ok(())
}

struct FileIconStyle {
    glyph: Option<&'static str>,
    color: gpui::Rgba,
}

fn file_icon_style(name: &str) -> FileIconStyle {
    let lower = name.to_ascii_lowercase();
    let extension = Path::new(&lower)
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or("");
    let (glyph, color) = match (lower.as_str(), extension) {
        ("cargo.toml" | "cargo.lock", _) | (_, "toml") => ("⚙", colors().muted),
        (_, "rs") => ("Rs", gpui::rgb(0xdea584)),
        (_, "md" | "mdx") => ("Md", colors().accent),
        (_, "json" | "jsonc") => ("{}", gpui::rgb(0xcbcb41)),
        (_, "lock") => ("L", colors().subtle),
        (_, "yml" | "yaml") => ("Y", colors().muted),
        (_, "gitignore" | "gitattributes") | (".gitignore", _) => ("⊘", gpui::rgb(0xf05033)),
        ("license" | "licence" | "notice" | "copying", _) => ("©", colors().subtle),
        (_, "ts" | "tsx") => ("Ts", gpui::rgb(0x519aba)),
        (_, "js" | "jsx" | "mjs" | "cjs") => ("Js", gpui::rgb(0xcbcb41)),
        (_, "css" | "scss") => ("#", gpui::rgb(0x9b7ed9)),
        (_, "html" | "htm" | "svg") => ("<>", gpui::rgb(0xe34c26)),
        (_, "py") => ("Py", gpui::rgb(0x3572a5)),
        (_, "go") => ("Go", gpui::rgb(0x00add8)),
        (_, "sh" | "bash" | "zsh") => ("$", colors().success),
        (_, "png" | "jpg" | "jpeg" | "gif" | "webp" | "ico") => ("▣", gpui::rgb(0xa074c4)),
        _ => {
            return FileIconStyle {
                glyph: None,
                color: colors().subtle,
            };
        }
    };
    FileIconStyle {
        glyph: Some(glyph),
        color,
    }
}

pub(crate) fn file_tree_icon_color(kind: FileEntryKind, name: &str) -> gpui::Rgba {
    match kind {
        FileEntryKind::Directory => colors().folder,
        FileEntryKind::Symlink => colors().accent,
        FileEntryKind::File => file_icon_style(name).color,
    }
}

/// Folder / file glyph for the Files tree. Folders use bundled monochrome SVGs;
/// files keep a compact extension-aware letter/dot so the tree stays light.
pub(crate) fn file_tree_icon(
    kind: FileEntryKind,
    expanded: bool,
    name: &str,
    color: gpui::Rgba,
) -> AnyElement {
    match kind {
        FileEntryKind::Directory => {
            let path = if expanded {
                "file-icons/folder-open.svg"
            } else {
                "file-icons/folder.svg"
            };
            svg()
                .path(path)
                .size(px(14.0))
                .flex_none()
                .text_color(color)
                .into_any_element()
        }
        FileEntryKind::Symlink => div()
            .flex_none()
            .font_family(MONO_FONT)
            .text_size(px(11.0))
            .line_height(px(16.0))
            .text_color(color)
            .child("↗")
            .into_any_element(),
        FileEntryKind::File => {
            let Some(glyph) = file_icon_style(name).glyph else {
                return svg()
                    .path("file-icons/file.svg")
                    .size(px(13.0))
                    .flex_none()
                    .text_color(color)
                    .into_any_element();
            };
            div()
                .flex_none()
                .font_family(MONO_FONT)
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_size(px(8.5))
                .line_height(px(16.0))
                .text_color(color)
                .child(glyph)
                .into_any_element()
        }
    }
}

pub(crate) fn relative_repo_path(path: &Path, root: &Path) -> Option<String> {
    path.strip_prefix(root)
        .ok()
        .map(|relative| relative.to_string_lossy().replace('\\', "/"))
}

pub(crate) fn git_status_color(status: GitFileStatus) -> gpui::Rgba {
    match status {
        GitFileStatus::Modified | GitFileStatus::TypeChanged => colors().git_modified,
        GitFileStatus::Added
        | GitFileStatus::Untracked
        | GitFileStatus::Renamed
        | GitFileStatus::Copied => colors().git_added,
        GitFileStatus::Deleted | GitFileStatus::Conflicted => colors().git_deleted,
    }
}

pub(crate) fn git_status_rank(status: GitFileStatus) -> u8 {
    match status {
        GitFileStatus::Conflicted => 0,
        GitFileStatus::Deleted => 1,
        GitFileStatus::Modified | GitFileStatus::TypeChanged => 2,
        GitFileStatus::Renamed | GitFileStatus::Copied => 3,
        GitFileStatus::Added => 4,
        GitFileStatus::Untracked => 5,
    }
}

/// Built once when Files first displays a new worktree snapshot.
#[derive(Default)]
pub(crate) struct FileStatusIndex {
    files: HashMap<String, GitFileStatus>,
    dirs: HashMap<String, GitFileStatus>,
}

impl FileStatusIndex {
    pub(crate) fn new(snapshot: &GitRepositorySnapshot) -> Self {
        let files = snapshot
            .changes
            .iter()
            .map(|change| (change.path.replace('\\', "/"), change.status))
            .collect();
        let dirs = aggregate_dir_statuses(&files)
            .into_iter()
            .map(|(path, status)| (path.to_owned(), status))
            .collect();
        Self { files, dirs }
    }

    pub(crate) fn get(&self, path: &str, directory: bool) -> Option<GitFileStatus> {
        let file = self.files.get(path).copied();
        if directory && let Some(&status) = self.dirs.get(path) {
            return Some(file.map_or(status, |f| {
                if git_status_rank(f) < git_status_rank(status) {
                    f
                } else {
                    status
                }
            }));
        }
        file
    }
}

/// Only materialize directory keys. Exact path matches use the file map.
pub(crate) fn aggregate_dir_statuses(
    statuses: &HashMap<String, GitFileStatus>,
) -> HashMap<&str, GitFileStatus> {
    let mut directories = HashMap::new();
    for (path, status) in statuses {
        let prefixes = path
            .match_indices(['/', '\\'])
            .map(|(index, _)| index)
            .chain(std::iter::once(0));
        for length in prefixes {
            let entry = directories.entry(&path[..length]).or_insert(*status);
            if git_status_rank(*status) < git_status_rank(*entry) {
                *entry = *status;
            }
        }
    }
    directories
}

/// Right-side indicator: letter for modified/renamed, colored dots for add/delete.
pub(crate) fn git_status_trailing(status: GitFileStatus) -> Div {
    let slot = div()
        .size(px(12.0))
        .flex_none()
        .flex()
        .items_center()
        .justify_center();
    let label = match status {
        GitFileStatus::Modified | GitFileStatus::TypeChanged => "M",
        GitFileStatus::Renamed => "R",
        GitFileStatus::Copied => "C",
        GitFileStatus::Conflicted => "U",
        GitFileStatus::Added | GitFileStatus::Untracked | GitFileStatus::Deleted => {
            return slot.child(
                div()
                    .size(px(6.0))
                    .flex_none()
                    .rounded_full()
                    .bg(git_status_color(status)),
            );
        }
    };
    slot.font_family(MONO_FONT)
        .text_size(px(10.0))
        .line_height(px(12.0))
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(git_status_color(status))
        .child(label)
}

const FILES_WATCH_DEBOUNCE: Duration = Duration::from_millis(200);

pub(super) struct FilesWatch {
    pub root: PathBuf,
    // None means no change. The flag records whether the preview also changed.
    deferred: Option<bool>,
    // Dropping this sender releases the thread even when no files change.
    _stop: mpsc::Sender<()>,
    _task: Task<()>,
}

/// `home` marks a watch on the home folder (where new spaces start),
/// where `Library` and dot folders change constantly without being browsed.
fn event_should_refresh(root: &Path, home: bool, event: &notify::Event) -> bool {
    if matches!(event.kind, EventKind::Access(_) | EventKind::Other) {
        return false;
    }
    event.paths.iter().any(|path| {
        let Ok(relative) = path.strip_prefix(root) else {
            return false;
        };
        if relative
            .components()
            .any(|component| component.as_os_str() == ".git")
        {
            return false;
        }
        !relative.components().next().is_some_and(|component| {
            component.as_os_str().to_str().is_some_and(|name| {
                SKIPPED_DIRECTORY_NAMES.contains(&name)
                    || (home && (name == "Library" || name.starts_with('.')))
            })
        })
    })
}

// Missing paths, event loss or a full queue require a conservative reload.
type FileChange = Option<Vec<PathBuf>>;

fn changed_paths(event: notify::Event) -> FileChange {
    // Some backends only report one side of a rename.
    let rename = matches!(
        event.kind,
        EventKind::Modify(notify::event::ModifyKind::Name(_))
    );
    (!rename || event.paths.len() >= 2).then_some(event.paths)
}

fn affects_preview(event: &FileChange, path: &Path) -> bool {
    event
        .as_ref()
        .is_none_or(|paths| paths.iter().any(|changed| path.starts_with(changed)))
}

fn run_files_watcher(
    root: PathBuf,
    home: bool,
    events: async_channel::Sender<FileChange>,
    stop: mpsc::Receiver<()>,
) {
    let watched = root.clone();
    let mut watcher =
        match notify::recommended_watcher(move |result: notify::Result<notify::Event>| {
            let change = match result {
                Err(_) => None,
                Ok(event) if event.need_rescan() || event.paths.is_empty() => None,
                Ok(event) if event_should_refresh(&watched, home, &event) => changed_paths(event),
                Ok(_) => return,
            };
            if let Err(async_channel::TrySendError::Full(_)) = events.try_send(change) {
                let _ = events.force_send(None);
            }
        }) {
            Ok(watcher) => watcher,
            Err(_) => return,
        };
    if watcher.watch(&root, RecursiveMode::Recursive).is_ok() {
        let _ = stop.recv();
    }
}

impl super::WorkspaceView {
    pub(super) fn sync_files_panel(&mut self, sidebar: bool, cx: &mut Context<Self>) {
        let root = sidebar.then(|| self.project_root());
        if self.explorer.watch.as_ref().map(|watch| &watch.root) != root.as_ref() {
            self.explorer.watch = None;
            if let Some(root) = &root
                && root.is_dir()
            {
                self.start_files_watcher(root.clone(), cx);
            }
        }
        // Changes needs the watcher too, but only Files needs a directory walk.
        let files_root = root.filter(|_| self.right_sidebar_mode == RightSidebarMode::Files);
        if self.explorer.root != files_root {
            self.explorer.root = files_root;
            self.explorer.rows = Default::default();
            self.explorer.error = None;
            self.refresh_project_files(cx);
        }
        if self.window_is_active
            && let Some(reload) = self
                .explorer
                .watch
                .as_mut()
                .and_then(|watch| watch.deferred.take())
        {
            self.files_changed(reload, cx);
        }
    }

    fn files_changed(&mut self, reload: bool, cx: &mut Context<Self>) {
        if !self.window_is_active {
            if let Some(watch) = &mut self.explorer.watch {
                *watch.deferred.get_or_insert(false) |= reload;
            }
            return;
        }
        if self.explorer.root.is_some() {
            self.refresh_project_files(cx);
        }
        self.diff_view.update(cx, |diff_view, cx| {
            diff_view.refresh_from_fs_event(reload, cx)
        });
    }

    fn start_files_watcher(&mut self, root: PathBuf, cx: &mut Context<Self>) {
        let (stop_tx, stop_rx) = mpsc::channel();
        let (event_tx, event_rx) = async_channel::bounded(8);
        let watch_root = root.clone();
        let home = self.home_directory.as_deref() == Some(root.as_path());
        if thread::Builder::new()
            .name("vibra-files-watch".into())
            .spawn(move || run_files_watcher(watch_root, home, event_tx, stop_rx))
            .is_err()
        {
            self.explorer.watch = None;
            return;
        }
        let owner = root.clone();
        let task = cx.spawn(async move |this, cx| {
            while let Ok(first) = event_rx.recv().await {
                Timer::after(FILES_WATCH_DEBOUNCE).await;
                if this
                    .update(cx, |this, cx| {
                        if this.project_root() != owner || !this.settings.right_sidebar_visible {
                            return;
                        }
                        let preview = this.diff_view.read(cx).preview_path();
                        let mut reload = preview.is_some_and(|path| affects_preview(&first, path));
                        while let Ok(change) = event_rx.try_recv() {
                            reload |= preview.is_some_and(|path| affects_preview(&change, path));
                        }
                        this.files_changed(reload, cx);
                    })
                    .is_err()
                {
                    break;
                }
            }
        });
        self.explorer.watch = Some(FilesWatch {
            root,
            deferred: None,
            _stop: stop_tx,
            _task: task,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directory_status_index_uses_path_boundaries_and_priority() {
        let statuses = HashMap::from([
            ("src/main.rs".into(), GitFileStatus::Modified),
            ("src/nested/lib.rs".into(), GitFileStatus::Untracked),
            ("srcfile.rs".into(), GitFileStatus::Deleted),
            ("docs/readme.md".into(), GitFileStatus::Added),
            ("src/conflict.rs".into(), GitFileStatus::Conflicted),
        ]);

        let directories = aggregate_dir_statuses(&statuses);
        assert_eq!(directories.get(""), Some(&GitFileStatus::Conflicted));
        assert_eq!(directories.get("src"), Some(&GitFileStatus::Conflicted));
        assert_eq!(
            directories.get("src/nested"),
            Some(&GitFileStatus::Untracked)
        );
        assert_eq!(directories.get("docs"), Some(&GitFileStatus::Added));
        assert_eq!(directories.get("srcfile"), None);
    }

    #[test]
    fn file_events_reload_only_the_affected_preview_or_a_lost_batch() {
        let preview = Path::new("/repo/sub/file.rs");
        let change = |path: &str| Some(vec![PathBuf::from(path)]);
        assert!(affects_preview(&change("/repo/sub/file.rs"), preview));
        assert!(affects_preview(&change("/repo/sub"), preview));
        assert!(affects_preview(&None, preview));
        let rename = notify::Event::new(EventKind::Modify(notify::event::ModifyKind::Name(
            notify::event::RenameMode::Any,
        )))
        .add_path("/repo/renamed".into());
        assert!(affects_preview(&changed_paths(rename), preview));
        assert!(!affects_preview(&change("/repo/sub/file.rs.bak"), preview));
        assert!(!affects_preview(&change("/repo/another.rs"), preview));
    }

    #[gpui::test]
    fn unchanged_roots_reuse_the_tree_and_background_events_refresh_once(
        cx: &mut gpui::TestAppContext,
    ) {
        let (root, _, _, window) = super::super::tests::open_recording_workspace(cx, "files-panel");
        cx.run_until_parked();
        window
            .update(cx, |view, _, cx| {
                let first = view.explorer.request_id;
                view.sync_files_panel(true, cx);
                assert_eq!(view.explorer.request_id, first);
                view.window_is_active = false;
                for preview in [true, false, false] {
                    view.files_changed(preview, cx);
                }
                assert_eq!(view.explorer.request_id, first);
                assert_eq!(view.explorer.watch.as_ref().unwrap().deferred, Some(true));
                view.window_is_active = true;
                view.sync_files_panel(true, cx);
                view.sync_files_panel(true, cx);
                assert_eq!(view.explorer.request_id, first + 1);
                view.sync_files_panel(false, cx);
                assert!(view.explorer.watch.is_none());
                assert!(view.explorer.rows.is_empty());
                std::fs::write(root.join("new.rs"), "").unwrap();
                view.sync_files_panel(true, cx);
            })
            .unwrap();
        cx.run_until_parked();
        window
            .update(cx, |view, window, _| {
                assert!(
                    view.explorer
                        .rows
                        .iter()
                        .any(|row| row.entry.name == "new.rs")
                );
                window.remove_window();
            })
            .unwrap();
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn watcher_ignores_generated_trees_but_refreshes_sources() {
        let event = |path: &str| notify::Event {
            kind: EventKind::Modify(notify::event::ModifyKind::Any),
            paths: vec![PathBuf::from(path)],
            attrs: Default::default(),
        };
        assert!(!event_should_refresh(
            Path::new("/repo"),
            false,
            &event("/repo/target/debug/file")
        ));
        assert!(!event_should_refresh(
            Path::new("/repo"),
            false,
            &event("/repo/node_modules/pkg/file")
        ));
        assert!(event_should_refresh(
            Path::new("/repo"),
            false,
            &event("/repo/src/main.rs")
        ));
        assert!(event_should_refresh(
            Path::new("/repo/build"),
            false,
            &event("/repo/build/src/main.rs")
        ));
        assert!(event_should_refresh(
            Path::new("/repo"),
            false,
            &event("/repo/src/build/main.rs")
        ));
        let home = Path::new("/Users/demo");
        for noisy in ["/Users/demo/Library/Caches/x", "/Users/demo/.cache/x"] {
            assert!(!event_should_refresh(home, true, &event(noisy)));
            assert!(event_should_refresh(home, false, &event(noisy)));
        }
        assert!(event_should_refresh(
            home,
            true,
            &event("/Users/demo/Desktop/notes.txt")
        ));
    }
}
