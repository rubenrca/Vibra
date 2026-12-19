//! Repository generations, asynchronous loads, and diff document caching.

use super::external;
use super::{
    CachedDiffDocument, DiffSource, DiffView, DiffViewEvent, FOLD_DURATION, FileFold, GitPanelMode,
    HISTORY_PAGE, MAX_EXPANDED_DIFFS, PendingDiffLoad, TurnBaseline, TurnEnd,
};
use crate::domain::chat::{ChatChanges, ChatFileChange};
use crate::ports::git::{GitCommit, GitDiffRow, GitDiffRowKind, GitRepositorySnapshot};
use crate::ui::diff_document::DiffDocument;
use crate::ui::git_graph::assign_commit_lanes;
use crate::ui::theme::{colors, surface_tint};
use crate::ui::workspace_view::sidebar_tooltip;
use gpui::{Context, IntoElement, ListOffset, Task, div, prelude::*, px};
use std::collections::HashMap;
use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

impl DiffView {
    fn spawn_query<T, Check, Apply>(
        &mut self,
        cx: &mut Context<Self>,
        request_id: u64,
        still_current: Check,
        work: impl Future<Output = T> + Send + 'static,
        apply: Apply,
    ) -> Task<()>
    where
        T: Send + 'static,
        Check: Fn(&Self) -> u64 + 'static,
        Apply: FnOnce(&mut Self, T, &mut Context<Self>) + 'static,
    {
        let task = cx.background_spawn(work);
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if still_current(this) != request_id {
                    return;
                }
                apply(this, result, cx);
            });
        })
    }

    /// Start and finish captures are serialized per turn, even when a short
    /// command exits before the first capture finishes. Only chats wait for
    /// the baseline. A closed ready channel means the user stopped before launch.
    pub fn mark_turn_started(
        &mut self,
        pane: uuid::Uuid,
        cwd: PathBuf,
        agent: String,
        ready: Option<async_channel::Sender<()>>,
        cx: &mut Context<Self>,
    ) -> async_channel::Receiver<ChatChanges> {
        let (summary, summary_rx) = async_channel::bounded(1);
        let (stop, stopped) = async_channel::bounded(1);
        self.turn_stops.insert(pane, stop);
        let port = self.git_port.clone();
        let started = Instant::now();
        let task = cx.background_spawn(async move {
            let capture = port.capture_worktree(&cwd);
            if let Some(ready) = ready
                && ready.try_send(()).is_err()
            {
                return Ok(None);
            }
            capture
        });
        let port = self.git_port.clone();
        cx.spawn(async move |this, cx| {
            let Ok(Some(capture)) = task.await else {
                return;
            };
            let root = capture.root;
            let recorded = this.update(cx, |this, cx| {
                if this
                    .turn_baselines
                    .get(&root)
                    .is_some_and(|turn| turn.started > started)
                {
                    return false;
                }
                this.turn_baselines.insert(
                    root.clone(),
                    TurnBaseline {
                        tree: capture.tree.clone(),
                        end: TurnEnd::Live,
                        started,
                        agent,
                    },
                );
                this.turn_updated(&root, cx);
                true
            });
            if !matches!(recorded, Ok(true)) && summary.is_closed() {
                return;
            }
            // Dropping the sender also closes a superseded pane's turn.
            let _ = stopped.recv().await;
            let directory = root.clone();
            let result = cx
                .background_spawn(async move {
                    let result = port.capture_worktree(&directory);
                    // Chat keeps a comparison for each response, even if a
                    // newer turn now owns the repository-wide Last turn.
                    if !summary.is_closed()
                        && let Ok(Some(end)) = &result
                        && end.root == directory
                        && end.tree != capture.tree
                        && let Ok(diff) = port.tree_changes(&directory, &capture.tree, &end.tree)
                    {
                        let snapshot = diff.snapshot;
                        if !snapshot.changes.is_empty() {
                            let _ = summary.try_send(ChatChanges {
                                base: diff.base_revision,
                                head: diff.revision,
                                files: snapshot.changes.len(),
                                additions: snapshot.additions,
                                deletions: snapshot.deletions,
                                preview: snapshot
                                    .changes
                                    .into_iter()
                                    .take(6)
                                    .map(|file| ChatFileChange {
                                        path: file.path,
                                        additions: file.additions.unwrap_or(0),
                                        deletions: file.deletions.unwrap_or(0),
                                    })
                                    .collect(),
                            });
                        }
                    }
                    result
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let Some(turn) = this.turn_baselines.get_mut(&root) else {
                    return;
                };
                if turn.started != started {
                    return;
                }
                turn.end = match result {
                    Ok(Some(end)) if end.root == root => TurnEnd::Frozen(end.tree),
                    _ => TurnEnd::Unavailable,
                };
                this.turn_updated(&root, cx);
            });
        })
        .detach();
        summary_rx
    }

    pub fn mark_turn_finished(&mut self, pane: uuid::Uuid) {
        self.turn_stops.remove(&pane);
    }

    fn turn_updated(&mut self, root: &std::path::Path, cx: &mut Context<Self>) {
        if self.mode != GitPanelMode::LatestTurn
            || self.snapshot.as_ref().is_none_or(|s| s.root != root)
        {
            return;
        }
        // A live comparison might still be in flight. It cannot supersede
        // the final snapshot, nor can a previous turn populate a newer one.
        self.turn_request_id = self.turn_request_id.wrapping_add(1);
        self._turn_task = None;
        self.turn_refreshing = false;
        self.refresh_turn(true, cx);
        cx.notify();
    }

    pub fn set_root(&mut self, root: PathBuf, cx: &mut Context<Self>) {
        if self.context_root == root {
            return;
        }
        self.set_review_expanded(false, cx);
        self.clear_commit();
        self.clear_turn();
        self.forget_scroll();
        self.changes.reset_project();
        self.context_root = root;
        self.selected_review_path = None;
        self.clear_review_comments();
        // A hidden panel can stay hidden indefinitely. Drop the previous
        // repository immediately so file selection and status colors never
        // use another project's snapshot while the new one is loading.
        self.snapshot = None;
        self.status_index.take();
        self.selected_base = None;
        self.selected_head = None;
        self.branches.clear();
        self.branch_picker = None;
        self.branch_error = None;
        self.snapshot_request_id = self.snapshot_request_id.wrapping_add(1);
        self.branch_request_id = self.branch_request_id.wrapping_add(1);
        self.history_request_id = self.history_request_id.wrapping_add(1);
        self.diff_request_id = self.diff_request_id.wrapping_add(1);
        self.refreshing = false;
        self.refresh_pending = false;
        self.snapshot_settled = false;
        self.snapshot_error = None;
        self.branch_refreshing = false;
        self.history_refreshing = false;
        self.branch_changes = None;
        self.history = None;
        self.history_graph = Arc::new(Vec::new());
        self.error = None;
        self.h_offset = 0.0;
        cx.emit(DiffViewEvent::Changed);
        cx.notify();
        self.refresh_visible_sources(true, cx);
    }

    pub fn refresh_now(&mut self, cx: &mut Context<Self>) {
        self.refresh_pending = self.refreshing;
        self.refresh_visible_sources(true, cx);
    }

    pub(crate) fn poll(&mut self, cx: &mut Context<Self>) {
        self.refresh_visible_sources(false, cx);
    }

    /// Quiet refresh from workspace file events (no loading flash).
    pub fn refresh_from_fs_event(&mut self, reload_preview: bool, cx: &mut Context<Self>) {
        if reload_preview && let Some((_, file)) = &self.file_preview {
            file.update(cx, |file, cx| file.reload(cx));
        }
        // Replay one refresh if files changed while Git was scanning.
        self.refresh_pending = self.refreshing;
        self.poll(cx);
    }

    pub(super) fn refresh_visible_sources(&mut self, notify_loading: bool, cx: &mut Context<Self>) {
        if self.external.is_some() {
            return;
        }
        self.refresh(notify_loading, cx);
        if !self.panel_visible && !self.review_expanded {
            return;
        }
        if self.panel_visible
            && (self.mode != GitPanelMode::History || self.return_to_scope.is_some())
        {
            self.refresh_graph(notify_loading, cx);
        }
        match self.mode {
            GitPanelMode::Worktree => {}
            GitPanelMode::Branch => self.refresh_branch(notify_loading, cx),
            GitPanelMode::LatestTurn | GitPanelMode::ChatTurn => {
                self.refresh_turn(notify_loading, cx)
            }
            GitPanelMode::History => {
                if self.selected_commit.is_none() {
                    self.refresh_history(notify_loading, cx);
                } else if notify_loading {
                    self.refresh_commit(cx);
                }
            }
        }
    }

    pub(crate) fn show_branch_comparison(&mut self, cx: &mut Context<Self>) {
        self.return_to_scope = None;
        self.changes.graph_expanded = false;
        self.set_mode(GitPanelMode::Branch, cx);
    }

    pub(super) fn set_mode(&mut self, mode: GitPanelMode, cx: &mut Context<Self>) {
        if self.mode != mode {
            self.selected_review_path = None;
        }
        self.branch_picker = None;
        if self.mode == mode {
            if mode == GitPanelMode::History && self.selected_commit.is_some() {
                self.back_to_history(cx);
            }
            cx.notify();
            return;
        }
        self.clear_commit();
        self.clear_turn();
        self.forget_scroll();
        self.mode = mode;
        self.clear_review_comments();
        self.h_offset = 0.0;
        match mode {
            GitPanelMode::Worktree | GitPanelMode::ChatTurn => {}
            GitPanelMode::Branch => self.refresh_branch(true, cx),
            GitPanelMode::LatestTurn => self.refresh_turn(true, cx),
            GitPanelMode::History => self.refresh_history(true, cx),
        }
        cx.emit(DiffViewEvent::Changed);
        cx.notify();
    }

    fn refresh(&mut self, notify_loading: bool, cx: &mut Context<Self>) {
        if self.refreshing {
            return;
        }
        self.refreshing = true;
        if notify_loading {
            self.error = None;
            cx.notify();
        }
        self.snapshot_request_id = self.snapshot_request_id.wrapping_add(1);
        let request_id = self.snapshot_request_id;
        let root = self.context_root.clone();
        let port = self.git_port.clone();
        self._snapshot_task = Some(self.spawn_query(
            cx,
            request_id,
            |this| this.snapshot_request_id,
            async move { port.snapshot(&root) },
            |this, result, cx| {
                this.refreshing = false;
                let mut changed =
                    !this.snapshot_settled || this.snapshot_error.is_some() || this.error.is_some();
                this.snapshot_settled = true;
                match result {
                    Ok(Some(snapshot)) => {
                        changed |= this.apply_snapshot(snapshot, cx);
                    }
                    Ok(None) => {
                        changed |= this.snapshot.take().is_some();
                        this.snapshot_error = None;
                        this.status_index.take();
                        if this.mode == GitPanelMode::Worktree {
                            this.expanded.clear();
                            this.documents.clear();
                            this.pending_loads.clear();
                        }
                        this.error = None;
                    }
                    Err(error) => {
                        let error = gpui::SharedString::from(format!("Git: {error:#}"));
                        // Preserve open documents through a transient Git error,
                        // but don't publish stale status to the footer or Files.
                        changed = this.snapshot_error.as_ref() != Some(&error);
                        this.snapshot_error = Some(error);
                    }
                }
                if matches!(this.mode, GitPanelMode::LatestTurn | GitPanelMode::ChatTurn) && changed
                {
                    this.refresh_turn(false, cx);
                }
                if changed {
                    cx.emit(DiffViewEvent::Changed);
                    cx.notify();
                }
                if std::mem::take(&mut this.refresh_pending) {
                    this.poll(cx);
                }
            },
        ));
    }

    fn change_branch_selection(
        &mut self,
        is_base: bool,
        reference: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.clear_review_comments();
        if is_base {
            self.selected_base = reference;
        } else {
            self.selected_head = reference;
        }
        self.branch_picker = None;
        self.branch_request_id = self.branch_request_id.wrapping_add(1);
        self._branch_task = None;
        self.branch_refreshing = false;
        self.branch_changes = None;
        self.expanded.clear();
        self.documents.clear();
        self.pending_loads.clear();
        self.refresh_branch(true, cx);
    }

    pub(super) fn branch_controls(&self, cx: &mut Context<Self>) -> impl IntoElement {
        // Use two equal tracks even for long remote refs. The full reference is
        // still available on hover and in the picker.
        let default_label = |base| if base { "Auto base" } else { "Working tree" };
        div()
            .flex_none()
            .w_full()
            .px(px(12.0))
            .pt(px(2.0))
            .pb(px(10.0))
            .flex()
            .flex_col()
            .gap(px(6.0))
            .border_b_1()
            .border_color(colors().border_subtle)
            .child(div().flex().min_w(px(0.0)).gap(px(8.0)).children(
                [true, false].into_iter().map(|is_base| {
                    let (id, title, selected) = if is_base {
                        ("branch-base", "Base", &self.selected_base)
                    } else {
                        ("branch-head", "Compare", &self.selected_head)
                    };
                    let label = selected
                        .as_ref()
                        .map(|reference| {
                            self.branches
                                .iter()
                                .find(|branch| &branch.reference == reference)
                                .map(|branch| branch.name.as_str())
                                .unwrap_or(reference)
                        })
                        .unwrap_or(default_label(is_base));
                    let hint = match selected {
                        Some(reference) => format!("{title} · {reference}"),
                        None if is_base => "Use the common ancestor of both branches".into(),
                        None => "Include local changes on the current branch".into(),
                    };
                    let active = self.branch_picker == Some(is_base);
                    div()
                        .flex_1()
                        .flex_basis(px(0.0))
                        .min_w(px(0.0))
                        .flex()
                        .flex_col()
                        .gap(px(3.0))
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(colors().subtle)
                                .child(title),
                        )
                        .child(
                            div()
                                .id(id)
                                .debug_selector(move || id.into())
                                .w_full()
                                .h(px(26.0))
                                .px(px(7.0))
                                .rounded(px(crate::ui::theme::CONTROL_RADIUS))
                                .border_1()
                                .border_color(if active {
                                    colors().subtle
                                } else {
                                    colors().border_subtle
                                })
                                .bg(colors().elevated)
                                .flex()
                                .items_center()
                                .gap(px(4.0))
                                .text_size(px(11.5))
                                .text_color(colors().foreground)
                                .cursor_pointer()
                                .hover(|view| view.bg(colors().hover))
                                .tooltip(move |_, cx| sidebar_tooltip(hint.clone(), cx))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .truncate()
                                        .child(label.to_owned()),
                                )
                                .child(
                                    gpui::svg()
                                        .path("chrome-icons/chevron-down.svg")
                                        .size(px(11.0))
                                        .flex_none()
                                        .text_color(colors().muted),
                                )
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.branch_picker = (!active).then_some(is_base);
                                    cx.notify();
                                })),
                        )
                }),
            ))
            .when_some(self.branch_picker, |view, is_base| {
                let selected = if is_base {
                    &self.selected_base
                } else {
                    &self.selected_head
                };
                let options = std::iter::once((None, default_label(is_base), "")).chain(
                    self.branches.iter().map(|branch| {
                        (
                            Some(branch.reference.clone()),
                            branch.name.as_str(),
                            if branch.remote { "Remote" } else { "Local" },
                        )
                    }),
                );
                view.child(
                    div()
                        .id("branch-options")
                        .max_h(px(156.0))
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .children(
                            options
                                .enumerate()
                                .map(|(index, (reference, label, kind))| {
                                    let hint = reference.clone().unwrap_or_else(|| label.into());
                                    div()
                                        .id(("branch-option", index))
                                        .px_2()
                                        .h(px(26.0))
                                        .flex_none()
                                        .flex()
                                        .items_center()
                                        .gap(px(6.0))
                                        .rounded(px(crate::ui::theme::CONTROL_RADIUS))
                                        .when(*selected == reference, |row| {
                                            row.bg(colors().elevated)
                                        })
                                        .cursor_pointer()
                                        .text_size(px(11.5))
                                        .text_color(colors().foreground)
                                        .hover(|row| {
                                            row.bg(surface_tint(colors().hover, colors().panel))
                                        })
                                        .tooltip(move |_, cx| sidebar_tooltip(hint.clone(), cx))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w(px(0.0))
                                                .truncate()
                                                .child(label.to_owned()),
                                        )
                                        .child(
                                            div()
                                                .flex_none()
                                                .text_color(colors().subtle)
                                                .child(kind),
                                        )
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.change_branch_selection(
                                                is_base,
                                                reference.clone(),
                                                cx,
                                            );
                                        }))
                                }),
                        ),
                )
            })
    }

    fn refresh_branch(&mut self, notify_loading: bool, cx: &mut Context<Self>) {
        if self.branch_refreshing {
            return;
        }
        self.branch_refreshing = true;
        self.branch_error = None;
        if notify_loading {
            cx.notify();
        }
        self.branch_request_id = self.branch_request_id.wrapping_add(1);
        let request_id = self.branch_request_id;
        let root = self.context_root.clone();
        let port = self.git_port.clone();
        let base = self.selected_base.clone();
        let head = self.selected_head.clone();
        self._branch_task = Some(self.spawn_query(
            cx,
            request_id,
            |this| this.branch_request_id,
            async move {
                let branches = port.branches(&root);
                let changes = port.branch_changes(&root, base.as_deref(), head.as_deref());
                (branches, changes)
            },
            |this, (branches, result), cx| {
                this.branch_refreshing = false;
                if let Ok(branches) = branches {
                    this.branches = branches;
                }
                match result {
                    Ok(Some(changes)) => {
                        if this.mode == GitPanelMode::Branch {
                            let against = (!changes.base_revision.is_empty())
                                .then(|| changes.base_revision.clone());
                            this.reconcile_documents(
                                &changes.snapshot,
                                against.as_deref(),
                                changes.head_revision.as_deref(),
                            );
                        }
                        this.branch_changes = Some(changes);
                        if this.mode == GitPanelMode::Branch {
                            this.load_missing_expanded(cx);
                        }
                    }
                    Ok(None) => this.branch_changes = None,
                    Err(error) => {
                        this.branch_error = Some(format!("Git: {error:#}").into());
                        this.branch_changes = None;
                        if this.mode == GitPanelMode::Branch {
                            this.documents.clear();
                            this.pending_loads.clear();
                        }
                    }
                }
                cx.notify();
            },
        ));
    }

    pub(super) fn refresh_history(&mut self, notify_loading: bool, cx: &mut Context<Self>) {
        if self.history_refreshing {
            return;
        }
        self.history_refreshing = true;
        if notify_loading {
            cx.notify();
        }
        self.history_request_id = self.history_request_id.wrapping_add(1);
        let request_id = self.history_request_id;
        let root = self.context_root.clone();
        let port = self.git_port.clone();
        self._history_task = Some(self.spawn_query(
            cx,
            request_id,
            |this| this.history_request_id,
            async move { port.history(&root, HISTORY_PAGE) },
            |this, result, cx| {
                this.history_refreshing = false;
                match result {
                    Ok(Some(history)) => {
                        this.history_graph = Arc::new(assign_commit_lanes(&history.commits));
                        this.history = Some(Arc::new(history));
                    }
                    Ok(None) => {
                        this.history = None;
                        this.history_graph = Arc::new(Vec::new());
                    }
                    Err(error) => this.error = Some(format!("Git: {error:#}").into()),
                }
                cx.notify();
            },
        ));
    }

    /// A different scope or commit starts at the top instead of anchoring to
    /// whatever row happened to share a path.
    fn forget_scroll(&mut self) {
        self.rows = Arc::new(Vec::new());
        self.rows_signature = None;
        self.list_state.scroll_to(ListOffset::default());
    }

    fn clear_turn(&mut self) {
        self.turn_request_id = self.turn_request_id.wrapping_add(1);
        self._turn_task = None;
        self.turn_refreshing = false;
        self.turn_settled = false;
        self.turn_changes = None;
        self.turn_baseline = None;
        self.turn_error = None;
    }

    /// Open the immutable comparison belonging to a single chat response,
    /// without replacing this repository's most recent agent baseline.
    pub(crate) fn open_chat_diff(
        &mut self,
        changes: &ChatChanges,
        path: Option<String>,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        let scope = self.return_to_scope.unwrap_or(match self.mode {
            GitPanelMode::History | GitPanelMode::ChatTurn => GitPanelMode::Worktree,
            other => other,
        });
        self.file_preview = None;
        if self.mode == GitPanelMode::ChatTurn {
            self.clear_commit();
            self.clear_turn();
            self.clear_review_comments();
            self.forget_scroll();
        }
        self.set_mode(GitPanelMode::ChatTurn, cx);
        self.return_to_scope = Some(scope);
        self.turn_baseline = Some(TurnBaseline {
            tree: changes.base.clone(),
            end: TurnEnd::Frozen(changes.head.clone()),
            started: Instant::now(),
            agent: String::new(),
        });
        self.pending_reveal = path.clone();
        self.selected_review_path = path;
        self.changes.graph_expanded = false;
        self.set_review_focused(true, cx);
        self.set_review_expanded(true, cx);
        self.refresh_turn(true, cx);
        self.focus_handle.focus(window);
        cx.emit(DiffViewEvent::ReviewOpened);
        cx.notify();
    }

    /// While the agent works the right side follows the worktree. Once the
    /// turn ends both sides are immutable, including when the user changes
    /// files, changes branch, or opens another space.
    fn refresh_turn(&mut self, notify_loading: bool, cx: &mut Context<Self>) {
        if self.turn_refreshing {
            return;
        }
        let Some(root) = self.snapshot.as_ref().map(|s| s.root.clone()) else {
            self.turn_settled = self.snapshot_settled;
            return;
        };
        let baseline = if self.mode == GitPanelMode::ChatTurn {
            self.turn_baseline.clone()
        } else {
            self.turn_baselines.get(&root).cloned()
        };
        let Some(baseline) = baseline else {
            self.turn_settled = true;
            return;
        };
        if baseline.end != TurnEnd::Live
            && self.turn_changes.is_some()
            && self
                .turn_baseline
                .as_ref()
                .is_some_and(|b| b.started == baseline.started && b.end == baseline.end)
        {
            return;
        }
        if self
            .turn_baseline
            .as_ref()
            .is_some_and(|b| b.started != baseline.started)
        {
            self.clear_turn();
            self.forget_scroll();
            self.selected_review_path = None;
            self.clear_review_comments();
        }
        self.turn_refreshing = true;
        if notify_loading {
            self.turn_error = None;
            cx.notify();
        }
        self.turn_request_id = self.turn_request_id.wrapping_add(1);
        let request_id = self.turn_request_id;
        let port = self.git_port.clone();
        self._turn_task = Some(self.spawn_query(
            cx,
            request_id,
            |this| this.turn_request_id,
            async move {
                let head = match &baseline.end {
                    TurnEnd::Frozen(head) => head.clone(),
                    TurnEnd::Live => {
                        let Some(current) = port.capture_worktree(&root)? else {
                            anyhow::bail!("The repository is no longer available.");
                        };
                        anyhow::ensure!(current.root == root, "The repository has changed.");
                        current.tree
                    }
                    TurnEnd::Unavailable => anyhow::bail!("The final snapshot is unavailable."),
                };
                let changes = port.tree_changes(&root, &baseline.tree, &head)?;
                Ok::<_, anyhow::Error>((baseline, changes))
            },
            |this, result, cx| {
                this.turn_refreshing = false;
                this.turn_settled = true;
                match result {
                    Ok((baseline, changes)) => {
                        this.turn_error = None;
                        this.reconcile_documents(
                            &changes.snapshot,
                            Some(&changes.base_revision),
                            Some(&changes.revision),
                        );
                        if this.turn_changes.is_none()
                            && this.expanded.is_empty()
                            && let Some(first) = changes
                                .snapshot
                                .changes
                                .iter()
                                .find(|file| {
                                    this.selected_review_path.as_deref() == Some(&file.path)
                                })
                                .or_else(|| changes.snapshot.changes.first())
                        {
                            this.expanded.insert(first.path.clone());
                        }
                        this.turn_baseline = Some(baseline);
                        this.turn_changes = Some(changes);
                        this.load_missing_expanded(cx);
                    }
                    Err(error) => {
                        this.turn_changes = None;
                        this.turn_error = Some(format!("Git: {error:#}").into());
                    }
                }
                cx.emit(DiffViewEvent::Changed);
                cx.notify();
            },
        ));
    }

    fn clear_commit(&mut self) {
        self.commit_request_id = self.commit_request_id.wrapping_add(1);
        self._commit_task = None;
        self.selected_commit = None;
        self.commit_changes = None;
        self.commit_error = None;
        self.error = None;
        self.commit_refreshing = false;
        self.expanded.clear();
        self.documents.clear();
        self.pending_loads.clear();
        self.folds.clear();
    }

    pub(super) fn back_to_history(&mut self, cx: &mut Context<Self>) {
        self.clear_review_comments();
        self.clear_commit();
        self.refresh_history(false, cx);
        cx.emit(DiffViewEvent::Changed);
        cx.notify();
    }

    pub(super) fn select_commit(&mut self, commit: GitCommit, cx: &mut Context<Self>) {
        self.file_preview = None;
        self.clear_review_comments();
        self.clear_commit();
        self.forget_scroll();
        self.selected_commit = Some(commit);
        self.set_review_expanded(true, cx);
        self.refresh_commit(cx);
        cx.emit(DiffViewEvent::ReviewOpened);
        cx.emit(DiffViewEvent::Changed);
    }

    pub(super) fn refresh_commit(&mut self, cx: &mut Context<Self>) {
        let Some(commit) = self.selected_commit.as_ref() else {
            return;
        };
        if self.commit_refreshing {
            return;
        }
        let revision = commit.sha.clone();
        self.commit_refreshing = true;
        self.commit_error = None;
        self.commit_request_id = self.commit_request_id.wrapping_add(1);
        let request_id = self.commit_request_id;
        let root = self.context_root.clone();
        let port = self.git_port.clone();
        self._commit_task = Some(self.spawn_query(
            cx,
            request_id,
            |this| this.commit_request_id,
            async move { port.commit_changes(&root, &revision) },
            |this, result, cx| {
                this.commit_refreshing = false;
                match result {
                    Ok(changes) => {
                        let first_load = this.commit_changes.is_none();
                        this.reconcile_documents(
                            &changes.snapshot,
                            Some(&changes.base_revision),
                            Some(&changes.revision),
                        );
                        if first_load && let Some(first) = changes.snapshot.changes.first() {
                            this.expanded.insert(first.path.clone());
                        }
                        this.commit_changes = Some(changes);
                        this.load_missing_expanded(cx);
                    }
                    Err(error) => this.commit_error = Some(format!("Git: {error:#}").into()),
                }
                cx.notify();
            },
        ));
        cx.notify();
    }

    /// Discard documents and in-flight work whose Git source no longer matches
    /// the latest snapshot. A path remaining present is not enough: staging or
    /// changing it must invalidate the prepared rows as well.
    fn reconcile_documents(
        &mut self,
        snapshot: &GitRepositorySnapshot,
        against: Option<&str>,
        head: Option<&str>,
    ) {
        // Only retained paths can consume a source. Avoid stat and string
        // copies for the rest, even when a large worktree changes often.
        let sources: HashMap<String, DiffSource> = snapshot
            .changes
            .iter()
            .filter(|change| {
                let path = &change.path;
                self.documents.contains_key(path)
                    || self.pending_loads.contains_key(path)
                    || self.expanded.contains(path)
                    || self.selected_review_path.as_ref() == Some(path)
                    || self.folds.contains_key(path)
            })
            .map(|change| {
                (
                    change.path.clone(),
                    self.source_for_change(snapshot, change, against, head),
                )
            })
            .collect();

        self.expanded.retain(|path| sources.contains_key(path));
        if self
            .selected_review_path
            .as_ref()
            .is_some_and(|path| !sources.contains_key(path))
        {
            self.selected_review_path = None;
        }
        self.expanded_order
            .retain(|path| self.expanded.contains(path));
        self.documents.retain(|path, cached| {
            sources
                .get(path)
                .is_some_and(|source| source == &cached.source)
        });
        self.pending_loads.retain(|path, pending| {
            sources
                .get(path)
                .is_some_and(|source| source == &pending.source)
        });
        self.folds.retain(|path, _| sources.contains_key(path));
        self.fold_reveals
            .retain(|path, _| self.documents.contains_key(path));
        self.evict_diff_caches();
    }

    fn load_missing_expanded(&mut self, cx: &mut Context<Self>) {
        let to_reload: Vec<String> = self
            .expanded
            .iter()
            .filter(|path| {
                !self.documents.contains_key(*path) && !self.pending_loads.contains_key(*path)
            })
            .cloned()
            .collect();
        for path in to_reload {
            self.load_diff(path, cx);
        }
    }

    pub(super) fn apply_snapshot(
        &mut self,
        snapshot: GitRepositorySnapshot,
        cx: &mut Context<Self>,
    ) -> bool {
        self.snapshot_error = None;
        self.error = None;
        if self.mode == GitPanelMode::Worktree {
            // Even equal counts may hide changes in an expanded file on disk.
            self.reconcile_documents(&snapshot, None, None);
        }
        let changed = self.snapshot.as_ref() != Some(&snapshot);
        if changed {
            self.status_index.take();
            self.snapshot = Some(snapshot);
        }
        if self.mode == GitPanelMode::Worktree {
            self.load_missing_expanded(cx);
        }
        changed
    }

    fn evict_diff_caches(&mut self) {
        // Closing a few large files should release their rows even when the
        // document count is small. Never evict an open file during a review.
        const MAX_CACHED_ROWS: usize = 100_000;
        if self.documents.len() <= MAX_EXPANDED_DIFFS
            && self
                .documents
                .values()
                .map(|cached| cached.document.diff.rows.len())
                .sum::<usize>()
                <= MAX_CACHED_ROWS
        {
            return;
        }
        self.documents
            .retain(|path, _| self.expanded.contains(path));
    }

    pub(super) fn expand_path(&mut self, path: String, cx: &mut Context<Self>) {
        if self.expanded.insert(path.clone()) {
            self.expanded_order
                .retain(|candidate| self.expanded.contains(candidate) && candidate != &path);
            self.expanded_order.push_back(path.clone());
            while self.expanded.len() > MAX_EXPANDED_DIFFS {
                let Some(oldest) = self.expanded_order.pop_front() else {
                    break;
                };
                self.expanded.remove(&oldest);
                self.folds.remove(&oldest);
                self.pending_loads.remove(&oldest);
            }
            self.evict_diff_caches();
            self.load_diff(path, cx);
            cx.emit(DiffViewEvent::Changed);
            cx.notify();
        } else if !self.documents.contains_key(&path) && !self.pending_loads.contains_key(&path) {
            self.load_diff(path, cx);
            cx.notify();
        }
    }

    pub(super) fn toggle_path(&mut self, path: String, cx: &mut Context<Self>) {
        // Only a prepared, unwrapped body has the analytic height the tween needs.
        let animate = self.documents.contains_key(&path) && !self.wrap;
        if self.expanded.contains(&path) {
            self.expanded.remove(&path);
            self.expanded_order.retain(|candidate| candidate != &path);
            self.pending_loads.remove(&path);
            // Keep cached diff so re-expand is instant.
            if animate {
                self.start_fold(path, false, cx);
            }
            cx.emit(DiffViewEvent::Changed);
            cx.notify();
            return;
        }
        if animate {
            self.start_fold(path.clone(), true, cx);
        }
        self.expand_path(path, cx);
    }

    /// Open every file (up to the cap on simultaneously prepared diffs).
    pub(crate) fn expand_all(&mut self, cx: &mut Context<Self>) {
        let paths: Vec<String> = self
            .ordered_file_refs()
            .map(|change| change.path.clone())
            .take(MAX_EXPANDED_DIFFS)
            .collect();
        for path in paths {
            self.expand_path(path, cx);
        }
    }

    pub(crate) fn collapse_all(&mut self, cx: &mut Context<Self>) {
        if self.expanded.is_empty() {
            return;
        }
        self.expanded.clear();
        self.expanded_order.clear();
        self.pending_loads.clear();
        self.folds.clear();
        cx.emit(DiffViewEvent::Changed);
        cx.notify();
    }

    fn start_fold(&mut self, path: String, expanding: bool, cx: &mut Context<Self>) {
        self.fold_generation = self.fold_generation.wrapping_add(1);
        let generation = self.fold_generation;
        self.folds.insert(
            path.clone(),
            FileFold {
                expanding,
                generation,
            },
        );
        let delay = cx.background_executor().timer(FOLD_DURATION);
        cx.spawn(async move |this, cx| {
            delay.await;
            let _ = this.update(cx, |this, cx| {
                if this
                    .folds
                    .get(&path)
                    .is_some_and(|fold| fold.generation == generation)
                {
                    this.folds.remove(&path);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn active_snapshot(&self) -> Option<&GitRepositorySnapshot> {
        match self.mode {
            GitPanelMode::Worktree => self.snapshot.as_ref(),
            GitPanelMode::Branch => self
                .branch_changes
                .as_ref()
                .map(|changes| &changes.snapshot),
            GitPanelMode::LatestTurn | GitPanelMode::ChatTurn => {
                self.turn_changes.as_ref().map(|changes| &changes.snapshot)
            }
            GitPanelMode::History => self
                .commit_changes
                .as_ref()
                .map(|changes| &changes.snapshot),
        }
    }

    /// The revisions the active scope compares: `(against, head)`.
    fn active_revisions(&self) -> (Option<&str>, Option<&str>) {
        match self.mode {
            GitPanelMode::Branch => self
                .branch_changes
                .as_ref()
                .map(|changes| {
                    (
                        (!changes.base_revision.is_empty())
                            .then_some(changes.base_revision.as_str()),
                        changes.head_revision.as_deref(),
                    )
                })
                .unwrap_or_default(),
            GitPanelMode::LatestTurn | GitPanelMode::ChatTurn => self
                .turn_changes
                .as_ref()
                .map(|changes| {
                    (
                        Some(changes.base_revision.as_str()),
                        Some(changes.revision.as_str()),
                    )
                })
                .unwrap_or_default(),
            GitPanelMode::History => self
                .commit_changes
                .as_ref()
                .map(|changes| {
                    (
                        Some(changes.base_revision.as_str()),
                        Some(changes.revision.as_str()),
                    )
                })
                .unwrap_or_default(),
            GitPanelMode::Worktree => (None, None),
        }
    }

    pub(super) fn load_diff(&mut self, path: String, cx: &mut Context<Self>) {
        if self.external.is_some() && self.pending_loads.len() >= 4 {
            return;
        }
        let Some(source) = self.active_snapshot().and_then(|snapshot| {
            let change = snapshot.changes.iter().find(|change| change.path == path)?;
            let (against, head) = self.active_revisions();
            Some(self.source_for_change(snapshot, change, against, head))
        }) else {
            return;
        };

        if self
            .documents
            .get(&path)
            .is_some_and(|cached| cached.source == source)
            || self
                .pending_loads
                .get(&path)
                .is_some_and(|pending| pending.source == source)
        {
            return;
        }

        self.diff_request_id = self.diff_request_id.wrapping_add(1);
        let request_id = self.diff_request_id;
        self.pending_loads.insert(
            path.clone(),
            PendingDiffLoad {
                request_id,
                source: source.clone(),
            },
        );
        let port = self.git_port.clone();
        let external_loader = self.external.as_ref().map(|source| source.load.clone());
        let source_for_task = source.clone();
        let path_for_task = path.clone();
        let pending_path = path.clone();
        let task = self.spawn_query(
            cx,
            request_id,
            move |this| {
                this.pending_loads
                    .get(&pending_path)
                    .map(|pending| pending.request_id)
                    .unwrap_or(0)
            },
            async move {
                let source = &source_for_task;
                if let Some(load) = external_loader {
                    return load(&source.change.path);
                }
                let diff = if let Some(revision) = &source.against {
                    port.diff_against(
                        &source.repository,
                        revision,
                        source.head.as_deref(),
                        &source.change,
                    )
                } else {
                    port.diff(&source.repository, &source.change)
                }?;
                let sources = if diff.supports_context() {
                    port.diff_sources(
                        &source.repository,
                        &source.change,
                        source.against.as_deref(),
                        source.head.as_deref(),
                    )
                    .ok()
                } else {
                    None
                };
                Ok::<_, anyhow::Error>(DiffDocument::prepare_with_sources(diff, sources.as_ref()))
            },
            move |this, result, cx| {
                let Some(pending) = this.pending_loads.get(&path_for_task) else {
                    return;
                };
                if pending.source != source {
                    return;
                }
                this.pending_loads.remove(&path_for_task);
                match result {
                    Ok(document) => {
                        this.fold_reveals.remove(&path_for_task);
                        if this.full_file {
                            this.fold_reveals
                                .insert(path_for_task.clone(), external::all_folds(&document));
                        }
                        this.documents.insert(
                            path_for_task,
                            CachedDiffDocument {
                                source,
                                document: Arc::new(document),
                            },
                        );
                        this.evict_diff_caches();
                        this.error = None;
                    }
                    Err(error) => {
                        if this.external.is_some() {
                            // A failed remote load is a visible result, not a
                            // missing document to enqueue again in a tight loop.
                            let diff = crate::ports::git::GitDiff {
                                path: path_for_task.clone(),
                                additions: 0,
                                deletions: 0,
                                binary: false,
                                truncated: false,
                                rows: vec![GitDiffRow {
                                    old_line: None,
                                    new_line: None,
                                    kind: GitDiffRowKind::Notice,
                                    text: format!("Diff: {error:#}"),
                                }],
                            };
                            this.documents.insert(
                                path_for_task,
                                CachedDiffDocument {
                                    source,
                                    document: Arc::new(DiffDocument::prepare_with_sources(
                                        diff, None,
                                    )),
                                },
                            );
                        } else {
                            this.error = Some(format!("Git: {error:#}").into());
                        }
                    }
                }
                if this.external.is_some() {
                    this.load_missing_expanded(cx);
                }
                cx.notify();
            },
        );
        self._diff_tasks.push(task);
        // Keep the handle list bounded without cancelling an in-flight load.
        // Cancelling its callback would leave `pending_loads` stuck forever.
        if self._diff_tasks.len() > 12 {
            for task in self._diff_tasks.drain(0..self._diff_tasks.len() - 8) {
                task.detach();
            }
        }
        cx.notify();
    }
}
