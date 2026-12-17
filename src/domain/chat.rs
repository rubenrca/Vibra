//! A chat occupies a normal pane but never owns a terminal process.
//! Only the provider's thread ID is used to resume a conversation. The local
//! transcript is for display and doesn't get replayed to a different agent.

pub mod visualize;

use std::collections::VecDeque;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{agents::AgentKind, workspace::WorkspaceSnapshot};

pub const MAX_PROMPT_BYTES: usize = 64 * 1024;
pub const MAX_REPLY_BYTES: usize = 256 * 1024;
// Keep the workspace well below its 16 MiB ceiling, even across many chats.
const HISTORY_BUDGET: usize = 8 * 1024 * 1024;
const RECENT_TURNS: usize = 80;

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NewSessionMode {
    #[default]
    Chat,
    Terminal,
}

impl NewSessionMode {
    /// Keep keyboard navigation, the session menu and empty spaces in sync.
    pub fn preferred_first(self) -> [Self; 2] {
        match self {
            Self::Chat => [Self::Chat, Self::Terminal],
            Self::Terminal => [Self::Terminal, Self::Chat],
        }
    }
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ChatAgent {
    #[default]
    Codex,
    Claude,
    Gemini,
}

impl ChatAgent {
    pub const ALL: [Self; 3] = [Self::Codex, Self::Claude, Self::Gemini];

    pub fn kind(self) -> AgentKind {
        match self {
            Self::Codex => AgentKind::Codex,
            Self::Claude => AgentKind::Claude,
            Self::Gemini => AgentKind::Gemini,
        }
    }

    pub fn label(self) -> &'static str {
        self.kind().display_name()
    }
}

/// Only values advertised by the provider are offered for a given model.
/// An absent value leaves the user's CLI configuration in charge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Effort {
    None,
    Minimal,
    Low,
    Medium,
    High,
    XHigh,
    Max,
    Ultra,
    Persistent,
}

impl Effort {
    pub const fn id(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Minimal => "minimal",
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::XHigh => "xhigh",
            Self::Max => "max",
            Self::Ultra => "ultra",
            Self::Persistent => "persistent",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::None => "Off",
            Self::Minimal => "Minimal",
            Self::Low => "Low",
            Self::Medium => "Medium",
            Self::High => "High",
            Self::XHigh => "Extra high",
            Self::Max => "Max",
            Self::Ultra => "Ultra",
            Self::Persistent => "Persistent",
        }
    }
}

/// Deliberately not serialized. A reopened pane starts in read-only mode.
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatAccess {
    #[default]
    ReadOnly,
    Edit,
}

impl ChatAccess {
    pub fn label(self) -> &'static str {
        match self {
            Self::ReadOnly => "Read only",
            Self::Edit => "Allow edits",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ChatSession {
    pub agent: ChatAgent,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effort: Option<Effort>,
    pub truncated: bool,
    pub turns: VecDeque<Arc<ChatTurn>>,
}

impl ChatSession {
    pub fn is_draft(&self) -> bool {
        self.turns.is_empty() && self.thread_id.is_none() && !self.truncated
    }

    pub fn missing_thread(&self) -> bool {
        if self.thread_id.is_some() {
            return false;
        }
        for turn in self.turns.iter().rev() {
            if !turn.reply.is_empty() {
                return true;
            }
            if turn.context_reset {
                break;
            }
        }
        false
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatTurn {
    /// A fresh CLI thread starts here. Older turns remain available for review.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub context_reset: bool,
    pub prompt: String,
    pub reply: String,
    /// Keep past replies attributed to the model that produced them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<Effort>,
    pub timestamp: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work: Option<ChatWork>,
}

/// Local annotations for a completed response. Never sent back to a provider.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ChatWork {
    /// The original provider thread owns any referenced HTML, even after /clear.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub visualization_thread: Option<Uuid>,
    pub duration: u64,
    pub steps: Vec<ChatStep>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plan: Option<Progress>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subagents: Option<Progress>,
    pub changes: Option<ChatChanges>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Progress {
    pub total: usize,
    pub completed: usize,
    pub failed: usize,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StepKind {
    #[default]
    Tool,
    Read,
    Search,
    Command,
    Edit,
    Plan,
    Delegate,
    Update,
}

impl StepKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Tool => "Using a tool",
            Self::Read => "Reading files",
            Self::Search => "Searching",
            Self::Command => "Running a command",
            Self::Edit => "Editing files",
            Self::Plan => "Updating the plan",
            Self::Delegate => "Coordinating subagents",
            Self::Update => "Working",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatStep {
    #[serde(default)]
    pub kind: StepKind,
    pub label: String,
    pub count: usize,
}

impl ChatWork {
    pub fn record(&mut self, kind: StepKind, label: &str) {
        // Public progress notes and fixed activity labels only. No tool payloads.
        let limit = if kind == StepKind::Update { 1200 } else { 80 };
        let label: String = label
            .chars()
            .filter(|c| !c.is_control() || *c == '\n')
            .take(limit)
            .collect();
        if label.is_empty() {
            return;
        }
        if let Some(last) = self.steps.last_mut()
            && last.kind == kind
            && last.label == label
        {
            last.count = last.count.saturating_add(1);
            return;
        }
        if self.steps.len() >= 24 {
            self.steps.remove(0);
        }
        self.steps.push(ChatStep {
            kind,
            label,
            count: 1,
        });
    }
}

/// Git tree IDs identify this exact turn. No patch content is written to
/// workspace.json. Git may eventually prune unreachable tree objects.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatChanges {
    pub base: String,
    pub head: String,
    pub files: usize,
    pub additions: usize,
    pub deletions: usize,
    pub preview: Vec<ChatFileChange>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatFileChange {
    pub path: String,
    pub additions: usize,
    pub deletions: usize,
}

impl ChatTurn {
    fn storage_size(&self) -> usize {
        // Account for JSON escaping before persistence without allocating
        // a second, potentially large, serialization on the main thread.
        let string_size = |s: &str| {
            s.bytes()
                .map(|b| match b {
                    0..=31 => 6,
                    b'"' | b'\\' => 2,
                    _ => 1,
                })
                .sum::<usize>()
        };
        160 + string_size(&self.prompt)
            + string_size(&self.reply)
            + self.model.as_deref().map_or(0, string_size)
            + self.error.as_deref().map_or(0, string_size)
            + self.work.as_ref().map_or(0, |work| {
                96 + if work.plan.is_some() { 120 } else { 0 }
                    + if work.subagents.is_some() { 120 } else { 0 }
                    + work
                        .steps
                        .iter()
                        .map(|step| 72 + string_size(&step.label))
                        .sum::<usize>()
                    + work.changes.as_ref().map_or(0, |changes| {
                        192 + string_size(&changes.base)
                            + string_size(&changes.head)
                            + changes
                                .preview
                                .iter()
                                .map(|file| 96 + string_size(&file.path))
                                .sum::<usize>()
                    })
            })
    }
}

impl WorkspaceSnapshot {
    pub fn open_chat_in_directory(
        &mut self,
        project_id: Uuid,
        directory: String,
        agent: ChatAgent,
    ) -> Option<Uuid> {
        let (_, id) = self.open_tab_in_directory(project_id, directory, true)?;
        self.initialize_chat(id, agent);
        Some(id)
    }

    pub(crate) fn initialize_chat(&mut self, id: Uuid, agent: ChatAgent) {
        let session = self.session_mut(id).expect("the newly created pane exists");
        session.title = "New chat".into();
        session.chat = Some(ChatSession {
            agent,
            ..Default::default()
        });
    }

    pub fn chat(&self, id: Uuid) -> Option<&ChatSession> {
        self.terminal_sessions()
            .find(|session| session.id == id)?
            .chat
            .as_ref()
    }

    pub fn chat_mut(&mut self, id: Uuid) -> Option<&mut ChatSession> {
        self.session_mut(id)?.chat.as_mut()
    }

    pub fn trim_chat_history(&mut self, running: impl Fn(Uuid) -> bool) {
        self.trim_turns_to(HISTORY_BUDGET, running);
    }

    fn trim_turns_to(&mut self, budget: usize, running: impl Fn(Uuid) -> bool) {
        let mut older = Vec::new();
        let mut bytes = 0;
        for session in self.terminal_sessions() {
            let Some(chat) = session.chat.as_ref() else {
                continue;
            };
            for (index, turn) in chat.turns.iter().enumerate() {
                let size = turn.storage_size();
                bytes += size;
                // Never remove an in-flight turn. Keep the latest reply of
                // every conversation in preference to any older exchange.
                let latest = index + 1 == chat.turns.len();
                if latest && running(session.id) {
                    continue;
                }
                older.push((latest, turn.timestamp, session.id, index, size));
            }
        }
        if bytes <= budget && older.len() <= RECENT_TURNS {
            return;
        }
        older.sort_unstable();
        for (_, _, id, _, _) in older {
            let Some(chat) = self.chat_mut(id) else {
                continue;
            };
            if (bytes > budget || chat.turns.len() > RECENT_TURNS)
                && let Some(turn) = chat.turns.pop_front()
            {
                bytes = bytes.saturating_sub(turn.storage_size());
                chat.truncated = true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn older_chat_snapshots_load_without_inventing_model_options_or_losing_prior_work() {
        let chat: ChatSession = serde_json::from_value(serde_json::json!({
            "turns": [{
                "prompt": "Check",
                "reply": "Done",
                "timestamp": 2,
                "work": {"steps":[{"label":"Reading files","count":3}]}
            }]
        }))
        .unwrap();
        assert!(chat.effort.is_none());
        assert!(chat.turns[0].effort.is_none());
        assert!(!chat.turns[0].context_reset);
        let work = chat.turns[0].work.as_ref().unwrap();
        assert!(work.plan.is_none() && work.subagents.is_none());
        assert_eq!(work.steps[0].label, "Reading files");
        assert_eq!(work.steps[0].count, 3);
        assert!(chat.missing_thread());
    }

    #[test]
    fn a_cancelled_fresh_context_can_retry_without_resuming_the_old_session() {
        let mut chat: ChatSession = serde_json::from_value(serde_json::json!({
            "turns": [
                {"prompt":"One","reply":"Previous answer","timestamp":1},
                {"prompt":"Two","reply":"","timestamp":2,"contextReset":true,"error":"Stopped."}
            ]
        }))
        .unwrap();
        assert!(!chat.missing_thread());
        Arc::make_mut(chat.turns.back_mut().unwrap()).reply = "Answer".into();
        assert!(chat.missing_thread());
        chat.thread_id = Some(Uuid::new_v4());
        assert!(!chat.missing_thread());
    }

    #[test]
    fn even_a_full_history_keeps_the_active_turn_until_the_worker_finishes() {
        let mut workspace = WorkspaceSnapshot::default();
        let project = workspace.add_project(std::path::Path::new("/tmp/example"));
        let id = workspace
            .open_chat_in_directory(project, "/tmp/example".into(), ChatAgent::Codex)
            .unwrap();
        let chat = workspace.chat_mut(id).unwrap();
        for timestamp in 0..2 {
            chat.turns.push_back(Arc::new(ChatTurn {
                context_reset: false,
                timestamp,
                prompt: "Read the changes".into(),
                reply: String::new(),
                work: None,
                model: None,
                effort: None,
                error: Some("This turn was interrupted.".into()),
            }));
        }
        workspace.trim_turns_to(0, |candidate| id == candidate);
        let turns = &workspace.chat(id).unwrap().turns;
        assert_eq!(turns.len(), 1);
        assert_eq!(turns[0].timestamp, 1);
        workspace.trim_turns_to(0, |_| false);
        assert!(workspace.chat(id).unwrap().turns.is_empty());
    }

    #[test]
    fn history_trims_whole_turns_and_keeps_the_exact_resume_target() {
        let mut workspace = WorkspaceSnapshot::default();
        let project = workspace.add_project(std::path::Path::new("/tmp/example"));
        let id = workspace
            .open_chat_in_directory(project, "/tmp/example".into(), ChatAgent::Claude)
            .unwrap();
        let thread = Uuid::new_v4();
        let chat = workspace.chat_mut(id).unwrap();
        chat.thread_id = Some(thread);
        for timestamp in 0..3 {
            chat.turns.push_back(Arc::new(ChatTurn {
                context_reset: false,
                work: None,
                model: None,
                effort: None,
                timestamp,
                prompt: "¿Hola?".into(),
                reply: "Hi!".into(),
                error: None,
            }));
        }
        workspace.trim_turns_to(180, |_| false);
        let restored: WorkspaceSnapshot =
            serde_json::from_slice(&serde_json::to_vec(&workspace).unwrap()).unwrap();
        let chat = restored.chat(id).unwrap();
        assert_eq!(chat.thread_id, Some(thread));
        assert_eq!(chat.turns.len(), 1);
        assert!(chat.truncated);
        assert_eq!(chat.turns[0].timestamp, 2);
        assert_eq!(restored.selected_session().unwrap().id, id);
    }
}
