//! Exercise the installed hook template and the real +agent entry point.
//! No live Codex session, user configuration, or running app is required.
use serde_json::{Value, json};
use std::{
    io::Write,
    path::PathBuf,
    process::{Command, Stdio},
    sync::LazyLock,
};
use uuid::Uuid;

const HOOK: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/src/infrastructure/automation/vibra-codex.sh"
);
const THREAD: &str = "019b5750-7c72-7777-8050-07645fda4e5b";
static HOME: LazyLock<PathBuf> =
    LazyLock::new(|| std::env::temp_dir().join(format!("vibra-test-{}", Uuid::new_v4())));

fn invoke(event: &str, payload: &Value, overrides: &[(&str, &str)]) -> String {
    invoke_host(HOOK, event, payload, overrides)
}

fn invoke_host(template: &str, event: &str, payload: &Value, overrides: &[(&str, &str)]) -> String {
    let pane = Uuid::new_v4().to_string();
    // Intentionally disconnected. A missing window must never change the
    // Codex hook exit code or swallow valid context for a running session.
    let mut child = Command::new("/bin/sh")
        .args([template, event])
        .env_clear()
        .env("HOME", &*HOME)
        .env("TERM_PROGRAM", "Vibra")
        .env("VIBRA_SESSION_ID", &pane)
        .env("VIBRA_PANE_ID", &pane)
        .env("VIBRA_CLI", env!("CARGO_BIN_EXE_vibra"))
        .env("VIBRA_AUTOMATION_SOCKET", HOME.join("offline.sock"))
        .env("VIBRA_AUTOMATION_TOKEN", Uuid::new_v4().to_string())
        .envs(overrides.iter().copied())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let write = child
        .stdin
        .take()
        .unwrap()
        .write_all(payload.to_string().as_bytes());
    // A hook that detects an unrelated terminal may exit before reading.
    if let Err(error) = write {
        assert_eq!(error.kind(), std::io::ErrorKind::BrokenPipe);
        assert!(!overrides.is_empty());
    }
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "{out:?}");
    assert!(out.stderr.is_empty(), "{out:?}");
    assert!(!HOME.exists());
    String::from_utf8(out.stdout).unwrap()
}

fn context(reply: &str, expected: &str) -> String {
    let value: Value = serde_json::from_str(reply).unwrap();
    let hint = value["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .unwrap();
    // No approval decisions, replacement prompts, or status data.
    assert_eq!(
        value,
        json!({
            "hookSpecificOutput": {"hookEventName":expected,"additionalContext":hint}
        })
    );
    assert!(hint.contains("TERM_PROGRAM=Vibra"));
    assert!(hint.contains("Codex Visualize"));
    assert!(hint.contains("@Artifact"));
    assert!(hint.contains("artifact-<slug>.html"));
    assert!(hint.contains("::codex-inline-vis"));
    assert!(hint.contains("unless the user explicitly asks for Rex"));
    assert!(hint.contains(&format!("/.vibra/agent-work/{THREAD}/work")));
    assert!(!hint.contains("PRIVATE"));
    hint.to_owned()
}

#[test]
fn session_identity_survives_resume_clear_and_compaction() {
    for source in ["startup", "resume", "clear", "compact"] {
        let payload = json!({"session_id":THREAD,"source":source,"hook_event_name":"SessionStart"});
        context(&invoke("session-start", &payload, &[]), "SessionStart");
    }
}

#[test]
fn claude_gets_visualize_guidance_without_echoing_input_or_changing_permissions() {
    let hook = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/src/infrastructure/automation/vibra-claude.sh"
    );
    let input = json!({"session_id":"portable-test","prompt":"¿Cómo se vería el menú? PRIVATE"});
    for (event, expected) in [
        ("session-start", "SessionStart"),
        ("prompt", "UserPromptSubmit"),
    ] {
        let reply = invoke_host(hook, event, &input, &[]);
        let data: Value = serde_json::from_str(&reply).unwrap();
        let hint = data["hookSpecificOutput"]["additionalContext"]
            .as_str()
            .unwrap();
        assert_eq!(
            data,
            json!({"hookSpecificOutput":{"additionalContext":hint,"hookEventName":expected}})
        );
        for term in [
            "Proactively",
            "vibra_visualize",
            "$VIBRA_CLI",
            "design board",
        ] {
            assert!(hint.contains(term), "{term}");
        }
        for term in ["PRIVATE", "agent-work", "Codex", "portable-test"] {
            assert!(!hint.contains(term), "{term}");
        }
    }
    for event in ["session-end", "stop", "permission"] {
        assert_eq!(invoke_host(hook, event, &input, &[]), "");
    }
    assert_eq!(
        invoke_host(hook, "prompt", &json!({"prompt":"Fix this test"}), &[]),
        ""
    );
    assert_eq!(
        invoke_host(hook, "prompt", &input, &[("TERM_PROGRAM", "other")]),
        ""
    );
    assert_eq!(
        invoke_host(hook, "session-start", &input, &[("VIBRA_CHAT", "1")]),
        ""
    );
}

#[test]
fn visual_requests_refresh_context_independently_of_the_permission_policy() {
    let mut hints = std::collections::HashSet::new();
    for mode in [
        "default",
        "acceptEdits",
        "plan",
        "dontAsk",
        "bypassPermissions",
    ] {
        let payload = json!({
            "session_id":THREAD,
            "hook_event_name":"UserPromptSubmit",
            "permission_mode":mode,
            "prompt":"muestrame algo con visualization\nPRIVATE",
        });
        hints.insert(context(
            &invoke("prompt", &payload, &[]),
            "UserPromptSubmit",
        ));
    }
    assert_eq!(hints.len(), 1);
}

#[test]
fn hooks_stay_silent_on_other_hosts_for_nonvisual_prompts_and_during_approvals() {
    let payload = json!({"session_id":THREAD, "prompt":"Muéstrame un gráfico"});
    for (key, value) in [
        ("TERM_PROGRAM", "Rex"),
        ("TERM_PROGRAM", "ghostty"),
        ("VIBRA_CHAT", "1"),
        ("VIBRA_SESSION_ID", "different-pane"),
        ("VIBRA_AUTOMATION_SOCKET", ""),
        ("VIBRA_PANE_ID", ""),
        ("VIBRA_CLI", "/bin/echo"),
    ] {
        assert_eq!(invoke("prompt", &payload, &[(key, value)]), "", "{key}");
    }
    for event in ["permission", "stop", "tool", "session-end"] {
        assert!(invoke(event, &payload, &[]).is_empty(), "{event}");
    }
    for other in [
        json!({"prompt":"hola"}),
        json!({"prompt":"$visualize this", "agent_id":"child"}),
    ] {
        assert!(invoke("prompt", &other, &[]).is_empty());
    }
}
