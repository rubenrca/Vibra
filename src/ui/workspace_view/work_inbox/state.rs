use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use gpui::Task;
use uuid::Uuid;

use crate::domain::work_items::{
    FileViewed, PrAction, ReviewVerdict, WorkCheck, WorkCommits, WorkDetail, WorkDiff, WorkFilter,
    WorkItem,
};
use crate::infrastructure::work_items::{WorkItemsPage, WorkQuery};
use crate::ports::git::{GitHistory, GitRepositoryRefs};
use crate::ui::git_graph::GitGraphRow;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum InboxMenu {
    Filters,
    Projects,
    Agents,
    PrActions,
    /// Local Git actions on the pull request's branch.
    Branch,
    /// The GitHub review being written.
    Review,
    /// The pending pull request action.
    Confirm,
    /// The project whose history is shown.
    HistoryProjects,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum DetailTab {
    #[default]
    Summary,
    Code,
    Commits,
    Checks,
}

impl DetailTab {
    pub(super) const ALL: [Self; 4] = [Self::Summary, Self::Code, Self::Commits, Self::Checks];

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Summary => "Conversation",
            Self::Code => "Files",
            Self::Commits => "Commits",
            Self::Checks => "Checks",
        }
    }
}

/// Which changes the Code tab reviews.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum CodeScope {
    #[default]
    All,
    /// Only what changed since the head the user last reviewed.
    SinceReview,
}

/// A GitHub review being written in the Code tab.
#[derive(Default)]
pub(super) struct ReviewDraft {
    pub(super) open: bool,
    pub(super) verdict: ReviewVerdict,
    pub(super) body: String,
    pub(super) editing: bool,
    pub(super) busy: bool,
    pub(super) error: Option<String>,
    pub(super) _task: Option<Task<()>>,
}

/// Branches and worktrees of one local repository, refreshed in the background.
#[derive(Default)]
pub(super) struct LocalRepo {
    pub(super) refs: Option<Arc<GitRepositoryRefs>>,
    pub(super) error: Option<String>,
    pub(super) loading: bool,
    pub(super) fetched: Option<Instant>,
    pub(super) generation: u64,
    pub(super) _task: Option<Task<()>>,
}

/// One local Git operation at a time, labelled for the button that started it.
pub(super) struct LocalJob {
    /// Task URL or repository row that owns the feedback.
    pub(super) key: String,
    pub(super) label: &'static str,
    pub(super) _task: Task<()>,
}

/// One repository's commits and their graph lanes.
pub(super) struct HistoryLog {
    pub(super) root: PathBuf,
    pub(super) current_only: bool,
    pub(super) history: GitHistory,
    pub(super) graph: Vec<GitGraphRow>,
}

/// The History tab: one project's commit graph, or the commit opened in its
/// place.
#[derive(Default)]
pub(super) struct HistoryState {
    /// The user's pick; the active project otherwise.
    pub(super) project: Option<Uuid>,
    /// Only the checked-out branch instead of every branch.
    pub(super) current_only: bool,
    pub(super) log: LoadState<HistoryLog>,
    pub(super) fetched: Option<Instant>,
    /// SHA of the commit whose changes are open.
    pub(super) selected: Option<String>,
    /// SHA of the row the graph marks: the one J/K reached or last opened.
    pub(super) cursor: Option<String>,
    pub(super) review: Option<gpui::Entity<crate::ui::diff_view::DiffView>>,
    pub(super) index: Option<gpui::Entity<crate::ui::diff_view::DiffFileIndexView>>,
    pub(super) _review_subscription: Option<gpui::Subscription>,
    pub(super) scroll: gpui::UniformListScrollHandle,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum CodeMode {
    #[default]
    Hunks,
    FullFile,
}

pub(super) struct LoadState<T> {
    pub(super) data: Option<T>,
    pub(super) error: Option<String>,
    pub(super) loading: bool,
    revision: u64,
    pub(super) _task: Option<Task<()>>,
}

impl<T> Default for LoadState<T> {
    fn default() -> Self {
        Self {
            data: None,
            error: None,
            loading: false,
            revision: 0,
            _task: None,
        }
    }
}

impl<T> LoadState<T> {
    pub(super) fn begin(&mut self) -> u64 {
        self.loading = true;
        self.revision = self.revision.wrapping_add(1);
        self.revision
    }

    pub(super) fn invalidate(&mut self) {
        self.data = None;
        self.error = None;
        self.loading = false;
        self.revision = self.revision.wrapping_add(1);
        self._task = None;
    }

    pub(super) fn apply(&mut self, revision: u64, result: anyhow::Result<T>) -> bool {
        if revision != self.revision {
            return false;
        }
        self.loading = false;
        match result {
            Ok(data) => {
                self.data = Some(data);
                self.error = None;
            }
            Err(error) => self.error = Some(format!("{error:#}")),
        }
        true
    }
}

#[derive(Default)]
pub(super) struct ItemState {
    pub(super) updated_at: u64,
    pub(super) check_logs: HashMap<String, LoadState<String>>,
    pub(super) expanded_checks: HashSet<String>,
    pub(super) summary: LoadState<WorkDetail>,
    pub(super) diff: LoadState<WorkDiff>,
    pub(super) checks: LoadState<Vec<WorkCheck>>,
    pub(super) review: Option<gpui::Entity<crate::ui::diff_view::DiffView>>,
    pub(super) _review_subscription: Option<gpui::Subscription>,
    pub(super) code_mode: CodeMode,
    pub(super) checks_attention_only: bool,
    pub(super) draft: String,
    pub(super) reply: Option<(String, String)>,
    pub(super) posting: bool,
    pub(super) post_error: Option<String>,
    pub(super) mutation_busy: bool,
    pub(super) mutation_error: Option<String>,
    pub(super) _post_task: Option<Task<()>>,
    pub(super) _mutation_task: Option<Task<()>>,
    pub(super) commits: LoadState<WorkCommits>,
    pub(super) selected_commit: Option<String>,
    pub(super) commit_diff: LoadState<WorkDiff>,
    pub(super) commit_notes: HashMap<String, crate::ui::diff_view::ReviewNotes>,
    pub(super) commit_review: Option<gpui::Entity<crate::ui::diff_view::DiffView>>,
    pub(super) _commit_review_subscription: Option<gpui::Subscription>,
    pub(super) code_scope: CodeScope,
    /// Both ends of the comparison matter when the PR receives a new push.
    pub(super) since: LoadState<WorkDiff>,
    pub(super) since_range: String,
    /// Head the Code tab showed before the current one, during this session.
    pub(super) previous_head: String,
    pub(super) since_review: Option<gpui::Entity<crate::ui::diff_view::DiffView>>,
    pub(super) _since_review_subscription: Option<gpui::Subscription>,
    /// The last requested value while a write is in flight for this file.
    pub(super) viewed_pending: HashMap<String, bool>,
    pub(super) viewed_error: Option<String>,
    // A summary requested before a successful write can still return the old mark.
    viewed_during_refresh: HashMap<String, (Option<String>, FileViewed)>,
    pub(super) review_draft: ReviewDraft,
}

impl ItemState {
    /// Preserve comments on their own commit without retaining the review's patches.
    pub(super) fn select_commit(&mut self, oid: Option<&str>, cx: &mut gpui::App) {
        if self.selected_commit.as_deref() == oid {
            return;
        }
        self.commit_diff.invalidate();
        self._commit_review_subscription = None;
        if let (Some(key), Some(view)) = (self.selected_commit.take(), self.commit_review.take())
            && view.read(cx).notes.has_work()
        {
            let notes = view.update(cx, |view, _| std::mem::take(&mut view.notes));
            self.commit_notes.insert(key, notes);
        }
        self.selected_commit = oid.map(str::to_owned);
    }

    pub(super) fn pull_reviews(
        &self,
    ) -> impl Iterator<Item = &gpui::Entity<crate::ui::diff_view::DiffView>> {
        self.review.iter().chain(&self.since_review)
    }

    pub(super) fn comment_count(&self, cx: &gpui::App) -> usize {
        self.pull_reviews()
            .map(|view| view.read(cx).comment_count())
            .sum()
    }

    pub(super) fn viewed_mark(&self, path: &str) -> Option<FileViewed> {
        self.viewed_pending
            .get(path)
            .copied()
            .map(FileViewed::from)
            .or_else(|| self.summary.data.as_ref()?.viewed.get(path).copied())
    }

    /// Compare with the latest review, or the head seen earlier this session.
    pub(super) fn since_base(&self) -> Option<&str> {
        let detail = self.summary.data.as_ref()?;
        [
            detail.viewer_review_oid.as_str(),
            self.previous_head.as_str(),
        ]
        .into_iter()
        .find(|oid| !oid.is_empty() && *oid != detail.head_oid)
    }

    pub(super) fn head_oid(&self) -> Option<&str> {
        self.summary
            .data
            .as_ref()
            .map(|detail| detail.head_oid.as_str())
    }

    pub(super) fn invalidate_summary(&mut self) {
        self.summary.invalidate();
        self.viewed_during_refresh.clear();
    }

    /// One writer per file. Remember each confirmed value for rollback,
    /// then send the newest intent only if it differs from the completed one.
    pub(super) fn finish_viewed(
        &mut self,
        path: &str,
        sent: bool,
        head: Option<String>,
        result: anyhow::Result<()>,
    ) -> Option<bool> {
        let desired = *self.viewed_pending.get(path)?;
        if result.is_ok()
            && head
                .as_deref()
                .zip(self.head_oid())
                .is_none_or(|(sent, current)| sent == current)
        {
            let mark = FileViewed::from(sent);
            if let Some(detail) = &mut self.summary.data {
                detail.viewed.insert(path.to_owned(), mark);
            }
            if self.summary.loading {
                self.viewed_during_refresh
                    .insert(path.to_owned(), (head, mark));
            }
        }
        if sent != desired {
            return Some(desired);
        }
        self.viewed_pending.remove(path);
        if let Err(error) = result {
            self.viewed_error = Some(format!("{error:#}"));
        }
        None
    }

    pub(super) fn merge_viewed_marks(&mut self) {
        for (path, (head, mark)) in self.viewed_during_refresh.drain() {
            if let Some(detail) = &mut self.summary.data
                && head.is_none_or(|oid| oid == detail.head_oid)
            {
                detail.viewed.insert(path, mark);
            }
        }
    }

    pub(super) fn has_local_work(&self, cx: &gpui::App) -> bool {
        self.posting
            || self.mutation_busy
            || self.review_draft.busy
            || !self.viewed_pending.is_empty()
            || !self.commit_notes.is_empty()
            || !self.draft.is_empty()
            || !self.review_draft.body.is_empty()
            || self
                .pull_reviews()
                .chain(&self.commit_review)
                .any(|review| review.read(cx).notes.has_work())
    }
}

#[derive(Clone)]
pub(super) struct PrConfirmation {
    pub(super) url: String,
    pub(super) action: PrAction,
    pub(super) head_oid: String,
    pub(super) head_ref_id: String,
}

#[derive(Default)]
pub(super) struct SourceFeed {
    pub(super) items: Vec<WorkItem>,
    pub(super) connected: Option<bool>,
    pub(super) error: Option<String>,
    pub(super) loading: bool,
    pub(super) truncated: bool,
    pub(super) fetched: Option<Instant>,
    pub(super) query: Option<WorkQuery>,
    pub(super) generation: u64,
    pub(super) _task: Option<Task<()>>,
}

impl SourceFeed {
    pub(super) fn item(&self, url: &str) -> Option<&WorkItem> {
        self.items.iter().find(|item| item.url == url)
    }

    pub(super) fn restore(&mut self, generation: u64, page: WorkItemsPage) -> bool {
        if generation != self.generation || self.fetched.is_some() {
            return false;
        }
        self.apply_page(page);
        // A disk snapshot is usable immediately but still needs a live refresh.
        // Keep loading set and do not start the refresh cooldown yet.
        true
    }

    pub(super) fn accept(
        &mut self,
        generation: u64,
        result: anyhow::Result<WorkItemsPage>,
    ) -> bool {
        if generation != self.generation {
            return false;
        }
        self.apply(result);
        true
    }

    pub(super) fn apply(&mut self, result: anyhow::Result<WorkItemsPage>) {
        self.loading = false;
        self.fetched = Some(Instant::now());
        match result {
            Ok(page) => self.apply_page(page),
            Err(error) => {
                self.connected = None;
                self.error = Some(format!("{error:#}"));
            }
        }
    }

    pub(super) fn apply_page(&mut self, mut page: WorkItemsPage) {
        page.items.extend(
            self.items
                .iter()
                .filter(|item| {
                    page.failed_scopes.iter().any(|(repo, kind)| {
                        item.repository.eq_ignore_ascii_case(repo) && item.kind == *kind
                    })
                })
                .cloned(),
        );
        self.items = page.items;
        self.items
            .sort_by_key(|item| std::cmp::Reverse(item.updated_at));
        self.connected = Some(page.connected);
        self.truncated = page.truncated;
        self.error = page.warning;
    }
}

#[derive(Default)]
pub(crate) struct WorkInbox {
    pub(super) github: SourceFeed,
    pub(super) filter: WorkFilter,
    /// A narrow center presents either the list or its selected item.
    pub(super) detail_open: bool,
    /// PRs open in reading mode. Publishing and local actions require an
    /// explicit request from the item's overflow button.
    pub(super) show_item_actions: bool,
    pub(super) search_editing: bool,
    pub(super) selected: Option<String>,
    /// The task each list tab showed last, to return to it.
    pub(super) tab_selection: HashMap<crate::domain::work_items::WorkKind, String>,
    pub(super) target_project: Option<Uuid>,
    pub(super) agent: usize,
    pub(super) action_error: Option<String>,
    pub(super) menu: Option<InboxMenu>,
    pub(super) menu_position: (f32, f32),
    pub(super) detail_tab: DetailTab,
    pub(super) details: HashMap<String, ItemState>,
    pub(super) epoch: u64,
    pub(super) discussion_open: bool,
    pub(super) discussion_panes: HashMap<String, Uuid>,
    pub(super) composer_open: bool,
    pub(super) composer_note: String,
    pub(super) composer_editing: bool,
    pub(super) comment_editing: bool,
    pub(super) confirmation: Option<PrConfirmation>,
    /// Project root → its branches and worktrees.
    pub(super) repos: HashMap<PathBuf, LocalRepo>,
    pub(super) local_job: Option<LocalJob>,
    /// Feedback of the last local operation: owner key, text, failed.
    pub(super) local_feedback: Option<(String, String, bool)>,
    /// Head each pull request showed when its Code tab last opened.
    pub(super) seen_heads: HashMap<String, String>,
    pub(super) history: HistoryState,
    pub(super) collapsed_groups: HashSet<crate::domain::work_items::WorkRelation>,
    pub(super) list_scroll: gpui::ScrollHandle,
    pub(super) _poll_task: Option<Task<()>>,
}

impl WorkInbox {
    pub(in crate::ui::workspace_view) fn forget_closed_discussion_panes(
        &mut self,
        live_ids: &HashSet<Uuid>,
    ) {
        self.discussion_panes
            .retain(|_, pane| live_ids.contains(pane));
    }
}

pub(super) const AGENTS: [(&str, &str); 3] = [
    ("Claude", "claude"),
    ("Codex", "codex"),
    ("Gemini", "gemini"),
];
