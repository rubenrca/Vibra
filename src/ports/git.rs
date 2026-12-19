use std::path::{Path, PathBuf};

use anyhow::Result;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitRepositorySnapshot {
    pub root: PathBuf,
    /// Only a worktree status has an upstream and a checked-out branch.
    pub summary: Option<GitBranchSummary>,
    pub changes: Vec<GitFileChange>,
    pub additions: usize,
    pub deletions: usize,
}

/// Lightweight branch/tracking summary for sidebar chrome (no file list or diffs).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitBranchSummary {
    pub branch: String,
    pub ahead: usize,
    pub behind: usize,
    /// True when the worktree has staged, unstaged, or untracked changes.
    pub dirty: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitFileChange {
    /// Worktree status metadata including HEAD and index object ids and modes.
    /// Partial staging can change both diffs without touching the file or line counts.
    pub index_version: Option<std::sync::Arc<str>>,
    pub path: String,
    /// Previous path when Git reports a rename or copy.
    pub old_path: Option<String>,
    pub status: GitFileStatus,
    pub staged: bool,
    pub unstaged: bool,
    pub untracked: bool,
    pub additions: Option<usize>,
    pub deletions: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitFileStatus {
    Added,
    Modified,
    Deleted,
    Renamed,
    Copied,
    TypeChanged,
    Untracked,
    Conflicted,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitDiff {
    pub path: String,
    pub rows: Vec<GitDiffRow>,
    pub additions: usize,
    pub deletions: usize,
    pub binary: bool,
    pub truncated: bool,
}

/// Byte limits alone still allow millions of short lines. The patch and
/// hidden source context have separate budgets, shared by local and PR reviews.
pub const MAX_DIFF_ROWS: usize = 50_000;
pub const MAX_CONTEXT_LINES: usize = 20_000;

impl GitDiff {
    pub fn supports_context(&self) -> bool {
        !self.binary
            && !self.truncated
            && !self.rows.iter().any(|row| {
                row.kind == GitDiffRowKind::Section
                    || row
                        .old_line
                        .max(row.new_line)
                        .is_some_and(|line| line > MAX_CONTEXT_LINES)
            })
    }
}

pub fn exceeds_context_limit(text: &str) -> bool {
    text.len() > MAX_CONTEXT_LINES && text.lines().nth(MAX_CONTEXT_LINES).is_some()
}

/// Whole-file text on both sides of a diff, so syntax state (block comments,
/// multi-line strings) is computed with full context instead of per hunk.
/// `None` when a side does not exist, is binary, or is too large to read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GitDiffSources {
    pub old: Option<String>,
    pub new: Option<String>,
}

/// The full working tree (tracked and untracked, respecting ignores) frozen as
/// a tree object. Capturing it writes Git objects, but leaves the real index,
/// refs, and working files untouched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitWorktreeCapture {
    pub root: PathBuf,
    pub tree: String,
}

/// Selected refs or working tree; automatic worktree comparison uses the merge-base.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitBranchChanges {
    pub snapshot: GitRepositorySnapshot,
    pub base: String,
    pub base_revision: String,
    pub head_revision: Option<String>,
    pub commits_ahead: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitBranchRef {
    pub reference: String,
    pub name: String,
    pub remote: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitCommit {
    pub sha: String,
    pub short_sha: String,
    pub subject: String,
    pub author: String,
    pub date: String,
    pub parents: Vec<String>,
    /// Branch and tag names pointing at this commit (`HEAD -> main` becomes `main`).
    pub refs: Vec<String>,
}

/// A saved commit compared with its first parent (or the empty tree for a root).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitCommitChanges {
    pub snapshot: GitRepositorySnapshot,
    pub base_revision: String,
    pub revision: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitHistory {
    pub branch: String,
    pub head: String,
    pub total: usize,
    pub commits: Vec<GitCommit>,
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitDiffRow {
    pub old_line: Option<usize>,
    pub new_line: Option<usize>,
    pub kind: GitDiffRowKind,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitDiffRowKind {
    Section,
    Hunk,
    Context,
    Addition,
    Deletion,
    Notice,
}

/// A branch with its tracking state and latest commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitBranchInfo {
    /// Short name: `feature` locally, `origin/feature` for a remote branch.
    pub name: String,
    pub upstream: Option<String>,
    pub ahead: usize,
    pub behind: usize,
    /// The upstream branch was deleted on the remote.
    pub gone: bool,
    pub head: String,
    pub current: bool,
    pub subject: String,
    pub date: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitWorktree {
    pub path: PathBuf,
    pub head: String,
    /// Short branch name; `None` for a detached HEAD.
    pub branch: Option<String>,
    /// The repository's main working tree, which cannot be removed.
    pub main: bool,
    pub prunable: bool,
}

/// Local branches and worktrees, to find where a pull request is checked out.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GitRepositoryRefs {
    pub branches: Vec<GitBranchInfo>,
    pub worktrees: Vec<GitWorktree>,
}

impl GitRepositoryRefs {
    pub fn branch(&self, name: &str) -> Option<&GitBranchInfo> {
        self.branches.iter().find(|branch| branch.name == name)
    }

    /// The linked worktree (never the main one) that has `branch` checked out.
    pub fn worktree_for(&self, branch: &str) -> Option<&GitWorktree> {
        self.worktrees
            .iter()
            .find(|worktree| !worktree.main && worktree.branch.as_deref() == Some(branch))
    }
}

/// Branch and worktree changes that bring a pull request to the repository
/// or clean it up after the merge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitRefAction {
    /// Switch, then fast-forward from the upstream.
    SwitchAndPull(String),
    DeleteBranch {
        name: String,
        /// Delete even when the branch is not merged (`-D`).
        force: bool,
    },
    /// A new linked worktree with a detached HEAD at the current commit.
    AddWorktree(PathBuf),
    RemoveWorktree(PathBuf),
}

/// Explicit network actions available in Repository.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitSyncOperation {
    Push,
    Pull,
}

/// Inspect a repository. Worktree captures use a private index. Only the
/// explicit Repository actions (sync and run_ref_action) update refs.
pub trait GitPort: Send + Sync {
    fn snapshot(&self, root: &Path) -> Result<Option<GitRepositorySnapshot>>;
    /// For inactive agent cards, without scanning the worktree.
    fn branch_name(&self, root: &Path) -> Result<Option<String>>;
    fn diff(&self, repository: &Path, change: &GitFileChange) -> Result<GitDiff>;
    fn branches(&self, root: &Path) -> Result<Vec<GitBranchRef>>;
    fn branch_changes(
        &self,
        root: &Path,
        base: Option<&str>,
        head: Option<&str>,
    ) -> Result<Option<GitBranchChanges>>;
    fn history(&self, root: &Path, limit: usize) -> Result<Option<GitHistory>>;
    /// Like [`GitPort::history`], across every local and remote branch.
    fn branch_graph(&self, root: &Path, limit: usize) -> Result<Option<GitHistory>>;
    fn commit_changes(&self, root: &Path, revision: &str) -> Result<GitCommitChanges>;
    /// Both whole files behind one file's diff. Worktree comparisons
    /// (`against` = `None`) use the same sides as [`GitPort::diff`].
    fn diff_sources(
        &self,
        repository: &Path,
        change: &GitFileChange,
        against: Option<&str>,
        head: Option<&str>,
    ) -> Result<GitDiffSources>;
    /// Save a worktree snapshot as unreachable Git objects using a private index.
    fn capture_worktree(&self, root: &Path) -> Result<Option<GitWorktreeCapture>>;
    /// Files that differ between two saved trees (or commits).
    fn tree_changes(&self, root: &Path, base: &str, head: &str) -> Result<GitCommitChanges>;
    fn diff_against(
        &self,
        repository: &Path,
        revision: &str,
        head: Option<&str>,
        change: &GitFileChange,
    ) -> Result<GitDiff>;
    /// Push or pull (fast-forward only) without prompting for credentials.
    fn sync(&self, root: &Path, operation: GitSyncOperation) -> Result<()>;
    /// Local branches and worktrees.
    fn repository_refs(&self, root: &Path) -> Result<Option<GitRepositoryRefs>>;
    /// Changes the repository only when the user asks for it.
    fn run_ref_action(&self, root: &Path, action: &GitRefAction) -> Result<()>;
}
