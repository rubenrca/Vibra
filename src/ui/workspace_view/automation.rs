use std::time::{Duration, Instant};

use gpui::Context;
use uuid::Uuid;

use crate::infrastructure::automation::{
    AgentAttention, AgentKind, AgentRuntimeState, AutomationCommand, AutomationIncoming,
    AutomationResponse,
};
use crate::infrastructure::notifications::{
    AgentActivitySnapshot, AgentNotificationDelivery, agent_notification_copy, should_notify_agent,
};
use crate::ports::terminal::{
    TerminalAgentKindSource, TerminalAgentPresence, TerminalAgentStateSource,
};

use super::{WorkspaceSection, WorkspaceView};

const HOOK_OBSERVATION_TTL: Duration = Duration::from_secs(15 * 60);
/// A program may notify on every redraw; one notification per pane at most this often.
const AGENT_NOTIFICATION_REQUEST_INTERVAL: Duration = Duration::from_secs(3);
const MAX_NOTIFICATION_TITLE_CHARS: usize = 80;
const MAX_NOTIFICATION_BODY_CHARS: usize = 240;

#[derive(Clone)]
pub(super) struct HookAgentPresence {
    kind: Option<AgentKind>,
    state: AgentRuntimeState,
    attention: Option<AgentAttention>,
    model: Option<String>,
    session_id: Option<String>,
    observed_at: Instant,
}

pub(super) struct ResolvedAgentPresence {
    pub(super) kind: String,
    pub(super) state: AgentRuntimeState,
    pub(super) attention: Option<AgentAttention>,
    pub(super) model: Option<String>,
    kind_source: &'static str,
    state_source: &'static str,
    process_id: Option<u32>,
    pub(super) session_id: Option<String>,
}

fn turn_started(previous: Option<AgentRuntimeState>, current: AgentRuntimeState) -> bool {
    current == AgentRuntimeState::Working
        && matches!(previous, None | Some(AgentRuntimeState::Idle))
}

/// Program-supplied notification text on one line, without controls or the
/// invisible and bidirectional formatting characters that could disguise it.
fn notification_text(text: &str, limit: usize) -> String {
    let visible: String = text
        .chars()
        .filter(|ch| {
            !matches!(
                ch,
                '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}'
                    | '\u{feff}'
            )
        })
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .collect();
    let line = visible.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= limit {
        return line;
    }
    let mut truncated: String = line.chars().take(limit.saturating_sub(1)).collect();
    truncated.push('…');
    truncated
}

fn agent_runtime_state_label(state: AgentRuntimeState) -> &'static str {
    match state {
        AgentRuntimeState::Idle => "idle",
        AgentRuntimeState::Working => "working",
        AgentRuntimeState::Waiting => "waiting",
    }
}

/// Activity comes from the agent's own status report (OSC 7501) first, then
/// from matching, unexpired hooks, then from heuristics. Process and program
/// identity win over hooks. A hook anchored to a live agent never expires:
/// long turns and idle sessions emit no hook events, and screen heuristics
/// must not take over.
fn resolve_agent_presence(
    detected: Option<&TerminalAgentPresence>,
    hook: Option<&HookAgentPresence>,
    now: Instant,
) -> Option<ResolvedAgentPresence> {
    let anchored = detected.is_some_and(|detected| {
        matches!(
            detected.kind_source,
            TerminalAgentKindSource::Process | TerminalAgentKindSource::Program
        )
    });
    let hook = hook
        .filter(|presence| {
            anchored || now.duration_since(presence.observed_at) <= HOOK_OBSERVATION_TTL
        })
        .filter(|hook| {
            !anchored
                || hook.kind.is_none_or(|kind| {
                    detected.is_some_and(|detected| {
                        detected.kind.eq_ignore_ascii_case(kind.display_name())
                    })
                })
        });
    let terminal_kind = detected.map(|presence| (presence.kind.as_str(), presence.kind_source));
    let (kind, kind_source) = match (terminal_kind, hook.and_then(|presence| presence.kind)) {
        (Some((kind, TerminalAgentKindSource::Process)), _) => (kind.to_owned(), "process"),
        (Some((kind, TerminalAgentKindSource::Program)), _) => (kind.to_owned(), "program"),
        (_, Some(kind)) => (kind.display_name().to_owned(), "hook"),
        (Some((kind, TerminalAgentKindSource::Title)), _) => (kind.to_owned(), "title"),
        (Some((kind, TerminalAgentKindSource::Screen)), _) => (kind.to_owned(), "screen"),
        (None, None) => return None,
    };
    let program =
        detected.filter(|detected| detected.state_source == TerminalAgentStateSource::Program);
    let (state, state_source, attention) = if let Some(program) = program {
        // A hook may name the reason more precisely than the report did
        // (a plan to approve rather than a bare block).
        let attention = match program.attention {
            Some(AgentAttention::Notification) | None
                if program.state == AgentRuntimeState::Waiting =>
            {
                hook.filter(|hook| hook.state == AgentRuntimeState::Waiting)
                    .and_then(|hook| hook.attention)
                    .or(program.attention)
            }
            attention => attention,
        };
        (program.state, "program", attention)
    } else if let Some(hook) = hook {
        (hook.state, "hook", hook.attention)
    } else {
        (detected?.state, "heuristic", None)
    };
    Some(ResolvedAgentPresence {
        kind,
        state,
        attention,
        model: hook.and_then(|presence| presence.model.clone()),
        kind_source,
        state_source,
        process_id: detected.and_then(|presence| presence.process_id),
        session_id: hook.and_then(|presence| presence.session_id.clone()),
    })
}

impl WorkspaceView {
    pub(super) fn start_automation(&mut self, cx: &mut Context<Self>) {
        match super::AutomationServer::start() {
            Ok(server) => {
                let requests = server.receiver();
                let task = cx.spawn(async move |this, cx| {
                    while let Ok(request) = requests.recv().await {
                        if this
                            .update(cx, |this, cx| this.handle_automation_request(request, cx))
                            .is_err()
                        {
                            break;
                        }
                    }
                });
                self.automation = Some((server, task));
            }
            Err(error) => {
                self.persistence_error
                    .get_or_insert_with(|| format!("Local automation unavailable: {error}").into());
            }
        }
    }

    pub(super) fn handle_automation_request(
        &mut self,
        request: AutomationIncoming,
        cx: &mut Context<Self>,
    ) {
        let pane_id = request.envelope.pane_id;
        let authorized = self
            .automation_tokens
            .get(&pane_id)
            .is_some_and(|token| *token == request.envelope.token);
        if !authorized {
            let _ = request
                .response
                .send(AutomationResponse::failure("invalid or expired capability"));
            return;
        }

        let changed = match request.envelope.command {
            AutomationCommand::PublishVisual { publication } => {
                // The envelope authenticates a single pane. There is no agent
                // name, file path, follow-up or state query in this protocol.
                let response = match (self.terminals.get(&pane_id), publication.into_visual()) {
                    (Some(terminal), Ok(visual)) => {
                        terminal.update(cx, |terminal, cx| terminal.publish_visual(visual, cx));
                        AutomationResponse::success("Published in Vibra")
                    }
                    (None, _) => AutomationResponse::failure("Terminal no longer available"),
                    (_, Err(error)) => AutomationResponse::failure(error.to_string()),
                };
                let _ = request.response.send(response);
                return;
            }
            AutomationCommand::SetAgentState { state } => {
                self.set_hook_agent_presence(pane_id, None, state, None, None, None);
                true
            }
            AutomationCommand::SetAgentPresence {
                task_title,
                kind,
                state,
                attention,
                model,
                session_id,
                visualization,
            } => {
                if kind == AgentKind::Codex
                    && state != AgentRuntimeState::Waiting
                    && let Some(thread) = session_id
                        .as_deref()
                        .and_then(|id| Uuid::parse_str(id).ok())
                    && let Some(terminal) = self.terminals.get(&pane_id)
                {
                    // Even a prompt containing only an attachment starts a
                    // new turn, so clearing a previous offer cannot rely on a title.
                    let results = visualization
                        .map(|artifact| {
                            artifact.frames(thread, &terminal.read(cx).current_working_directory())
                        })
                        .unwrap_or_default();
                    terminal.update(cx, |terminal, cx| {
                        let mut delivered = false;
                        for target in results {
                            if state == AgentRuntimeState::Idle || target.live_edit() {
                                terminal.set_codex_result(Some(thread), Some(target), cx);
                                delivered = true;
                            }
                        }
                        if !delivered {
                            terminal.set_codex_result(Some(thread), None, cx);
                        }
                    });
                } else if kind != AgentKind::Codex
                    && let Some(thread) =
                        session_id.as_deref().and_then(|s| Uuid::parse_str(s).ok())
                    && let Some(terminal) = self.terminals.get(&pane_id)
                {
                    terminal.update(cx, |terminal, cx| {
                        terminal.track_agent_board(kind, thread, cx)
                    });
                }
                self.set_hook_agent_presence(
                    pane_id,
                    Some(kind),
                    state,
                    attention,
                    model,
                    session_id,
                );
                if let Some(title) = task_title
                    && self.snapshot.update_agent_task_title(pane_id, &title)
                {
                    self.persist(cx);
                }
                true
            }
            AutomationCommand::ClearAgentPresence { session_id } => {
                let clear = self
                    .hook_agent_presence
                    .get(&pane_id)
                    .is_none_or(|presence| {
                        session_id.is_none() || presence.session_id.as_ref() == session_id.as_ref()
                    });
                if clear {
                    self.hook_agent_presence.remove(&pane_id);
                    if let Some(terminal) = self.terminals.get(&pane_id) {
                        terminal
                            .update(cx, |terminal, cx| terminal.set_codex_result(None, None, cx));
                    }
                }
                clear
            }
        };
        if changed {
            self.publish_agent_activity(pane_id, cx);
            cx.notify();
        }
        let _ = request.response.send(AutomationResponse::success(
            self.agent_status_value(pane_id),
        ));
    }

    fn set_hook_agent_presence(
        &mut self,
        pane_id: Uuid,
        kind: Option<AgentKind>,
        state: AgentRuntimeState,
        attention: Option<AgentAttention>,
        model: Option<String>,
        session_id: Option<String>,
    ) {
        let now = Instant::now();
        let session_changed = self
            .hook_agent_presence
            .get(&pane_id)
            .and_then(|presence| presence.session_id.as_deref())
            .zip(session_id.as_deref())
            .is_some_and(|(previous, current)| previous != current);
        let entry = self
            .hook_agent_presence
            .entry(pane_id)
            .or_insert_with(|| HookAgentPresence {
                kind: None,
                state,
                attention: None,
                model: None,
                session_id: None,
                observed_at: now,
            });
        if kind.is_some() {
            entry.kind = kind;
        }
        entry.state = state;
        entry.attention = attention;
        if model.is_some() || session_changed {
            entry.model = model;
        }
        if session_id.is_some() {
            entry.session_id = session_id;
        }
        entry.observed_at = now;
    }

    pub(super) fn resolved_agent_presence(&self, pane_id: Uuid) -> Option<ResolvedAgentPresence> {
        let chat = self
            .chats
            .get(&pane_id)
            .and_then(|_| self.snapshot.chat(pane_id));
        self.presence_for(pane_id, chat)
    }

    pub(super) fn presence_for(
        &self,
        pane_id: Uuid,
        chat: Option<&crate::domain::chat::ChatSession>,
    ) -> Option<ResolvedAgentPresence> {
        if let Some(chat) = chat
            && let Some(pane) = self.chats.get(&pane_id)
        {
            if chat.turns.is_empty() {
                return None;
            }
            return Some(ResolvedAgentPresence {
                kind: chat.agent.label().into(),
                state: if pane.running() {
                    AgentRuntimeState::Working
                } else {
                    AgentRuntimeState::Idle
                },
                attention: None,
                model: chat.model.clone(),
                kind_source: "chat",
                state_source: "chat",
                process_id: None,
                session_id: chat.thread_id.map(|id| id.to_string()),
            });
        }
        resolve_agent_presence(
            self.agent_presence.get(&pane_id),
            self.hook_agent_presence.get(&pane_id),
            Instant::now(),
        )
    }

    fn agent_status_value(&self, pane_id: Uuid) -> serde_json::Value {
        let presence = self.resolved_agent_presence(pane_id);
        let attention = presence
            .as_ref()
            .and_then(|presence| presence.attention)
            .map(AgentAttention::label);
        serde_json::json!({
            "kind": presence.as_ref().map(|presence| presence.kind.as_str()),
            "state": presence.as_ref().map(|presence| agent_runtime_state_label(presence.state)),
            "attention": attention,
            "model": presence.as_ref().and_then(|presence| presence.model.as_deref()),
            "kindSource": presence.as_ref().map(|presence| presence.kind_source),
            "stateSource": presence.as_ref().map(|presence| presence.state_source),
            "source": presence.as_ref().map(|presence| presence.state_source),
            "processId": presence.as_ref().and_then(|presence| presence.process_id),
            "sessionId": presence.as_ref().and_then(|presence| presence.session_id.as_deref()),
        })
    }

    /// OSC 9 / OSC 777 from an agent Vibra only infers from its screen. Its
    /// own words are the best sign that it finished or needs the user. Agents
    /// that report their status or run hooks are announced by their state
    /// changes, and other programs' notifications are not agent news.
    pub(super) fn handle_agent_notification_request(
        &mut self,
        pane_id: Uuid,
        title: &str,
        body: &str,
        cx: &mut Context<Self>,
    ) {
        if !self.settings.agent_notifications {
            return;
        }
        let Some(presence) = self.resolved_agent_presence(pane_id) else {
            return;
        };
        if presence.state_source != "heuristic"
            || (self.window_is_active && self.session_is_selected(pane_id, cx))
        {
            return;
        }
        let now = Instant::now();
        if self
            .agent_notification_requests
            .get(&pane_id)
            .is_some_and(|last| now.duration_since(*last) < AGENT_NOTIFICATION_REQUEST_INTERVAL)
        {
            return;
        }
        self.agent_notification_requests.insert(pane_id, now);
        if self.window_is_active {
            crate::infrastructure::notifications::play_completion_sound();
            return;
        }
        let title = notification_text(title, MAX_NOTIFICATION_TITLE_CHARS);
        let body = notification_text(body, MAX_NOTIFICATION_BODY_CHARS);
        let (title, body) = match (title.is_empty(), body.is_empty()) {
            (_, true) => (presence.kind.clone(), title),
            (true, false) => (presence.kind.clone(), body),
            (false, false) => (title, body),
        };
        let body = if body.is_empty() {
            "The agent asked for your attention.".to_owned()
        } else {
            body
        };
        crate::infrastructure::notifications::deliver(
            &title,
            &body,
            &format!("vibra.agent.{pane_id}"),
        );
    }

    fn session_is_selected(&self, pane_id: Uuid, cx: &Context<Self>) -> bool {
        self.workspace_section == WorkspaceSection::Workspace
            && !self.review_covers_terminal(cx)
            && self
                .snapshot
                .selected_session()
                .is_some_and(|session| session.id == pane_id)
    }

    /// An agent going from idle (or absent) to working starts a new turn:
    /// freeze the tree so the Git panel can show what this turn changes.
    /// Waiting → working is the same turn resuming after a prompt.
    fn track_terminal_turn(
        &self,
        pane_id: Uuid,
        previous: Option<&AgentActivitySnapshot>,
        current: Option<&AgentActivitySnapshot>,
        cx: &mut Context<Self>,
    ) {
        // Chat owns the exact lifetime of its worker. For an interactive CLI
        // the equivalent boundaries are the agent's Working and Idle events.
        let Some(terminal) = self.terminals.get(&pane_id) else {
            return;
        };
        let previous = previous.map(|state| state.state);
        if let Some(current) = current
            && turn_started(previous, current.state)
        {
            let cwd = terminal.read(cx).current_working_directory();
            self.diff_view.update(cx, |view, cx| {
                view.mark_turn_started(pane_id, cwd, current.kind.clone(), None, cx);
            });
        } else if matches!(
            previous,
            Some(AgentRuntimeState::Working | AgentRuntimeState::Waiting)
        ) && current.is_none_or(|state| state.state == AgentRuntimeState::Idle)
        {
            self.diff_view
                .update(cx, |view, _| view.mark_turn_finished(pane_id));
        }
    }

    pub(super) fn publish_agent_activity(&mut self, pane_id: Uuid, cx: &mut Context<Self>) {
        let current = self
            .resolved_agent_presence(pane_id)
            .map(|presence| AgentActivitySnapshot {
                kind: presence.kind,
                state: presence.state,
                attention: presence.attention,
            });
        let previous = self.agent_activity_seen.get(&pane_id);
        self.track_terminal_turn(pane_id, previous, current.as_ref(), cx);
        if let Some(notification) = should_notify_agent(
            previous,
            current.as_ref(),
            self.session_is_selected(pane_id, cx),
            self.window_is_active,
            self.settings.agent_notifications,
        ) {
            match notification.delivery {
                AgentNotificationDelivery::Banner => {
                    let agent = current
                        .as_ref()
                        .or(previous)
                        .map(|snapshot| snapshot.kind.as_str())
                        .unwrap_or("Agent");
                    let (title, body) = agent_notification_copy(notification.kind, agent);
                    crate::infrastructure::notifications::deliver(
                        &title,
                        &body,
                        &format!("vibra.agent.{pane_id}"),
                    );
                }
                AgentNotificationDelivery::Sound => {
                    crate::infrastructure::notifications::play_completion_sound();
                }
            }
        }
        self.track_agent_state_since(
            pane_id,
            current
                .as_ref()
                .map(|snapshot| (snapshot.state, snapshot.attention)),
        );
        match current {
            Some(snapshot) => {
                self.agent_activity_seen.insert(pane_id, snapshot);
            }
            None => {
                self.agent_activity_seen.remove(&pane_id);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hook(observed_at: Instant) -> HookAgentPresence {
        HookAgentPresence {
            kind: Some(AgentKind::Codex),
            state: AgentRuntimeState::Waiting,
            attention: Some(AgentAttention::Permission),
            model: Some("gpt-5".into()),
            session_id: Some("session-1".into()),
            observed_at,
        }
    }

    fn detected(kind: &str, kind_source: TerminalAgentKindSource) -> TerminalAgentPresence {
        TerminalAgentPresence {
            kind: kind.into(),
            kind_source,
            state: AgentRuntimeState::Working,
            state_source: TerminalAgentStateSource::Heuristic,
            attention: None,
            process_id: Some(42),
        }
    }

    fn reported(kind: &str, state: AgentRuntimeState) -> TerminalAgentPresence {
        TerminalAgentPresence {
            state,
            state_source: TerminalAgentStateSource::Program,
            ..detected(kind, TerminalAgentKindSource::Program)
        }
    }

    #[test]
    fn program_reports_outrank_hooks_for_activity_but_keep_hook_details() {
        let now = Instant::now();
        // The hook still says Working after an interrupt; the program knows better.
        let stale = HookAgentPresence {
            state: AgentRuntimeState::Working,
            attention: None,
            ..hook(now)
        };
        let presence = resolve_agent_presence(
            Some(&reported("Codex", AgentRuntimeState::Idle)),
            Some(&stale),
            now,
        )
        .unwrap();
        assert_eq!(presence.kind_source, "program");
        assert_eq!(presence.state, AgentRuntimeState::Idle);
        assert_eq!(presence.state_source, "program");
        assert_eq!(presence.model.as_deref(), Some("gpt-5"));
        assert_eq!(presence.session_id.as_deref(), Some("session-1"));

        // A bare block takes the hook's more specific reason.
        let mut waiting = reported("Codex", AgentRuntimeState::Waiting);
        waiting.attention = Some(AgentAttention::Notification);
        let plan = HookAgentPresence {
            attention: Some(AgentAttention::Plan),
            ..hook(now)
        };
        let presence = resolve_agent_presence(Some(&waiting), Some(&plan), now).unwrap();
        assert_eq!(presence.attention, Some(AgentAttention::Plan));
        waiting.attention = Some(AgentAttention::Question);
        let presence = resolve_agent_presence(Some(&waiting), Some(&plan), now).unwrap();
        assert_eq!(presence.attention, Some(AgentAttention::Question));

        // Another agent's hook says nothing about this program.
        let presence = resolve_agent_presence(
            Some(&reported("Claude", AgentRuntimeState::Working)),
            Some(&hook(now)),
            now,
        )
        .unwrap();
        assert_eq!(presence.kind, "Claude");
        assert_eq!(presence.model, None);
    }

    #[test]
    fn notification_text_is_one_visible_bounded_line() {
        assert_eq!(
            notification_text("  Turn\ncomplete\u{202e}\u{200b}  ", 80),
            "Turn complete"
        );
        assert_eq!(notification_text("abcdef", 4), "abc…");
        assert_eq!(notification_text("\u{7}\u{1b}", 4), "");
    }

    #[test]
    fn only_idle_to_working_starts_a_turn() {
        use AgentRuntimeState::{Idle, Waiting, Working};
        assert!(turn_started(None, Working));
        assert!(turn_started(Some(Idle), Working));
        assert!(!turn_started(Some(Waiting), Working));
        assert!(!turn_started(Some(Working), Working));
        assert!(!turn_started(Some(Idle), Waiting));
    }

    #[test]
    fn matching_process_keeps_identity_and_uses_hook_activity() {
        let now = Instant::now();
        let detected = detected("codex", TerminalAgentKindSource::Process);
        let presence = resolve_agent_presence(Some(&detected), Some(&hook(now)), now).unwrap();
        assert_eq!(presence.kind, "codex");
        assert_eq!(presence.kind_source, "process");
        assert_eq!(presence.state, AgentRuntimeState::Waiting);
        assert_eq!(presence.state_source, "hook");
        assert_eq!(presence.attention, Some(AgentAttention::Permission));
        assert_eq!(presence.model.as_deref(), Some("gpt-5"));
        assert_eq!(presence.process_id, Some(42));
        assert_eq!(presence.session_id.as_deref(), Some("session-1"));
    }

    #[test]
    fn mismatched_process_discards_all_hook_metadata() {
        let now = Instant::now();
        let detected = detected("Claude", TerminalAgentKindSource::Process);
        let presence = resolve_agent_presence(Some(&detected), Some(&hook(now)), now).unwrap();
        assert_eq!(presence.kind, "Claude");
        assert_eq!(presence.kind_source, "process");
        assert_eq!(presence.state, AgentRuntimeState::Working);
        assert_eq!(presence.state_source, "heuristic");
        assert_eq!(presence.attention, None);
        assert_eq!(presence.model, None);
        assert_eq!(presence.session_id, None);
    }

    #[test]
    fn hooks_override_title_and_screen_identity() {
        let now = Instant::now();
        for source in [
            TerminalAgentKindSource::Title,
            TerminalAgentKindSource::Screen,
        ] {
            let detected = detected("Claude", source);
            let presence = resolve_agent_presence(Some(&detected), Some(&hook(now)), now).unwrap();
            assert_eq!(presence.kind, "Codex");
            assert_eq!(presence.kind_source, "hook");
            assert_eq!(presence.state_source, "hook");
        }
    }

    #[test]
    fn hook_expiry_has_an_inclusive_boundary_and_falls_back_to_detection() {
        let observed_at = Instant::now();
        let hook = hook(observed_at);
        let boundary = observed_at + HOOK_OBSERVATION_TTL;
        assert!(resolve_agent_presence(None, Some(&hook), boundary).is_some());
        let expired = boundary + Duration::from_nanos(1);
        assert!(resolve_agent_presence(None, Some(&hook), expired).is_none());
        let detected = detected("Codex", TerminalAgentKindSource::Screen);
        let presence = resolve_agent_presence(Some(&detected), Some(&hook), expired).unwrap();
        assert_eq!(presence.kind_source, "screen");
        assert_eq!(presence.state_source, "heuristic");
        assert_eq!(presence.model, None);
    }

    #[test]
    fn hooks_on_a_live_agent_process_never_expire() {
        let observed_at = Instant::now();
        let hook = hook(observed_at);
        let later = observed_at + HOOK_OBSERVATION_TTL * 4;
        let detected = detected("Codex", TerminalAgentKindSource::Process);
        let presence = resolve_agent_presence(Some(&detected), Some(&hook), later).unwrap();
        assert_eq!(presence.state, AgentRuntimeState::Waiting);
        assert_eq!(presence.state_source, "hook");
    }

    #[test]
    fn state_only_hooks_need_a_detected_identity() {
        let now = Instant::now();
        let hook = HookAgentPresence {
            kind: None,
            ..hook(now)
        };
        assert!(resolve_agent_presence(None, Some(&hook), now).is_none());
        assert!(resolve_agent_presence(None, None, now).is_none());
        let detected = detected("Claude", TerminalAgentKindSource::Process);
        let presence = resolve_agent_presence(Some(&detected), Some(&hook), now).unwrap();
        assert_eq!(presence.kind, "Claude");
        assert_eq!(presence.state, AgentRuntimeState::Waiting);
    }
}
