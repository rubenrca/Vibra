//! Compact Changes navigation and the central Git review.
//!
//! - The review is one virtualized `list()` at line granularity (see
//!   [`crate::ui::diff_rows`]): one scroll for every file, only the visible
//!   slice renders, and a collapsed file has no body rows at all.
//! - The current file's header sticks to the top and is pushed away by the
//!   next one.
//! - Two layouts (unified / split) and optional wrapping, persisted in
//!   settings. Without wrapping, horizontal scrolling moves only the code
//!   plane, in sync across files and split halves, while gutters stay put.
//! - Lines take review comments that are pasted into the agent's terminal as
//!   one prompt.
//! - Scopes: working tree, branch changes, the latest agent turn (the tree as
//!   it stood when an agent started working vs. the tree now), and history.
//! - Syntax highlighting uses both whole files when available, so state
//!   opened outside a hunk (block comments, strings) still colors correctly.

mod changes_panel;
mod external;
mod history;
mod rendering;
mod repository;
mod rows;
mod sidebar;
pub(crate) use external::ExternalDiffSource;
pub(crate) use history::format_short_date;
pub(crate) use sidebar::DiffFileIndexView;

use std::collections::{HashMap, HashSet, VecDeque};
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use gpui::{
    Context, EventEmitter, FocusHandle, IntoElement, ListAlignment, ListState, Render, Rgba,
    SharedString, Task, Timer, Window, div, prelude::*, px,
};

use uuid::Uuid;

use crate::domain::work_items::FileViewed;
use crate::ports::files::FileSystemPort;
use crate::ports::git::{
    GitBranchChanges, GitBranchRef, GitCommit, GitCommitChanges, GitDiffRow, GitDiffRowKind,
    GitFileChange, GitFileStatus, GitHistory, GitPort, GitRepositorySnapshot,
};
use crate::ui::diff_document::DiffDocument;
use crate::ui::diff_rows::{
    BodyRow, CommentAnchor, DiffLayout, FoldReveal, RemoteThread, ReviewComment, ReviewRow,
    review_prompt,
};
use crate::ui::file_view::FileView;
use crate::ui::git_graph::GitGraphRow;
use crate::ui::text_edit::delete_last_word;
use crate::ui::theme::colors;

const POLL_INTERVAL: Duration = Duration::from_millis(2_500);
const HISTORY_ROW_HEIGHT: f32 = 36.0;
const HISTORY_HEADER_HEIGHT: f32 = 24.0;
pub(crate) const GRAPH_LANE_WIDTH: f32 = 12.0;
const HISTORY_AUTHOR_WIDTH: f32 = 88.0;
const HISTORY_DATE_WIDTH: f32 = 88.0;
const HISTORY_SHA_WIDTH: f32 = 64.0;
const HISTORY_PAGE: usize = 250;

const FILE_HEADER_HEIGHT: f32 = 38.0;
const SECTION_HEIGHT: f32 = 32.0;
/// Every file is a card inset from the list edges, with a gap below it.
const CARD_INSET: f32 = 12.0;
const CARD_GAP: f32 = 8.0;
const CARD_RADIUS: f32 = 8.0;
/// Card side borders, which also narrow the code plane.
const CARD_BORDERS: f32 = 2.0;
/// Room under a card's last row so its square fill clears the rounded corners.
const CARD_FOOTER: f32 = 6.0;
/// Colored edge that marks an added or removed line.
const CHANGE_BAR_WIDTH: f32 = 3.0;
/// Row height at the default code size; other sizes keep the proportion.
const BASE_DIFF_FONT_SIZE: f32 = 12.0;
const BASE_DIFF_ROW_HEIGHT: f32 = 20.0;
const COMMENT_ACTION_WIDTH: f32 = 20.0;
const SPLIT_DIVIDER_WIDTH: f32 = 1.0;
const CODE_PADDING_LEFT: f32 = 4.0;
/// Breathing room after the widest line when scrolled fully right.
const CODE_PADDING_RIGHT: f32 = 24.0;
const COMMENT_BUTTON_SIZE: f32 = 16.0;
const FOLD_DURATION: Duration = Duration::from_millis(180);
/// Rows searched below the scroll top for the header that pushes the sticky one.
const STICKY_PUSH_SCAN: usize = 96;
const MAX_EXPANDED_DIFFS: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum GitPanelMode {
    Worktree,
    Branch,
    LatestTurn,
    ChatTurn,
    History,
}

impl GitPanelMode {
    fn label(self) -> &'static str {
        match self {
            Self::Worktree => "Working tree",
            Self::Branch => "Branch changes",
            Self::LatestTurn => "Last turn",
            Self::ChatTurn => "Chat changes",
            Self::History => "History",
        }
    }
}

/// The whole working tree frozen when an agent started its latest turn.
#[derive(Debug, Clone)]
struct TurnBaseline {
    tree: String,
    end: TurnEnd,
    started: Instant,
    agent: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum TurnEnd {
    Live,
    Frozen(String),
    Unavailable,
}

struct FileFold {
    expanding: bool,
    generation: u64,
}

/// The only state retained when leaving a commit with unfinished comments.
#[derive(Default)]
pub(crate) struct ReviewNotes {
    comments: Vec<ReviewComment>,
    draft: Option<CommentDraft>,
    last_id: u64,
}

impl ReviewNotes {
    pub(crate) fn has_work(&self) -> bool {
        !self.comments.is_empty()
            || self
                .draft
                .as_ref()
                .is_some_and(|draft| draft.restore.is_some() || !draft.body.trim().is_empty())
    }

    fn insert(&mut self, comment: ReviewComment) {
        self.comments.push(comment);
        self.comments.sort_by(|left, right| {
            (&left.anchor.path, left.anchor.line, left.id).cmp(&(
                &right.anchor.path,
                right.anchor.line,
                right.id,
            ))
        });
    }
}

struct CommentDraft {
    anchor: CommentAnchor,
    excerpt: String,
    body: String,
    /// The comment being edited; restored when the edit is cancelled.
    restore: Option<ReviewComment>,
}

/// Identity of a list row that survives a rebuild, used to keep the scroll
/// position anchored when files load, fold, or change layout.
#[derive(Debug, Clone, PartialEq, Eq)]
enum RowKey {
    StagedSection,
    Header(String),
    Loading(String),
    Body(String, usize),
    ContextFold(String, usize),
    Comment(u64),
    Thread(String),
    Draft,
    Folding(String),
}

/// Paint-time numbers shared by every row of one frame.
#[derive(Debug, Clone, Copy)]
struct RowMetrics {
    font_size: f32,
    line_height: f32,
    hunk_height: f32,
    fold_height: f32,
    char_width: f32,
    wrap: bool,
    h_offset: f32,
}

impl RowMetrics {
    fn gutter_width(&self, max_line_number: usize) -> f32 {
        let digits = max_line_number.max(1).to_string().len().max(3) as f32;
        (digits * self.char_width * 0.9 + 28.0).ceil()
    }

    /// Column holding a changed line's `+` or `−`, between number and code.
    fn sign_width(&self) -> f32 {
        (self.char_width + 10.0).ceil()
    }

    /// Analytic height of one body row without wrapping (drives the fold tween).
    fn body_row_height(&self, rows: &[GitDiffRow], row: BodyRow) -> f32 {
        match row {
            BodyRow::Line(index) => match rows.get(index).map(|row| row.kind) {
                Some(GitDiffRowKind::Hunk) => self.hunk_height,
                Some(GitDiffRowKind::Section) => SECTION_HEIGHT - 4.0,
                _ => self.line_height,
            },
            BodyRow::Split { .. } => self.line_height,
            BodyRow::Fold { .. } => self.fold_height,
        }
    }
}

pub struct DiffView {
    external: Option<external::ExternalReview>,
    full_file: bool,
    /// GitHub's per-user "Viewed" marks; `None` hides the checkbox.
    viewed: Option<HashMap<String, FileViewed>>,
    /// Published remote conversations, shown read-only under their line.
    remote_threads: Vec<RemoteThread>,
    /// Shown inside another page: no terminal split and no Escape to close.
    embedded: bool,
    /// The hosting page draws the layout, wrap, and fold controls itself,
    /// so the review shows only its files, with lighter file headers.
    host_toolbar: bool,
    context_root: PathBuf,
    mode: GitPanelMode,
    snapshot: Option<GitRepositorySnapshot>,
    branch_changes: Option<GitBranchChanges>,
    branches: Vec<GitBranchRef>,
    selected_base: Option<String>,
    selected_head: Option<String>,
    branch_picker: Option<bool>,
    branch_error: Option<SharedString>,
    history: Option<Arc<GitHistory>>,
    history_graph: Arc<Vec<GitGraphRow>>,
    selected_commit: Option<GitCommit>,
    commit_changes: Option<GitCommitChanges>,
    commit_error: Option<SharedString>,
    commit_refreshing: bool,
    commit_request_id: u64,
    _commit_task: Option<Task<()>>,
    /// Repository root → tree captured when an agent last started working there.
    turn_baselines: HashMap<PathBuf, TurnBaseline>,
    /// Baseline the shown turn changes were computed against.
    turn_baseline: Option<TurnBaseline>,
    turn_changes: Option<GitCommitChanges>,
    turn_error: Option<SharedString>,
    turn_refreshing: bool,
    turn_settled: bool,
    turn_request_id: u64,
    _turn_task: Option<Task<()>>,
    /// Closing a pane or returning to idle seals that turn's comparison.
    turn_stops: HashMap<Uuid, async_channel::Sender<()>>,
    /// Paths currently expanded; multiple files may stay open.
    expanded: HashSet<String>,
    expanded_order: VecDeque<String>,
    /// Prepared diffs for expanded (and recently expanded) paths.
    documents: HashMap<String, CachedDiffDocument>,
    status_index: std::cell::OnceCell<Arc<crate::ui::workspace_view::FileStatusIndex>>,
    panel_visible: bool,
    review_expanded: bool,
    selected_review_path: Option<String>,
    file_preview: Option<(PathBuf, gpui::Entity<FileView>)>,
    focus_handle: FocusHandle,
    refreshing: bool,
    refresh_pending: bool,
    /// First snapshot for the current root has finished (success, none, or error).
    snapshot_settled: bool,
    branch_refreshing: bool,
    history_refreshing: bool,
    snapshot_error: Option<SharedString>,
    error: Option<SharedString>,
    snapshot_request_id: u64,
    branch_request_id: u64,
    history_request_id: u64,
    /// Monotonic id so stale per-path loads are ignored.
    diff_request_id: u64,
    /// Path → request and source identity that own the in-flight load.
    pending_loads: HashMap<String, PendingDiffLoad>,
    git_port: Arc<dyn GitPort>,
    _snapshot_task: Option<Task<()>>,
    _branch_task: Option<Task<()>>,
    _history_task: Option<Task<()>>,
    _diff_tasks: Vec<Task<()>>,
    _poll_task: Task<()>,
    layout: DiffLayout,
    wrap: bool,
    font_size: f32,
    /// Monospace advance at `font_size`, measured during render.
    char_width: f32,
    list_state: ListState,
    rows: Arc<Vec<ReviewRow>>,
    /// Files in display order; `ReviewRow` file indices point here.
    row_files: Arc<Vec<GitFileChange>>,
    rows_signature: Option<u64>,
    /// Header to scroll to after the next row rebuild.
    pending_reveal: Option<String>,
    /// Shared horizontal scroll of the code plane (0 = flush left).
    h_offset: f32,
    h_max: f32,
    folds: HashMap<String, FileFold>,
    fold_generation: u64,
    /// Path → how far each of its unchanged-line folds has been opened.
    /// Reset whenever the file's diff is reloaded.
    fold_reveals: HashMap<String, HashMap<usize, FoldReveal>>,
    pub(crate) notes: ReviewNotes,
    review_delivery: Option<PendingReviewDelivery>,
    /// The review fills its tab (the default); off, it shares the center
    /// with the terminal.
    review_focused: bool,
    toolbar_layout: rendering::ToolbarLayout,
    /// Set when a commit was opened from the Changes graph; closing its
    /// review returns to the scope the user was reading.
    return_to_scope: Option<GitPanelMode>,
    changes: changes_panel::ChangesPanelState,
}

/// What a live fold bar needs to reveal its lines.
#[derive(Debug, Clone)]
struct FoldActions {
    /// List row, for unique element ids.
    ix: usize,
    path: String,
    fold: usize,
    len: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct DiffSource {
    repository: PathBuf,
    change: GitFileChange,
    against: Option<String>,
    head: Option<String>,
    worktree_version: Option<WorktreeFileVersion>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct WorktreeFileVersion {
    length: u64,
    modified: Option<SystemTime>,
    changed_seconds: i64,
    changed_nanoseconds: i64,
    inode: u64,
}

impl DiffSource {
    fn new(
        snapshot: &GitRepositorySnapshot,
        change: &GitFileChange,
        against: Option<&str>,
        head: Option<&str>,
    ) -> Self {
        let worktree_version = if head.is_none() {
            std::fs::symlink_metadata(snapshot.root.join(&change.path))
                .ok()
                .map(|metadata| WorktreeFileVersion {
                    length: metadata.len(),
                    modified: metadata.modified().ok(),
                    changed_seconds: metadata.ctime(),
                    changed_nanoseconds: metadata.ctime_nsec(),
                    inode: metadata.ino(),
                })
        } else {
            None
        };
        Self {
            repository: snapshot.root.clone(),
            change: change.clone(),
            against: against.map(str::to_owned),
            worktree_version,
            head: head.map(str::to_owned),
        }
    }
}

struct CachedDiffDocument {
    source: DiffSource,
    document: Arc<DiffDocument>,
}

struct PendingDiffLoad {
    request_id: u64,
    source: DiffSource,
}

struct PendingReviewDelivery {
    id: Uuid,
    comment_ids: Vec<u64>,
}

pub enum DiffViewEvent {
    /// Status, layout, or expansion changed; the workspace repaints.
    Changed,
    /// The user closed the central review and expects keyboard input in the terminal.
    ReturnToTerminal,
    /// The toolbar changed a persisted preference.
    PreferencesChanged { split: bool, wrap: bool },
    /// Review comments to paste into the agent's terminal.
    SendReview { prompt: String, delivery_id: Uuid },
    /// A file or commit was opened for review; show its tab.
    ReviewOpened,
    /// The user checked or cleared a file's "Viewed" mark.
    ToggleViewed { path: String, viewed: bool },
}

impl EventEmitter<DiffViewEvent> for DiffView {}

impl DiffView {
    pub fn new(context_root: PathBuf, git_port: Arc<dyn GitPort>, cx: &mut Context<Self>) -> Self {
        let poll_task = cx.spawn(async move |this, cx| {
            loop {
                Timer::after(POLL_INTERVAL).await;
                if this
                    .update(cx, |this, cx| {
                        if this.external.is_none()
                            && crate::ui::idle::should_poll_git_snapshot(this.panel_visible)
                        {
                            this.refresh_visible_sources(false, cx);
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        });
        Self {
            external: None,
            full_file: false,
            viewed: None,
            remote_threads: Vec::new(),
            embedded: false,
            host_toolbar: false,
            context_root,
            mode: GitPanelMode::Worktree,
            snapshot: None,
            branch_changes: None,
            branches: Vec::new(),
            selected_base: None,
            selected_head: None,
            branch_picker: None,
            branch_error: None,
            history: None,
            history_graph: Arc::new(Vec::new()),
            selected_commit: None,
            commit_changes: None,
            commit_error: None,
            commit_refreshing: false,
            commit_request_id: 0,
            _commit_task: None,
            turn_baselines: HashMap::new(),
            turn_baseline: None,
            turn_changes: None,
            turn_error: None,
            turn_refreshing: false,
            turn_settled: false,
            turn_request_id: 0,
            _turn_task: None,
            turn_stops: HashMap::new(),
            expanded: HashSet::new(),
            expanded_order: VecDeque::new(),
            documents: HashMap::new(),
            status_index: Default::default(),
            panel_visible: false,
            review_expanded: false,
            selected_review_path: None,
            file_preview: None,
            focus_handle: cx.focus_handle(),
            refreshing: false,
            refresh_pending: false,
            snapshot_settled: false,
            branch_refreshing: false,
            history_refreshing: false,
            snapshot_error: None,
            error: None,
            snapshot_request_id: 0,
            branch_request_id: 0,
            history_request_id: 0,
            diff_request_id: 0,
            pending_loads: HashMap::new(),
            git_port,
            _snapshot_task: None,
            _branch_task: None,
            _history_task: None,
            _diff_tasks: Vec::new(),
            _poll_task: poll_task,
            layout: DiffLayout::Unified,
            wrap: false,
            font_size: BASE_DIFF_FONT_SIZE,
            char_width: BASE_DIFF_FONT_SIZE * 0.6,
            list_state: ListState::new(0, ListAlignment::Top, px(400.0)),
            rows: Arc::new(Vec::new()),
            row_files: Arc::new(Vec::new()),
            rows_signature: None,
            pending_reveal: None,
            h_offset: 0.0,
            h_max: 0.0,
            folds: HashMap::new(),
            fold_generation: 0,
            fold_reveals: HashMap::new(),
            notes: ReviewNotes::default(),
            review_delivery: None,
            review_focused: true,
            toolbar_layout: Default::default(),
            return_to_scope: None,
            changes: changes_panel::ChangesPanelState::new(),
        }
    }

    /// Persisted review preferences, applied at startup and from Settings.
    pub fn set_preferences(
        &mut self,
        split: bool,
        wrap: bool,
        font_size: f32,
        cx: &mut Context<Self>,
    ) {
        let layout = DiffLayout::from_split(split);
        if self.layout == layout && self.wrap == wrap && self.font_size == font_size {
            return;
        }
        self.layout = layout;
        self.wrap = wrap;
        self.font_size = font_size;
        if let Some((_, file)) = &self.file_preview {
            file.update(cx, |file, cx| file.set_font_size(font_size, cx));
        }
        if wrap {
            self.h_offset = 0.0;
        }
        cx.notify();
    }

    /// Show the per-file "Viewed" checkbox with these marks, or hide it.
    pub(crate) fn set_viewed(
        &mut self,
        viewed: Option<HashMap<String, FileViewed>>,
        cx: &mut Context<Self>,
    ) {
        if self.viewed != viewed {
            self.viewed = viewed;
            cx.notify();
        }
    }

    pub(crate) fn set_file_viewed(
        &mut self,
        path: &str,
        mark: Option<FileViewed>,
        cx: &mut Context<Self>,
    ) {
        let Some(viewed) = self.viewed.as_mut() else {
            return;
        };
        if viewed.get(path).copied() == mark {
            return;
        }
        if let Some(mark) = mark {
            viewed.insert(path.to_owned(), mark);
        } else {
            viewed.remove(path);
        }
        cx.notify();
    }

    pub(crate) fn set_remote_threads(
        &mut self,
        threads: Vec<RemoteThread>,
        cx: &mut Context<Self>,
    ) {
        if self.remote_threads != threads {
            self.remote_threads = threads;
            cx.notify();
        }
    }

    /// The review lives inside another page instead of a terminal tab.
    pub(crate) fn set_embedded(&mut self, cx: &mut Context<Self>) {
        self.embedded = true;
        self.review_expanded = true;
        cx.notify();
    }

    /// The hosting page draws the review's controls from here on.
    pub(crate) fn set_host_toolbar(&mut self, cx: &mut Context<Self>) {
        self.host_toolbar = true;
        cx.notify();
    }

    pub(crate) fn is_split(&self) -> bool {
        self.layout.is_split()
    }

    pub(crate) fn wraps(&self) -> bool {
        self.wrap
    }

    pub(crate) fn has_expanded(&self) -> bool {
        !self.expanded.is_empty()
    }

    pub(crate) fn set_split(&mut self, split: bool, cx: &mut Context<Self>) {
        self.set_layout(DiffLayout::from_split(split), cx);
    }

    #[cfg(test)]
    pub(crate) fn scope_for_test(&self) -> String {
        format!("git-scope-{:?}", self.mode)
    }

    /// Files, added lines, and deleted lines of what the review shows.
    pub(crate) fn change_summary(&self) -> (usize, usize, usize) {
        self.active_snapshot().map_or((0, 0, 0), |snapshot| {
            (
                snapshot.changes.len(),
                snapshot.additions,
                snapshot.deletions,
            )
        })
    }

    /// Line comments waiting to be sent to an agent.
    pub(crate) fn comment_count(&self) -> usize {
        self.notes.comments.len()
    }

    #[cfg(test)]
    pub(crate) fn viewed_marks(&self) -> HashMap<String, FileViewed> {
        self.viewed.clone().unwrap_or_default()
    }

    #[cfg(test)]
    pub(crate) fn remote_thread_ids(&self) -> Vec<String> {
        self.remote_threads
            .iter()
            .map(|thread| thread.id.clone())
            .collect()
    }

    /// Saved review comments, in file and line order. An open draft is not
    /// one until [`DiffView::save_draft`] keeps it.
    pub(crate) fn review_comments(&self) -> &[ReviewComment] {
        &self.notes.comments
    }

    /// Keep the draft being written as a comment, as Enter would.
    pub(crate) fn save_draft(&mut self, cx: &mut Context<Self>) {
        if self.notes.draft.is_some() {
            self.commit_draft();
            cx.notify();
        }
    }

    /// Drop comments that were published elsewhere.
    pub(crate) fn remove_comments(&mut self, ids: &[u64], cx: &mut Context<Self>) {
        self.notes
            .comments
            .retain(|comment| !ids.contains(&comment.id));
        cx.notify();
    }

    /// Expand a file and scroll its header to the top.
    pub(crate) fn reveal_path(&mut self, path: &str, cx: &mut Context<Self>) {
        self.file_preview = None;
        self.selected_review_path = Some(path.to_owned());
        self.pending_reveal = Some(path.to_owned());
        self.expand_path(path.to_owned(), cx);
        cx.notify();
    }

    /// The file whose rows are at the top of the review.
    pub(crate) fn current_path(&self) -> Option<String> {
        let top = self.list_state.logical_scroll_top();
        self.rows
            .get(top.item_ix)
            .and_then(|row| row.file())
            .and_then(|file| self.row_files.get(file))
            .map(|change| change.path.clone())
            .or_else(|| self.selected_review_path.clone())
    }

    /// Move to the next (`1`) or previous (`-1`) file.
    pub(crate) fn step_file(&mut self, delta: isize, cx: &mut Context<Self>) {
        let paths: Vec<String> = self
            .ordered_file_refs()
            .map(|change| change.path.clone())
            .collect();
        if paths.is_empty() {
            return;
        }
        let current = self
            .current_path()
            .and_then(|path| paths.iter().position(|candidate| *candidate == path));
        let next = match current {
            Some(index) => index.saturating_add_signed(delta).min(paths.len() - 1),
            None => 0,
        };
        let path = paths[next].clone();
        self.reveal_path(&path, cx);
    }

    /// Check or clear the "Viewed" mark. A viewed file folds away.
    pub(crate) fn toggle_viewed(&mut self, path: &str, cx: &mut Context<Self>) {
        let Some(viewed) = self.viewed.as_mut() else {
            return;
        };
        let now = viewed.get(path) != Some(&FileViewed::Viewed);
        viewed.insert(path.to_owned(), now.into());
        if now && self.expanded.contains(path) {
            self.toggle_path(path.to_owned(), cx);
        }
        cx.emit(DiffViewEvent::ToggleViewed {
            path: path.to_owned(),
            viewed: now,
        });
        cx.notify();
    }

    /// Open one saved commit in this review, for pages that list commits.
    pub(crate) fn show_commit(&mut self, commit: GitCommit, cx: &mut Context<Self>) {
        if self.mode != GitPanelMode::History {
            self.set_mode(GitPanelMode::History, cx);
        }
        self.return_to_scope = None;
        self.select_commit(commit, cx);
    }

    /// Repo root + relative path → status, for coloring the Files tree (Zed-style).
    pub fn status_index(
        &self,
    ) -> (
        Option<PathBuf>,
        Arc<crate::ui::workspace_view::FileStatusIndex>,
    ) {
        let snapshot = self.worktree().1;
        let index = self.status_index.get_or_init(|| {
            Arc::new(
                snapshot
                    .map(crate::ui::workspace_view::FileStatusIndex::new)
                    .unwrap_or_default(),
            )
        });
        (snapshot.map(|s| s.root.clone()), index.clone())
    }

    pub fn review_expanded(&self) -> bool {
        self.review_expanded
    }

    /// The review hides the terminal; otherwise the two share the center.
    pub fn review_focused(&self) -> bool {
        self.review_expanded && self.review_focused
    }

    pub fn review_is_commit(&self) -> bool {
        self.mode == GitPanelMode::History && self.selected_commit.is_some()
    }

    pub fn review_title(&self) -> String {
        if let Some((path, _)) = &self.file_preview {
            return path
                .file_name()
                .unwrap_or(path.as_os_str())
                .to_string_lossy()
                .into_owned();
        }
        self.selected_commit
            .as_ref()
            .filter(|_| self.mode == GitPanelMode::History)
            .map(|commit| commit.subject.clone())
            .unwrap_or_else(|| self.mode.label().to_owned())
    }

    pub fn focus_review(&self, window: &mut Window) {
        self.focus_handle.focus(window);
    }

    pub(crate) fn review_icon(&self) -> &'static str {
        if self.file_preview.is_some() {
            "file-icons/file.svg"
        } else if self.review_is_commit() {
            "chrome-icons/git-commit.svg"
        } else {
            "chrome-icons/diff-unified.svg"
        }
    }

    pub(crate) fn preview_path(&self) -> Option<&std::path::Path> {
        self.file_preview.as_ref().map(|(path, _)| path.as_path())
    }

    pub(crate) fn open_file_preview(
        &mut self,
        path: PathBuf,
        port: Arc<dyn FileSystemPort>,
        cx: &mut Context<Self>,
    ) {
        let file = cx.new(|cx| {
            FileView::new(
                self.context_root.clone(),
                path.clone(),
                port,
                self.font_size,
                cx,
            )
        });
        self.file_preview = Some((path, file));
        self.set_review_expanded(true, cx);
        cx.emit(DiffViewEvent::ReviewOpened);
        cx.notify();
    }

    pub(crate) fn review_has_focus(&self, window: &Window, cx: &gpui::App) -> bool {
        self.focus_handle.contains_focused(window, cx)
    }

    fn open_review_path(&mut self, path: String, window: &mut Window, cx: &mut Context<Self>) {
        self.file_preview = None;
        self.selected_review_path = Some(path.clone());
        self.pending_reveal = Some(path.clone());
        self.expand_path(path, cx);
        self.set_review_expanded(true, cx);
        self.focus_handle.focus(window);
        cx.emit(DiffViewEvent::ReviewOpened);
        cx.emit(DiffViewEvent::Changed);
        cx.notify();
    }

    pub fn set_review_expanded(&mut self, expanded: bool, cx: &mut Context<Self>) {
        if self.review_expanded == expanded {
            return;
        }
        self.review_expanded = expanded;
        if expanded {
            cx.emit(DiffViewEvent::ReviewOpened);
        } else {
            self.review_focused = true;
            self.file_preview = None;
            if let Some(scope) = self.return_to_scope.take() {
                self.set_mode(scope, cx);
            }
        }
        cx.emit(DiffViewEvent::Changed);
        cx.notify();
    }

    pub(crate) fn worktree(&self) -> (&std::path::Path, Option<&GitRepositorySnapshot>) {
        let snapshot = self
            .snapshot
            .as_ref()
            .filter(|_| self.snapshot_error.is_none());
        (&self.context_root, snapshot)
    }

    fn visible_error(&self) -> Option<SharedString> {
        let mode_error = match self.mode {
            GitPanelMode::Branch => self.branch_error.as_ref(),
            GitPanelMode::LatestTurn | GitPanelMode::ChatTurn => self.turn_error.as_ref(),
            GitPanelMode::History => self.commit_error.as_ref(),
            GitPanelMode::Worktree => None,
        };
        mode_error
            .or(self.snapshot_error.as_ref())
            .or(self.error.as_ref())
            .cloned()
    }

    /// Visibility of Changes itself. Files and the footer only need the worktree.
    pub fn set_panel_visible(&mut self, visible: bool, cx: &mut Context<Self>) {
        if self.panel_visible == visible {
            return;
        }
        self.panel_visible = visible;
        if visible {
            self.refresh_visible_sources(false, cx);
        }
    }

    /// Open a changed file in the Diff panel (if it has git status).
    pub fn select_path_if_changed(&mut self, relative_path: &str, cx: &mut Context<Self>) -> bool {
        let relative_path = relative_path.replace('\\', "/");
        let exists = self
            .snapshot
            .as_ref()
            .is_some_and(|snapshot| snapshot.changes.iter().any(|c| c.path == relative_path));
        if !exists {
            return false;
        }
        self.file_preview = None;
        self.set_mode(GitPanelMode::Worktree, cx);
        self.selected_review_path = Some(relative_path.clone());
        self.pending_reveal = Some(relative_path.clone());
        self.expand_path(relative_path, cx);
        self.set_review_expanded(true, cx);
        cx.emit(DiffViewEvent::ReviewOpened);
        cx.notify();
        true
    }

    /// An agent in `cwd` started working: freeze the tree so the Latest turn
    /// scope can show exactly what this turn changes.
    fn status_color(status: GitFileStatus) -> Rgba {
        match status {
            GitFileStatus::Added | GitFileStatus::Untracked => colors().diff_added,
            GitFileStatus::Conflicted => colors().warning,
            GitFileStatus::Deleted => colors().diff_deleted,
            GitFileStatus::Renamed | GitFileStatus::Copied => colors().accent,
            GitFileStatus::Modified | GitFileStatus::TypeChanged => colors().warning,
        }
    }

    fn path_parts(path: &str) -> (String, String) {
        let path_buf = std::path::Path::new(path);
        let name = path_buf
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_owned());
        let parent = path_buf
            .parent()
            .map(|parent| parent.to_string_lossy().into_owned())
            .filter(|parent| !parent.is_empty() && parent != ".")
            .unwrap_or_default();
        (name, parent)
    }

    // -----------------------------------------------------------------------
    // Preferences and comments
    // -----------------------------------------------------------------------

    fn set_layout(&mut self, layout: DiffLayout, cx: &mut Context<Self>) {
        if self.layout == layout {
            return;
        }
        self.layout = layout;
        cx.emit(DiffViewEvent::PreferencesChanged {
            split: layout.is_split(),
            wrap: self.wrap,
        });
        cx.notify();
    }

    pub(crate) fn toggle_wrap(&mut self, cx: &mut Context<Self>) {
        self.wrap = !self.wrap;
        self.h_offset = 0.0;
        cx.emit(DiffViewEvent::PreferencesChanged {
            split: self.layout.is_split(),
            wrap: self.wrap,
        });
        cx.notify();
    }

    fn clear_review_comments(&mut self) {
        self.notes = ReviewNotes::default();
        self.review_delivery = None;
    }

    fn open_draft(
        &mut self,
        anchor: CommentAnchor,
        excerpt: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.commit_draft();
        self.notes.draft = Some(CommentDraft {
            anchor,
            excerpt,
            body: String::new(),
            restore: None,
        });
        self.focus_handle.focus(window);
        cx.notify();
    }

    /// Keep a non-empty draft as a comment; drop an empty one.
    fn commit_draft(&mut self) {
        let Some(draft) = self.notes.draft.take() else {
            return;
        };
        let body = draft.body.trim().to_owned();
        if body.is_empty() {
            if let Some(restore) = draft.restore {
                self.notes.insert(restore);
            }
            return;
        }
        let id = draft.restore.as_ref().map_or_else(
            || {
                self.notes.last_id += 1;
                self.notes.last_id
            },
            |comment| comment.id,
        );
        self.notes.insert(ReviewComment {
            id,
            anchor: draft.anchor,
            excerpt: draft.excerpt,
            body,
        });
    }

    fn cancel_draft(&mut self, cx: &mut Context<Self>) {
        if let Some(restore) = self.notes.draft.take().and_then(|draft| draft.restore) {
            self.notes.insert(restore);
        }
        cx.notify();
    }

    fn edit_comment(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_draft();
        let Some(index) = self
            .notes
            .comments
            .iter()
            .position(|comment| comment.id == id)
        else {
            return;
        };
        let comment = self.notes.comments.remove(index);
        self.notes.draft = Some(CommentDraft {
            anchor: comment.anchor.clone(),
            excerpt: comment.excerpt.clone(),
            body: comment.body.clone(),
            restore: Some(comment),
        });
        self.focus_handle.focus(window);
        cx.notify();
    }

    fn delete_comment(&mut self, id: u64, cx: &mut Context<Self>) {
        self.notes.comments.retain(|comment| comment.id != id);
        cx.notify();
    }

    pub(crate) fn send_review(&mut self, cx: &mut Context<Self>) {
        self.commit_draft();
        if self.notes.comments.is_empty() || self.review_delivery.is_some() {
            return;
        }
        let prompt = review_prompt(&self.notes.comments);
        let comment_ids = self
            .notes
            .comments
            .iter()
            .map(|comment| comment.id)
            .collect();
        let delivery_id = Uuid::new_v4();
        self.review_delivery = Some(PendingReviewDelivery {
            id: delivery_id,
            comment_ids,
        });
        cx.emit(DiffViewEvent::SendReview {
            prompt,
            delivery_id,
        });
        cx.notify();
    }

    /// A late acknowledgement belongs only to its original delivery. Changing
    /// repository or review scope invalidates it, even if a new send is pending.
    pub fn resolve_review_delivery(
        &mut self,
        delivery_id: Uuid,
        accepted: bool,
        cx: &mut Context<Self>,
    ) {
        if self
            .review_delivery
            .as_ref()
            .is_none_or(|delivery| delivery.id != delivery_id)
        {
            return;
        }
        let delivery = self.review_delivery.take().expect("delivery checked above");
        if accepted {
            self.notes
                .comments
                .retain(|comment| !delivery.comment_ids.contains(&comment.id));
        }
        cx.notify();
    }

    fn on_key_down(&mut self, event: &gpui::KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        if self.file_preview.is_some() {
            if matches!(key, "escape" | "esc") {
                self.set_review_expanded(false, cx);
                cx.emit(DiffViewEvent::ReturnToTerminal);
                cx.stop_propagation();
            }
            return;
        }
        let modifiers = &event.keystroke.modifiers;
        let Some(draft) = self.notes.draft.as_mut() else {
            if self.external.is_none()
                && !self.embedded
                && self.review_expanded
                && matches!(key, "escape" | "esc")
            {
                self.set_review_expanded(false, cx);
                cx.emit(DiffViewEvent::ReturnToTerminal);
                cx.stop_propagation();
            }
            return;
        };
        match key {
            "escape" | "esc" => self.cancel_draft(cx),
            "enter" | "return" if modifiers.shift || modifiers.alt => {
                draft.body.push('\n');
                cx.notify();
            }
            "enter" | "return" => {
                self.commit_draft();
                cx.notify();
            }
            "backspace" => {
                if modifiers.platform {
                    draft.body.clear();
                } else if modifiers.alt {
                    delete_last_word(&mut draft.body);
                } else {
                    draft.body.pop();
                }
                cx.notify();
            }
            "v" if modifiers.platform => {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    draft.body.push_str(&text.replace("\r\n", "\n"));
                    cx.notify();
                }
            }
            _ if !modifiers.platform && !modifiers.control => {
                if let Some(text) = event.keystroke.key_char.as_ref() {
                    draft.body.push_str(text);
                    cx.notify();
                }
            }
            // Let app shortcuts (⌘W, ⌘1…) through.
            _ => return,
        }
        cx.stop_propagation();
    }

    // -----------------------------------------------------------------------
    // Row model
    // -----------------------------------------------------------------------
}

impl Render for DiffView {
    /// The central review. The Changes sidebar is rendered by
    /// [`DiffFileIndexView`] through [`DiffView::changes_panel`].
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some((_, file)) = &self.file_preview {
            return div()
                .id("document-preview")
                .track_focus(&self.focus_handle)
                .on_key_down(cx.listener(Self::on_key_down))
                .size_full()
                .overflow_hidden()
                .child(file.clone())
                .into_any_element();
        }
        let error = self.visible_error();
        let empty_message = self.empty_message().or_else(|| {
            (self.mode == GitPanelMode::History && self.selected_commit.is_none())
                .then_some("Select a commit to browse its changes.")
        });
        div()
            .id("git-review")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key_down))
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .overflow_hidden()
            // WorkspaceView owns the tab / draggable pane header.
            .when_some(error, |view, error| {
                view.child(
                    div()
                        .flex_none()
                        .px_3()
                        .py_2()
                        .bg(colors().diff_deleted_bg)
                        .border_b_1()
                        .border_color(colors().danger)
                        .text_size(px(11.0))
                        .line_height(px(16.0))
                        .text_color(colors().danger)
                        .child(error),
                )
            })
            .map(|view| match empty_message {
                Some(text) => view.child(self.message(text)),
                None => {
                    let view = if self.host_toolbar {
                        view
                    } else {
                        view.child(self.review_toolbar(cx))
                    };
                    view.child(self.review_list(window, cx))
                }
            })
            .into_any_element()
    }
}

fn elapsed_label(elapsed: Duration) -> String {
    let minutes = elapsed.as_secs() / 60;
    match minutes {
        0 => "started just now".to_owned(),
        1..=59 => format!("started {minutes} min ago"),
        _ => format!("started {} h ago", minutes / 60),
    }
}

fn git_status_badge(status: GitFileStatus) -> &'static str {
    match status {
        GitFileStatus::Added => "A",
        GitFileStatus::Modified => "M",
        GitFileStatus::Deleted => "D",
        GitFileStatus::Renamed => "R",
        GitFileStatus::Copied => "C",
        GitFileStatus::TypeChanged => "T",
        GitFileStatus::Untracked => "?",
        GitFileStatus::Conflicted => "U",
    }
}

#[cfg(test)]
mod tests;
