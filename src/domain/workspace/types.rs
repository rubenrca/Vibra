use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const CURRENT_WORKSPACE_SCHEMA_VERSION: u32 = 8;
pub const DEFAULT_PANE_SPLIT_RATIO: u16 = 5_000;
pub(crate) const MIN_PANE_SPLIT_RATIO: u16 = 1_000;
pub(crate) const MAX_PANE_SPLIT_RATIO: u16 = 9_000;

const fn default_pane_split_ratio() -> u16 {
    DEFAULT_PANE_SPLIT_RATIO
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceSnapshot {
    /// Zero identifies snapshots written before explicit schema versioning.
    #[serde(default)]
    pub schema_version: u32,
    #[serde(default)]
    pub projects: Vec<ProjectSnapshot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_project_id: Option<Uuid>,
    /// Pre-project ordering, consumed during schema-7 migration.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub workspace_order: Vec<Uuid>,
    /// Pre-project sidebar groups, consumed during schema-7 migration.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sidebar_items: Vec<SidebarItemSnapshot>,
}

impl Default for WorkspaceSnapshot {
    fn default() -> Self {
        Self {
            schema_version: CURRENT_WORKSPACE_SCHEMA_VERSION,
            projects: Vec::new(),
            selected_project_id: None,
            workspace_order: Vec::new(),
            sidebar_items: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum SidebarItemSnapshot {
    Workspace {
        workspace_id: Uuid,
    },
    Space {
        id: Uuid,
        name: String,
        #[serde(default)]
        collapsed: bool,
        #[serde(default)]
        workspace_ids: Vec<Uuid>,
    },
    /// Temporary schema-5 representation, migrated by `normalize`.
    Spacer {
        id: Uuid,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectSnapshot {
    pub id: Uuid,
    pub name: String,
    /// `Automatic` names the space after the folder its terminal is in;
    /// `Manual` keeps the user's name. Absent in workspaces saved before
    /// spaces followed their terminal, until the name is first compared.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name_source: Option<WorkspaceTitleSource>,
    /// Where the space is: the repository (or folder) of its selected
    /// terminal. Empty until a migrated space without one follows its terminal.
    pub root_path: String,
    #[serde(default)]
    pub collapsed: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sessions: Vec<SessionSnapshot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_session_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visible_session_ids: Option<Vec<Uuid>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub split_axis: Option<WorkspaceSplitAxis>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tabs: Option<Vec<TabSnapshot>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_tab_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspaces: Option<Vec<TerminalWorkspaceSnapshot>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_workspace_id: Option<Uuid>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminalWorkspaceSnapshot {
    pub id: Uuid,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title_source: Option<WorkspaceTitleSource>,
    #[serde(default)]
    pub tabs: Vec<TabSnapshot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_tab_id: Option<Uuid>,
    /// Insertion position of the review among terminal tabs; absent means last.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review_tab_index: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkspaceTabId {
    Terminal(Uuid),
    Review,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkspaceTitleSource {
    Automatic,
    Manual,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TabSnapshot {
    pub id: Uuid,
    #[serde(default)]
    pub sessions: Vec<SessionSnapshot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_session_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zoomed_session_id: Option<Uuid>,
    pub layout: PaneLayoutSnapshot,
}

/// The externally-tagged representation deliberately matches Swift's synthesized
/// `Codable` payload, including the `_0` field of the single-value case.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PaneLayoutSnapshot {
    Terminal {
        #[serde(rename = "_0")]
        id: Uuid,
    },
    Split {
        axis: WorkspaceSplitAxis,
        #[serde(default = "default_pane_split_ratio")]
        ratio: u16,
        first: Box<PaneLayoutSnapshot>,
        second: Box<PaneLayoutSnapshot>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkspaceSplitAxis {
    Horizontal,
    Vertical,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaneDirection {
    Left,
    Right,
    Up,
    Down,
}

pub type PaneSplitDirection = PaneDirection;
pub type PaneFocusDirection = PaneDirection;
pub type PaneResizeDirection = PaneDirection;

impl PaneDirection {
    pub fn axis(self) -> WorkspaceSplitAxis {
        match self {
            Self::Left | Self::Right => WorkspaceSplitAxis::Horizontal,
            Self::Up | Self::Down => WorkspaceSplitAxis::Vertical,
        }
    }

    pub fn insert_first(self) -> bool {
        matches!(self, Self::Left | Self::Up)
    }

    pub fn resize_delta(self) -> i16 {
        match self {
            Self::Left | Self::Up => -500,
            Self::Right | Self::Down => 500,
        }
    }
}

pub(crate) fn relocate_index(from: usize, to: usize) -> Option<usize> {
    if from == to || from + 1 == to {
        None
    } else {
        Some(if from < to { to - 1 } else { to })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaneBranch {
    First,
    Second,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionSnapshot {
    pub id: Uuid,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_task_title: Option<String>,
    pub working_directory: String,
    /// Native chat panes share the same layout and tab IDs as Ghostty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat: Option<crate::domain::chat::ChatSession>,
    /// A live canvas belongs to an existing agent session. The persistence
    /// boundary removes these leaves, including the references in the layout.
    #[serde(skip)]
    pub artifact_owner: Option<Uuid>,
}
