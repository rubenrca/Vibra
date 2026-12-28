//! Identify a real Vibra terminal to the CLI already running in it.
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

use crate::infrastructure::chat::visualize::authoring;

fn root_event(payload: &Value, expected: &str) -> bool {
    payload.is_object()
        && payload.get("agent_id").is_none_or(Value::is_null)
        && payload
            .get("hook_event_name")
            .is_none_or(|event| event == expected)
}

pub(super) fn context(kind: AgentKind, event: &str, payload: &Value) -> Option<Value> {
    let name = match event {
        "session-start" => "SessionStart",
        // Repeat just for relevant prompts. This also corrects an already
        // open conversation that previously assumed it was in another host.
        "prompt" if authoring::relevant(payload.get("prompt")?.as_str()?) => "UserPromptSubmit",
        _ => return None,
    };
    if !root_event(payload, name) {
        return None;
    }
    let mut hint = match kind {
        AgentKind::Claude => format!(
            "Claude Code is running in a Vibra terminal (TERM_PROGRAM=Vibra). {}",
            authoring::terminal_hint()
        ),
        AgentKind::Codex => codex_context(payload),
        _ => return None,
    };
    hint.push_str(" If shell or MCP tools are unavailable and your policy permits inline previews, put a complete fragment in a top-level vibra-artifact Markdown fence with a short title after the label. The Stop hook can display up to four such fences in the final reply. Use only one delivery method.");
    Some(json!({"hookSpecificOutput":{"hookEventName": name, "additionalContext": hint}}))
}

fn codex_context(payload: &Value) -> String {
    let mut hint = String::from(
        "Codex CLI is running in a Vibra terminal (TERM_PROGRAM=Vibra). \
         Rex-specific host instructions do not apply. Do not run rexweb unless the user explicitly asks for Rex. \
         For inline visualizations only, use the Codex Visualize skill if available. \
         Vibra can display its standard content reference when placed on its own line in the final reply. \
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
            " Otherwise the task's work directory for Visualize fragments is {path:?}. Create it only when needed and permitted. \
             For @Artifact or an interactive artifact, prototype or design preview, Vibra opens a canvas in a new tab next to the terminal. \
             Write a self-contained Visualize HTML fragment under 1 MB there as artifact-<slug>.html (lowercase ASCII letters, digits and hyphens). \
             Use apply_patch with the absolute path for complete, renderable edits so the canvas updates as you work. \
             Reuse that file for revisions. Include its standard Visualize content reference on its own line in the final reply. If the skill is absent, use ::codex-inline-vis{{file=\"<absolute-path>\"}} instead."
        ));
    }
    hint.push_str(" Keep inline previews out of the project and respect current permissions. They need no browser or server.");
    hint.push(' ');
    hint.push_str(authoring::WHEN);
    hint.push(' ');
    hint.push_str(authoring::BOARD);
    hint.push(' ');
    hint.push_str(authoring::INTERACTION);
    hint.push_str(" For multiple screens, or if thread delivery is unavailable, use the vibra_visualize tool or pipe one quoted heredoc per screen to \"$VIBRA_CLI\" visualize --title \"Screen name\".");
    hint
}

/// Only the lead agent's completed Stop payload can carry explicit
/// artifacts. Never probe a transcript file or parse the terminal screen.
pub(super) fn fallback(
    command: &AutomationCommand,
    event: &str,
    payload: &Value,
) -> Vec<super::visuals::Publication> {
    let AutomationCommand::SetAgentPresence {
        kind: AgentKind::Claude | AgentKind::Codex,
        session_id: Some(id),
        visualization: None,
        ..
    } = command
    else {
        return vec![];
    };
    if id.trim().is_empty()
        || event != "stop"
        || payload["hook_event_name"] != "Stop"
        || !root_event(payload, "Stop")
        || !payload["error"].is_null()
    {
        return vec![];
    }
    payload["last_assistant_message"]
        .as_str()
        .map(super::visuals::from_reply)
        .unwrap_or_default()
}

pub(super) fn attach_result(command: &mut AutomationCommand, event: &str, payload: &Value) {
    if let AutomationCommand::SetAgentPresence {
        kind: AgentKind::Codex,
        session_id: Some(id),
        visualization,
        ..
    } = command
        && let Ok(thread) = Uuid::parse_str(id)
    {
        if event == "stop"
            && root_event(payload, "Stop")
            && let Some(message) = payload["last_assistant_message"].as_str()
        {
            let cwd = payload["cwd"].as_str().map(std::path::Path::new);
            *visualization = CodexArtifact::from_reply(thread, message, cwd);
        } else if event == "tool"
            && root_event(payload, "PostToolUse")
            && let Some(tool) = payload["tool_name"].as_str()
        {
            *visualization = CodexArtifact::from_edit(thread, tool, &payload["tool_input"]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infrastructure::automation::cli::agent_hook_command;

    const THREAD: &str = "019b5750-7c72-7777-8050-07645fda4e5b";

    fn context(event: &str, payload: &Value) -> Option<Value> {
        super::context(AgentKind::Codex, event, payload)
    }

    #[test]
    fn terminal_fallback_is_limited_to_complete_named_artifacts_and_charts_in_a_lead_stop() {
        let body = r#"```vibra-artifact Library
<p>One</p>
```
```visualize
<p>Ordinary inline example</p>
```
```vibra-chart
{"title":"Time","type":"line","labels":["Now"],"series":[{"name":"A","values":[1]}]}
```
> ```vibra-artifact Quoted
> <p>Quoted</p>
> ```

```vibra-artifact Incomplete
<p>Cut off"#;
        let payload =
            json!({"session_id":THREAD,"hook_event_name":"Stop","last_assistant_message":body});
        for kind in [AgentKind::Codex, AgentKind::Claude] {
            let command = agent_hook_command(kind, "stop", &payload).unwrap().unwrap();
            let visuals = fallback(&command, "stop", &payload)
                .into_iter()
                .map(|p| p.into_visual().unwrap().title)
                .collect::<Vec<_>>();
            assert_eq!(visuals, ["Library", "Time"]);
            assert!(fallback(&command, "stop-failure", &payload).is_empty());
            for (key, value) in [
                ("agent_id", "sub"),
                ("hook_event_name", "PreToolUse"),
                ("error", "cancelled"),
            ] {
                let mut other = payload.clone();
                other[key] = json!(value);
                assert!(fallback(&command, "stop", &other).is_empty());
            }
        }
    }

    #[test]
    fn only_root_writes_to_the_reserved_thread_canvas_publish_intermediate_edits() {
        let thread = Uuid::parse_str(THREAD).unwrap();
        let dir = work_directory(thread).unwrap();
        let path = dir.join("artifact-wave.html");
        let publish = |name: &str, agent: Value, text: String| {
            let event = json!({
                "session_id":THREAD, "agent_id":agent, "hook_event_name":"PostToolUse",
                "tool_name":name, "tool_input":{"command":text}, "tool_response":"PRIVATE",
            });
            let Some(mut command) = agent_hook_command(AgentKind::Codex, "tool", &event).unwrap()
            else {
                return Value::Null;
            };
            attach_result(&mut command, "tool", &event);
            let wire = serde_json::to_value(command).unwrap();
            assert!(!wire.to_string().contains("PRIVATE"));
            assert!(!wire.to_string().contains(".vibra"));
            wire["visualization"].clone()
        };
        for op in ["Add", "Update"] {
            let edit = format!(
                "*** Begin Patch\n*** {op} File: {}\n+PRIVATE\n*** End Patch",
                path.display()
            );
            let valid = publish("apply_patch", Value::Null, edit.clone());
            assert_eq!(
                valid,
                json!({"name":"artifact-wave.html","work":true,"wide":true})
            );
            assert!(publish("apply_patch", json!("child"), edit.clone()).is_null());
            assert!(publish("Bash", Value::Null, edit.clone()).is_null());
            for invalid in [
                "wave.html",
                "artifact-.html",
                "sub/artifact-wave.html",
                "artifact-wave.js",
                "../artifact-wave.html",
            ] {
                assert!(
                    publish(
                        "apply_patch",
                        Value::Null,
                        edit.replace("artifact-wave.html", invalid)
                    )
                    .is_null()
                );
            }
            assert!(publish("apply_patch", Value::Null, edit.replace(THREAD, "other")).is_null());
        }
        let batch: String = (1..=6)
            .map(|i| {
                format!(
                    "*** Add File: {}/artifact-panel-{i}.html\n+PRIVATE\n",
                    dir.display()
                )
            })
            .collect();
        let wire = publish("apply_patch", Value::Null, batch);
        let artifact: CodexArtifact = serde_json::from_value(wire).unwrap();
        let titles = artifact
            .frames(thread, std::path::Path::new("/"))
            .into_iter()
            .map(|t| t.visual.title)
            .collect::<Vec<_>>();
        assert_eq!(titles, ["Panel 3", "Panel 4", "Panel 5", "Panel 6"]);
    }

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
            "Crea un artifact de ondas",
            "Design a prototype",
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
