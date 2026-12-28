//! Chat panes share the workspace's layout, selection and persistence. Only
//! the editor, in-flight job and scroll position belong to the live view.
mod models;
mod render;
mod suggestions;
pub(super) use models::{ChatCatalog, ModelPicker};
pub(super) use render::composer_popup;
#[cfg(test)]
mod tests;
mod timeline;
use std::{
    collections::HashSet,
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

use super::{ContextMenuAction, WorkspaceView};
use crate::domain::chat::{
    ChatAccess, ChatAgent, ChatChanges, ChatTurn, ChatWork, MAX_PROMPT_BYTES, NewSessionMode,
    StepKind,
};
use crate::infrastructure::{
    chat::{self, ChatEvent, ChatJob, ChatRequest, visualize::ArtifactTarget},
    clock::unix_now,
};
use crate::ui::{
    chat_input::{Composer, ComposerEvent},
    menu::MenuRow,
    visualization::Delivery,
};
use gpui::{
    Context, Entity, ListAlignment, ListOffset, ListState, Subscription, Task, Timer, Window,
    prelude::*, px,
};
use uuid::Uuid;

#[derive(Debug, Clone, Copy)]
pub(super) enum ChatMenu {
    Permissions,
    Project,
    Terminal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ChatChoice {
    Agent(ChatAgent),
    Access(ChatAccess),
    Project(Uuid),
    OpenFolder,
    Terminal(ChatAgent),
}

type Anchor = std::rc::Rc<std::cell::Cell<gpui::Bounds<gpui::Pixels>>>;

#[derive(Default)]
struct ChatAnchors {
    project: Anchor,
    terminal: Anchor,
    permissions: Anchor,
}

pub(super) struct ChatPane {
    anchors: ChatAnchors,
    pub(super) composer: Entity<Composer>,
    _subscription: Subscription,
    suggestions: Option<suggestions::Suggestions>,
    surface_bounds: Anchor,
    reset_context: bool,
    model_bounds: Anchor,
    access: ChatAccess,
    turn: Option<LiveTurn>,
    expanded_work: HashSet<(u64, usize)>,
    expanded_files: HashSet<(u64, usize)>,
    scroll: ChatScroll,
    first_turn: usize,
    visualization_memory: crate::ui::visualization::Memory,
    pub(super) artifacts: crate::ui::visualization::ArtifactSession,
    saved_board: Vec<ArtifactTarget>,
    copied: Option<(u64, usize, bool)>,
    _copy_feedback: Option<Task<()>>,
    error: Option<String>,
}

struct LiveTurn {
    job: ChatJob,
    _reader: Task<()>,
    started: Instant,
    work: ChatWork,
    activity: String,
    reply: String,
}

/// Messages have variable heights. Keep the same follow threshold for
/// streaming text and for visualizations that resize after their first paint.
#[derive(Clone)]
pub(crate) struct ChatScroll(ListState);

impl ChatScroll {
    fn new() -> Self {
        Self(ListState::new(0, ListAlignment::Top, px(160.)))
    }

    fn near_latest(&self) -> bool {
        self.0.max_offset_for_scrollbar().height + self.0.scroll_px_offset_for_scrollbar().y
            <= px(24.)
    }

    fn scroll_to_bottom(&self) {
        self.0.scroll_to(ListOffset {
            item_ix: self.0.item_count(),
            offset_in_item: px(0.),
        });
    }

    pub(crate) fn follow_latest(&self) {
        if self.near_latest() {
            self.scroll_to_bottom();
        }
    }

    fn sync_count(&self, count: usize) {
        let old = self.0.item_count();
        if old != count {
            let shared = count.min(old);
            self.0.splice(shared..old, count - shared);
            self.scroll_to_bottom();
        }
    }
}

impl ChatPane {
    pub(super) fn menu_anchor(&self, menu: ChatMenu) -> Anchor {
        match menu {
            ChatMenu::Project => self.anchors.project.clone(),
            ChatMenu::Terminal => self.anchors.terminal.clone(),
            ChatMenu::Permissions => self.anchors.permissions.clone(),
        }
    }

    pub(super) fn running(&self) -> bool {
        self.turn.is_some()
    }
}

/// Reconstruct the latest frame of each design from the retained transcript.
/// A new conversation in the same pane must never inherit the old board.
fn saved_chat_board(chat: &crate::domain::chat::ChatSession) -> Vec<ArtifactTarget> {
    use crate::domain::chat::visualize::{self, Part};
    let mut frames = Vec::new();
    let mut titles = HashSet::new();
    for turn in chat.turns.iter().rev() {
        if turn.error.is_none() && visualize::possible(&turn.reply) {
            let work = turn.work.as_ref();
            let thread = work.and_then(|w| w.visualization_thread).or(chat.thread_id);
            for part in visualize::reply_parts(chat.agent, &turn.prompt, &turn.reply, false)
                .into_iter()
                .rev()
            {
                let Part::Visual(mut visual) = part else {
                    continue;
                };
                if !visualize::uses_canvas(
                    &turn.prompt,
                    visual.canvas || work.is_some_and(|w| w.continued_artifact),
                ) || (!visual.source.embedded()
                    && (chat.agent != ChatAgent::Codex || thread.is_none()))
                {
                    continue;
                }
                if visual.title == "Visualization" {
                    visual.title = "Artifact".into();
                }
                if !titles.insert(visual.title.clone()) {
                    continue;
                }
                frames.push(ArtifactTarget { visual, thread });
                if frames.len() == visualize::MAX_BOARD_FRAMES {
                    break;
                }
            }
        }
        if turn.context_reset || frames.len() == visualize::MAX_BOARD_FRAMES {
            break;
        }
    }
    frames.reverse();
    frames
}

/// Prefer the first sentence for the breadcrumb. A long identifier can fill
/// the whole line, so cap even a title with no word boundaries.
fn chat_title(prompt: &str) -> String {
    let mut title = String::new();
    for word in prompt
        .trim()
        .lines()
        .next()
        .unwrap_or_default()
        .split_whitespace()
    {
        if !title.is_empty() {
            title.push(' ');
        }
        title.push_str(word);
        if title.chars().count() > 72 {
            let prefix = title.chars().take(70).collect::<String>();
            let summary = prefix
                .rsplit_once(' ')
                .map(|(s, _)| s)
                .filter(|s| s.chars().count() >= 42)
                .unwrap_or(&prefix);
            return format!("{}…", summary.trim_end());
        }
        if word.ends_with(['.', '?', '!']) && title.chars().count() >= 12 {
            break;
        }
    }
    let trimmed = title.trim_end_matches('.');
    if trimmed.is_empty() {
        title
    } else {
        trimmed.to_owned()
    }
}

impl WorkspaceView {
    pub(super) fn reconcile_chats(&mut self, cx: &mut Context<Self>) {
        let ids: HashSet<_> = self
            .snapshot
            .terminal_sessions()
            .filter(|s| s.chat.is_some())
            .map(|s| s.id)
            .collect();
        if !ids.is_empty() {
            self.refresh_chat_models(cx);
        }
        self.chats.retain(|id, _| {
            if ids.contains(id) {
                return true;
            }
            self.pane_names.remove(id);
            self.agent_activity_seen.remove(id);
            self.diff_view
                .update(cx, |view, _| view.mark_turn_finished(*id));
            self.agent_state_since.remove(id);
            false
        });
        for id in ids {
            self.chats.entry(id).or_insert_with(|| {
                let composer = cx.new(Composer::new);
                let subscription = cx.subscribe(
                    &composer,
                    move |this, _, event: &ComposerEvent, cx| match event {
                        ComposerEvent::Submit => this.send_chat(id, cx),
                        ComposerEvent::Cancel => this.cancel_chat(id, cx),
                        ComposerEvent::TooLong => {
                            if let Some(pane) = this.chats.get_mut(&id) {
                                pane.error = Some("Message too long. The limit is 64 KiB.".into());
                            }
                            cx.notify();
                        }
                        ComposerEvent::Changed => {
                            if let Some(pane) = this.chats.get_mut(&id) {
                                pane.error = None;
                            }
                            this.update_suggestions(id, cx);
                            cx.notify();
                        }
                        ComposerEvent::CursorMoved => this.update_suggestions(id, cx),
                    },
                );
                ChatPane {
                    composer,
                    _subscription: subscription,
                    suggestions: None,
                    anchors: Default::default(),
                    surface_bounds: Default::default(),
                    reset_context: false,
                    model_bounds: Default::default(),
                    access: ChatAccess::ReadOnly,
                    turn: None,
                    expanded_work: HashSet::new(),
                    expanded_files: HashSet::new(),
                    scroll: ChatScroll::new(),
                    first_turn: 0,
                    visualization_memory: Default::default(),
                    artifacts: Default::default(),
                    saved_board: self
                        .snapshot
                        .chat(id)
                        .map(saved_chat_board)
                        .unwrap_or_default(),
                    copied: None,
                    _copy_feedback: None,
                    error: None,
                }
            });
        }
    }

    pub(super) fn new_session(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.settings.new_session_mode {
            NewSessionMode::Terminal => self.open_terminal_tab_in_project(window, cx),
            NewSessionMode::Chat => self.new_chat(window, cx),
        }
    }

    pub(super) fn new_project_session(
        &mut self,
        id: Uuid,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.settings.new_session_mode {
            NewSessionMode::Terminal => self.open_project_tab(id, window, cx),
            NewSessionMode::Chat => self.open_chat(id, window, cx),
        }
    }

    pub(super) fn new_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.snapshot.selected_project_id.unwrap_or_else(|| {
            let root = self.home_folder();
            let name = super::spaces::space_name(&root, self.home_directory.as_deref());
            self.snapshot.add_space(&root, name)
        });
        self.open_chat(id, window, cx);
    }

    pub(super) fn open_chat(&mut self, project: Uuid, window: &mut Window, cx: &mut Context<Self>) {
        let Some(folder) = self
            .snapshot
            .project(project)
            .and_then(|p| p.directory())
            .filter(|root| Path::new(root).is_dir())
            .map(str::to_string)
        else {
            self.persistence_error =
                Some("Choose an available project folder to start a chat.".into());
            cx.notify();
            return;
        };
        if self
            .snapshot
            .open_chat_in_directory(project, folder, self.settings.chat_agent)
            .is_some()
        {
            self.reconcile_terminal_views(cx);
            self.show_terminal_tab(window, cx);
        }
    }

    /// Start a separate read-only draft beside the source's project. Do not
    /// inherit a thread, the original agent's access level, or its history.
    pub(in crate::ui) fn draft_from_visual(
        &mut self,
        owner: Uuid,
        agent: ChatAgent,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if text.is_empty() || text.len() > MAX_PROMPT_BYTES {
            return false;
        }
        let Some(project) = self.snapshot.project_for_session(owner) else {
            return false;
        };
        let Some(folder) = project
            .terminal_sessions()
            .find(|s| s.id == owner)
            .map(|s| s.working_directory.clone())
            .filter(|path| Path::new(path).is_dir())
        else {
            return false;
        };
        let Some(id) = self
            .snapshot
            .open_chat_in_directory(project.id, folder, agent)
        else {
            return false;
        };
        self.reconcile_terminal_views(cx);
        self.show_terminal_tab(window, cx);
        self.append_chat_draft(id, text, cx)
    }

    pub(super) fn split_chat_for(
        &mut self,
        session: Uuid,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use crate::domain::workspace::PaneSplitDirection;
        if !self.snapshot.select_terminal_global(session) {
            return;
        }
        let parent = self
            .snapshot
            .chat(session)
            .map(|c| (c.agent, c.model.clone(), c.effort));
        self.capture_selected_working_directory(cx);
        if let Some(chat) = self
            .snapshot
            .split_selected_terminal(PaneSplitDirection::Right)
        {
            // Convert the new leaf before reconciling, so no PTY is created.
            let (agent, model, effort) = parent.unwrap_or((self.settings.chat_agent, None, None));
            self.snapshot.initialize_chat(chat, agent);
            if let Some(side) = self.snapshot.chat_mut(chat) {
                side.model = model;
                side.effort = effort;
            }
            self.reconcile_terminal_views(cx);
            self.show_terminal_tab(window, cx);
        }
    }

    /// A blank new-session page can become a terminal in place. A typed
    /// draft stays open when starting a terminal alongside it.
    fn launch_terminal(
        &mut self,
        id: Uuid,
        agent: Option<ChatAgent>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(pane) = self.chats.get(&id) else {
            return;
        };
        let Some(project) = self.snapshot.project_for_session(id).map(|p| p.id) else {
            return;
        };
        let Some(chat) = self.snapshot.chat(id) else {
            return;
        };
        let target = if pane.composer.read(cx).text().is_empty() && chat.is_draft() {
            let Some(session) = self.snapshot.session_mut(id) else {
                return;
            };
            session.chat = None;
            session.title = "Terminal".into();
            self.snapshot.select_terminal_global(id);
            id
        } else {
            let Some((_, target)) = self.snapshot.open_tab_in_project(project, true) else {
                return;
            };
            target
        };
        self.reconcile_terminal_views(cx);
        if let Some(agent) = agent
            && let Some(terminal) = self.terminals.get(&target)
            && !terminal.update(cx, |term, cx| term.run_command(agent.kind().cli_name(), cx))
        {
            self.persistence_error =
                Some(format!("Could not start {} in the terminal.", agent.label()).into());
        }
        self.show_terminal_tab(window, cx);
    }

    fn send_chat(&mut self, id: Uuid, cx: &mut Context<Self>) {
        let Some(pane) = self.chats.get_mut(&id) else {
            return;
        };
        if pane.running() {
            return;
        }
        let prompt = pane.composer.read(cx).text().trim().to_owned();
        if prompt.is_empty() {
            return;
        }
        let Some(session) = self.snapshot.session_mut(id) else {
            return;
        };
        let Some(chat) = session.chat.as_mut() else {
            return;
        };
        if !pane.reset_context && chat.missing_thread() {
            pane.error =
                Some("This agent did not return a session ID. Open a new chat to continue.".into());
            cx.notify();
            return;
        }
        let request = ChatRequest {
            prompt: prompt.clone(),
            directory: session.working_directory.clone().into(),
            agent: chat.agent,
            access: pane.access,
            thread: if pane.reset_context {
                None
            } else {
                chat.thread_id
            },
            model: chat.model.clone(),
            effort: chat.effort,
        };
        let (ready, baseline) = async_channel::bounded(1);
        let comparison = self.diff_view.update(cx, |view, cx| {
            view.mark_turn_started(
                id,
                request.directory.clone(),
                chat.agent.label().to_owned(),
                Some(ready),
                cx,
            )
        });
        let (job, events) = match chat::start(request, baseline) {
            Ok(started) => started,
            Err(error) => {
                self.diff_view
                    .update(cx, |view, _| view.mark_turn_finished(id));
                pane.error = Some(format!("{error:#}"));
                cx.notify();
                return;
            }
        };
        if chat.is_draft() && session.agent_task_title.is_none() {
            session.agent_task_title = Some(chat_title(&prompt));
        }
        if pane.reset_context {
            chat.thread_id = None;
            pane.artifacts = Default::default();
            pane.saved_board.clear();
        }
        chat.turns.push_back(Arc::new(ChatTurn {
            context_reset: std::mem::take(&mut pane.reset_context),
            work: None,
            timestamp: unix_now(),
            model: chat.model.clone(),
            effort: chat.effort,
            prompt,
            reply: String::new(),
            error: Some("This turn was interrupted.".into()),
        }));
        pane.composer
            .update(cx, |input, cx| input.set_text(String::new(), cx));
        pane.scroll.sync_count(chat.turns.len());
        let reader = cx.spawn(async move |this, cx| {
            let result = loop {
                let Ok(event) = events.recv().await else {
                    break Err("The chat worker stopped unexpectedly.".to_owned());
                };
                // Coalesce rapid deltas into one layout per frame.
                let mut batch = vec![event];
                while batch.len() < 128
                    && let Ok(event) = events.try_recv()
                {
                    batch.push(event);
                }
                match this.update(cx, |this, cx| this.consume_chat_events(id, batch, cx)) {
                    Ok(Some(result)) => break result,
                    Ok(None) => {
                        Timer::after(Duration::from_millis(24)).await;
                    }
                    Err(_) => return,
                }
            };
            let Ok(started) = this.update(cx, |this, cx| {
                this.diff_view
                    .update(cx, |view, _| view.mark_turn_finished(id));
                let Some(turn) = this.chats.get_mut(&id).and_then(|pane| pane.turn.as_mut()) else {
                    return false;
                };
                turn.work.duration = turn.started.elapsed().as_secs();
                if !turn.job.started() {
                    return false;
                }
                turn.activity = "Checking changes".into();
                if this.chat_visible(id) {
                    cx.notify();
                }
                true
            }) else {
                return;
            };
            let changes = if started {
                comparison.recv().await.ok()
            } else {
                None
            };
            let _ = this.update(cx, |this, cx| {
                this.finish_chat(id, result.err(), changes, cx)
            });
        });
        pane.turn = Some(LiveTurn {
            job,
            _reader: reader,
            started: Instant::now(),
            work: ChatWork::default(),
            activity: "Thinking".into(),
            reply: String::new(),
        });
        pane.error = None;
        self.trim_chat_history();
        self.publish_agent_activity(id, cx);
        self.persist(cx);
    }

    fn trim_chat_history(&mut self) {
        let removed = self
            .snapshot
            .trim_chat_history(|id| self.chats.get(&id).is_some_and(ChatPane::running));
        for (id, count) in removed {
            let Some(pane) = self.chats.get_mut(&id) else {
                continue;
            };
            pane.first_turn += count;
            pane.expanded_files.retain(|key| key.1 >= pane.first_turn);
            pane.expanded_work.retain(|key| key.1 >= pane.first_turn);
            let list = &pane.scroll.0;
            list.splice(0..count.min(list.item_count()), 0);
        }
    }

    fn chat_visible(&self, id: Uuid) -> bool {
        self.window_is_active && self.visible_surfaces.contains(&id)
    }

    fn consume_chat_events(
        &mut self,
        id: Uuid,
        events: Vec<ChatEvent>,
        cx: &mut Context<Self>,
    ) -> Option<Result<(), String>> {
        let Some(pane) = self.chats.get_mut(&id) else {
            return Some(Ok(()));
        };
        let Some(turn) = pane.turn.as_mut() else {
            return Some(Ok(()));
        };
        let mut got_id = false;
        let mut finished = None;
        for event in events {
            match event {
                ChatEvent::Thread(thread) => {
                    if let Some(chat) = self.snapshot.chat_mut(id) {
                        chat.thread_id = Some(thread);
                        got_id = true;
                    }
                }
                ChatEvent::Activity(activity) => {
                    turn.work.record(activity, activity.label());
                    turn.activity = activity.label().into();
                }
                ChatEvent::Working => turn.activity = "Working".into(),
                ChatEvent::Update(note) => {
                    turn.work.record(StepKind::Update, &note);
                    turn.activity = "Working".into();
                }
                ChatEvent::Plan(plan) => turn.work.plan = (plan.total > 0).then_some(plan),
                ChatEvent::Subagents(progress) => turn.work.subagents = Some(progress),
                ChatEvent::Text(text) => {
                    if turn.reply.is_empty() {
                        turn.activity = "Responding".into();
                    }
                    turn.reply.push_str(&text);
                }
                ChatEvent::Finished(result) => {
                    finished = Some(result);
                    break;
                }
            }
        }
        pane.scroll.follow_latest();
        if got_id {
            self.persist(cx);
        } else if self.chat_visible(id) {
            cx.notify();
        }
        finished
    }

    fn finish_chat(
        &mut self,
        id: Uuid,
        error: Option<String>,
        changes: Option<ChatChanges>,
        cx: &mut Context<Self>,
    ) {
        let Some(pane) = self.chats.get_mut(&id) else {
            return;
        };
        let Some(turn) = pane.turn.take() else {
            return;
        };
        let mut artifacts = Vec::new();
        if let Some(chat) = self.snapshot.chat_mut(id)
            && let Some(last) = chat.turns.back_mut()
        {
            let last = Arc::make_mut(last);
            last.reply = turn.reply;
            last.error = error;
            use crate::domain::chat::visualize::{self, Part};
            let continued_artifact = pane.artifacts.open() && visualize::possible(&last.reply);
            last.work = Some(ChatWork {
                changes,
                continued_artifact,
                visualization_thread: if chat.agent == ChatAgent::Codex
                    && crate::domain::chat::visualize::possible(&last.reply)
                {
                    chat.thread_id
                } else {
                    None
                },
                ..turn.work
            });
            if last.error.is_none() {
                for part in visualize::reply_parts(chat.agent, &last.prompt, &last.reply, false) {
                    if let Part::Visual(visual) = part
                        && visualize::uses_canvas(&last.prompt, continued_artifact || visual.canvas)
                    {
                        artifacts.push((visual, chat.thread_id));
                    }
                }
            }
        }
        pane.scroll.follow_latest();
        for (visual, thread) in artifacts {
            self.show_chat_artifact(id, visual, thread, Delivery::Agent, cx);
        }
        self.trim_chat_history();
        self.publish_agent_activity(id, cx);
        self.persist(cx);
    }

    fn chat_insert(id: Uuid, cx: &Context<Self>) -> crate::ui::visualization::InsertDraft {
        let workspace = cx.weak_entity();
        std::rc::Rc::new(move |text, window, cx| {
            workspace
                .update(cx, |view, cx| {
                    if view.snapshot.chat(id).is_none() || !view.append_chat_draft(id, text, cx) {
                        return false;
                    }
                    view.open_pane(id, window, cx);
                    true
                })
                .unwrap_or(false)
        })
    }

    fn reopen_chat_board(&mut self, id: Uuid, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pane) = self.chats.get_mut(&id) else {
            return;
        };
        if pane.artifacts.target(cx).is_some() {
            pane.artifacts.reveal(cx);
        } else {
            pane.artifacts.restore(
                &mut pane.saved_board,
                None,
                Some(Self::chat_insert(id, cx)),
                cx,
            );
        }
        self.pending_artifact_tabs.insert(id);
        self.focus_terminal(id, window, cx);
        cx.notify();
    }

    fn show_chat_artifact(
        &mut self,
        id: Uuid,
        mut visual: crate::domain::chat::visualize::Visual,
        thread: Option<Uuid>,
        delivery: Delivery,
        cx: &mut Context<Self>,
    ) {
        if !self
            .snapshot
            .chat(id)
            .is_some_and(|c| c.agent == ChatAgent::Codex || visual.source.embedded())
        {
            return;
        }
        let Some(pane) = self.chats.get_mut(&id) else {
            return;
        };
        if visual.title == "Visualization" {
            visual.title = "Artifact".into();
        }
        let insert = Some(Self::chat_insert(id, cx));
        pane.artifacts.restore(
            &mut pane.saved_board,
            Some(&visual.title),
            insert.clone(),
            cx,
        );
        let target = ArtifactTarget { thread, visual };
        pane.artifacts.present(target, delivery, insert, cx);
        self.pending_artifact_tabs.insert(id);
        pane.scroll.follow_latest();
        cx.notify();
    }

    fn cancel_chat(&mut self, id: Uuid, cx: &mut Context<Self>) {
        if let Some(turn) = self.chats.get_mut(&id).and_then(|p| p.turn.as_mut()) {
            turn.activity = "Stopping".into();
            turn.job.stop();
            cx.notify();
        }
    }

    /// The picker and drag-and-drop both insert file references as text.
    /// No file contents are read and the user still chooses when to send.
    pub(super) fn insert_chat_paths(
        &self,
        id: Uuid,
        paths: &[std::path::PathBuf],
        cx: &mut Context<Self>,
    ) {
        let Some(pane) = self.chats.get(&id) else {
            return;
        };
        let Some(session) = self.snapshot.terminal_sessions().find(|s| s.id == id) else {
            return;
        };
        // The file tree resolves aliases such as /var -> /private/var.
        // Preserve the user's spelling when the path already matches.
        let directory = Path::new(&session.working_directory);
        let canonical = paths
            .iter()
            .any(|p| !p.starts_with(directory))
            .then(|| directory.canonicalize().ok())
            .flatten();
        let mut references = String::new();
        for path in paths {
            let short = path
                .strip_prefix(directory)
                .ok()
                .or_else(|| path.strip_prefix(canonical.as_ref()?).ok())
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(path);
            if !references.is_empty() {
                references.push(' ');
            }
            references.push_str(&format!("@{:?}", short.to_string_lossy()));
            if references.len() > MAX_PROMPT_BYTES {
                break;
            }
        }
        if !references.is_empty() {
            pane.composer
                .update(cx, |input, cx| input.insert_references(&references, cx));
        }
    }

    /// Populate the editor, never send automatically.
    pub(super) fn append_chat_draft(&self, id: Uuid, text: &str, cx: &mut Context<Self>) -> bool {
        let Some(pane) = self.chats.get(&id) else {
            return false;
        };
        pane.composer
            .update(cx, |input, cx| input.append_text(text, cx))
    }

    pub(super) fn handle_chat_menu_key(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        use super::{ContextMenuKind, ContextMenuState};
        if !matches!(key, "up" | "down" | "enter" | "return") {
            return false;
        }
        let Some(ContextMenuState {
            kind:
                ContextMenuKind::Chat {
                    session_id,
                    menu,
                    keyboard,
                    ..
                },
            ..
        }) = self.context_menu.as_ref()
        else {
            return false;
        };
        let entries = self.chat_choices(*session_id, *menu);
        let options: Vec<_> = entries
            .iter()
            .enumerate()
            .filter_map(|(i, row)| {
                row.as_ref()
                    .map(|(item, action)| (i, item.checked, *action))
            })
            .collect();
        if options.is_empty() {
            return false;
        }
        let selected = keyboard
            .and_then(|current| options.iter().position(|(i, _, _)| *i == current))
            .or_else(|| options.iter().position(|(_, checked, _)| *checked));
        let n = options.len();
        let next = match key {
            "up" => (selected.unwrap_or(0) + n - 1) % n,
            "down" => (selected.unwrap_or(n - 1) + 1) % n,
            _ => {
                self.run_context_menu_action(options[selected.unwrap_or(0)].2, window, cx);
                return true;
            }
        };
        if let Some(ContextMenuState {
            kind: ContextMenuKind::Chat {
                keyboard, scroll, ..
            },
            ..
        }) = &mut self.context_menu
        {
            let index = options[next].0;
            *keyboard = Some(index);
            // The shared panel's first child draws the rim.
            scroll.scroll_to_item(index + 1);
            cx.notify();
        }
        true
    }

    pub(super) fn chat_choices(
        &self,
        id: Uuid,
        menu: ChatMenu,
    ) -> Vec<Option<(MenuRow, ContextMenuAction)>> {
        if self.snapshot.chat(id).is_none() {
            return vec![];
        }
        let entry = |row: MenuRow, choice| Some((row, ContextMenuAction::Chat(choice)));
        match menu {
            ChatMenu::Permissions => [ChatAccess::ReadOnly, ChatAccess::Edit]
                .into_iter()
                .map(|access| {
                    entry(
                        MenuRow::new(access.label())
                            .icon(match access {
                                ChatAccess::ReadOnly => "chrome-icons/shield.svg",
                                ChatAccess::Edit => "chrome-icons/pencil.svg",
                            })
                            .checked(self.chats.get(&id).is_some_and(|p| p.access == access)),
                        ChatChoice::Access(access),
                    )
                })
                .collect(),
            ChatMenu::Terminal => ChatAgent::ALL
                .into_iter()
                .map(|agent| {
                    entry(
                        MenuRow::new(format!("Run {} in terminal", agent.label()))
                            .agent(agent.label()),
                        ChatChoice::Terminal(agent),
                    )
                })
                .collect(),
            ChatMenu::Project => {
                let mut rows: Vec<_> = self
                    .snapshot
                    .projects
                    .iter()
                    .map(|project| {
                        entry(
                            MenuRow::new(project.name.clone()).space().checked(
                                self.snapshot
                                    .project_for_session(id)
                                    .is_some_and(|p| p.id == project.id),
                            ),
                            ChatChoice::Project(project.id),
                        )
                    })
                    .collect();
                rows.push(None);
                rows.push(entry(
                    MenuRow::new("Choose folder…").icon("chrome-icons/folder-plus.svg"),
                    ChatChoice::OpenFolder,
                ));
                rows
            }
        }
    }

    pub(super) fn choose_chat(
        &mut self,
        id: Uuid,
        choice: ChatChoice,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(pane) = self.chats.get_mut(&id) else {
            return;
        };
        let Some(chat) = self.snapshot.chat_mut(id) else {
            return;
        };
        if pane.running() {
            return;
        }
        match choice {
            ChatChoice::Agent(agent) => {
                if chat.agent != agent {
                    let new_chat = !chat.is_draft();
                    if !new_chat {
                        chat.agent = agent;
                        chat.model = None;
                        chat.effort = None;
                        pane.suggestions = None;
                        pane.access = ChatAccess::ReadOnly;
                    }
                    self.settings.chat_agent = agent;
                    self.persist_settings(cx);
                    if new_chat {
                        if let Some(project) = self.snapshot.project_for_session(id).map(|p| p.id) {
                            self.open_chat(project, window, cx);
                        }
                        return;
                    }
                    self.persist(cx);
                }
            }
            ChatChoice::Access(mode) => pane.access = mode,
            ChatChoice::Terminal(agent) => {
                self.launch_terminal(id, Some(agent), window, cx);
                return;
            }
            ChatChoice::Project(project) => self.move_chat_draft(id, project, window, cx),
            ChatChoice::OpenFolder => self.choose_project_folder(Some(id), window, cx),
        }
        self.focus_selected_terminal(window, cx);
        cx.notify();
    }

    pub(super) fn move_chat_draft(
        &mut self,
        id: Uuid,
        project: Uuid,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(chat) = self
            .snapshot
            .chat(id)
            .filter(|chat| chat.is_draft())
            .cloned()
        else {
            return;
        };
        if self
            .snapshot
            .project_for_session(id)
            .is_some_and(|p| p.id == project)
        {
            return;
        }
        let Some(directory) = self
            .snapshot
            .project(project)
            .and_then(|p| p.directory())
            .filter(|root| Path::new(root).is_dir())
            .map(str::to_owned)
        else {
            self.persistence_error = Some("This project folder is unavailable.".into());
            cx.notify();
            return;
        };
        let Some(pane) = self.chats.get(&id) else {
            return;
        };
        let draft = pane.composer.read(cx).text().to_owned();
        // Move only the unsent draft. Never transplant a provider thread
        // to a directory outside the project it was created in.
        if let Some(new_id) = self
            .snapshot
            .open_chat_in_directory(project, directory, chat.agent)
        {
            if let Some(new_chat) = self.snapshot.chat_mut(new_id) {
                new_chat.model = chat.model;
                new_chat.effort = chat.effort;
            }
            self.snapshot.close_terminal(id);
            self.snapshot.select_terminal_global(new_id);
            self.reconcile_terminal_views(cx);
            self.chats[&new_id]
                .composer
                .update(cx, |editor, cx| editor.set_text(draft, cx));
            self.show_terminal_tab(window, cx);
        }
    }
}
