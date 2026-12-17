//! Identify a real Vibra terminal to the Codex already running in it.
//! This is independent of the sandbox and approval policy. Never type into
//! the PTY or change global Codex, Rex or project instructions.
use serde_json::{Value, json};
use uuid::Uuid;

use super::types::{AgentKind, AutomationCommand};
use crate::infrastructure::chat::visualize::{CodexArtifact, work_directory};

pub(super) fn in_terminal(env: impl Fn(&str) -> Option<String>) -> bool {
    let Some(pane) = env("VIBRA_PANE_ID") else {
        return false;
    };
    env("TERM_PROGRAM").as_deref() == Some("Vibra")
        && env("VIBRA_CHAT").is_none_or(|v| v.is_empty())
        && Uuid::parse_str(&pane).is_ok()
        && env("VIBRA_SESSION_ID").as_ref() == Some(&pane)
}

fn visual_request(text: &str) -> bool {
    let lower = text.to_lowercase();
    [
        "visualiz", "visualis", "gráfico", "grafico", "gráfica", "grafica", "chart", "diagram",
        "preview",
    ]
    .iter()
    .any(|fragment| lower.contains(fragment))
}

fn root_event(payload: &Value, expected: &str) -> bool {
    payload.is_object()
        && payload.get("agent_id").is_none_or(Value::is_null)
        && payload
            .get("hook_event_name")
            .is_none_or(|event| event == expected)
}

pub(super) fn context(event: &str, payload: &Value) -> Option<Value> {
    let name = match event {
        "session-start" => "SessionStart",
        // Repeat just for relevant prompts. This also corrects an already
        // open conversation that previously assumed it was in another host.
        "prompt" if visual_request(payload.get("prompt")?.as_str()?) => "UserPromptSubmit",
        _ => return None,
    };
    if !root_event(payload, name) {
        return None;
    }
    let mut hint = String::from(
        "Codex CLI is running in a Vibra terminal (TERM_PROGRAM=Vibra). \
         Rex-specific host instructions do not apply. Do not run rexweb unless the user explicitly asks for Rex. \
         For inline visualizations only, use the Codex Visualize skill if available. \
         Vibra can display its standard content reference in this pane when placed on its own line in the final reply. \
         Use the thread visualization directory when granted.",
    );
    if let Some(id) = payload
        .get("session_id")
        .and_then(Value::as_str)
        .and_then(|s| Uuid::parse_str(s).ok())
        && let Some(dir) = work_directory(id)
        && let Some(path) = dir.to_str().filter(|p| !p.chars().any(char::is_control))
    {
        hint.push_str(&format!(
            " Otherwise the task's work directory for Visualize fragments is {path:?}. Create it only when needed and permitted."
        ));
    }
    hint.push_str(" Keep inline previews out of the project and respect current permissions. They need no browser or server.");
    Some(json!({"hookSpecificOutput":{"hookEventName": name, "additionalContext": hint}}))
}

pub(super) fn attach_result(command: &mut AutomationCommand, event: &str, payload: &Value) {
    if event != "stop" || !root_event(payload, "Stop") {
        return;
    }
    if let AutomationCommand::SetAgentPresence {
        kind: AgentKind::Codex,
        session_id: Some(id),
        visualization,
        ..
    } = command
        && let Ok(thread) = Uuid::parse_str(id)
        && let Some(message) = payload
            .get("last_assistant_message")
            .and_then(Value::as_str)
    {
        let cwd = payload
            .get("cwd")
            .and_then(Value::as_str)
            .map(std::path::Path::new);
        *visualization = CodexArtifact::from_reply(thread, message, cwd);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infrastructure::automation::cli::agent_hook_command;

    const THREAD: &str = "019b5750-7c72-7777-8050-07645fda4e5b";

    #[test]
    fn only_the_matching_codex_stop_forwards_a_file_name_and_layout() {
        let thread = Uuid::parse_str(THREAD).unwrap();
        let path = work_directory(thread).unwrap().join("test-chart.html");
        let message = format!(
            "Private assistant message.\n\u{e200}visualize\u{e202}{}\u{e201}",
            json!({"path":path,"mode":"wide","title":"Private chart"})
        );
        let payload = json!({"session_id":THREAD,"last_assistant_message":message});
        let mut command = agent_hook_command(AgentKind::Codex, "stop", &payload)
            .unwrap()
            .unwrap();
        attach_result(&mut command, "stop", &payload);
        let wire = serde_json::to_value(&command).unwrap();
        assert_eq!(
            wire["visualization"],
            json!({"name":"test-chart.html","work":true,"wide":true})
        );
        assert!(!wire.to_string().contains("Private"));
        assert!(!wire.to_string().contains(".vibra"));
        for (kind, event, agent) in [
            (AgentKind::Claude, "stop", None),
            (AgentKind::Codex, "permission", None),
            (AgentKind::Codex, "stop", Some("subagent")),
            (AgentKind::Codex, "tool", None),
        ] {
            let mut input = payload.clone();
            input["agent_id"] = json!(agent);
            if let Some(mut command) = agent_hook_command(kind, event, &input).unwrap() {
                attach_result(&mut command, event, &input);
                assert!(
                    serde_json::to_value(&command)
                        .unwrap()
                        .get("visualization")
                        .is_none()
                );
            }
            assert!(context(event, &input).is_none());
        }
    }

    #[test]
    fn host_context_handles_visualize_in_both_languages_and_ignores_general_prompts() {
        for prompt in [
            "@Visualize",
            "$visualize",
            "Muéstrame un GRÁFICO",
            "draw a chart",
            "diagrama",
        ] {
            assert!(context("prompt", &json!({"prompt":prompt})).is_some());
        }
        for text in [
            "git rebase --interactive",
            "explain the test artifact",
            "hello",
            "fix the build",
        ] {
            assert!(context("prompt", &json!({"prompt":text})).is_none());
        }
        assert!(context("session-start", &json!({"agent_id":"worker"})).is_none());
        assert!(context("session-start", &Value::Null).is_none());
        assert!(
            context(
                "prompt",
                &json!({"hook_event_name":"PermissionRequest","prompt":"chart"})
            )
            .is_none()
        );
    }
}
