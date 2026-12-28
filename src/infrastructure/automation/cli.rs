use anyhow::{Context, Result, bail};
use serde_json::Value;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;

use super::codex_host;
use super::hooks::run_agent_setup_cli;
use super::types::*;

/// Handles hook setup as well as the small internal bridge used by agent hooks.
///
/// Agent processes are still launched by the user in a terminal. Vibra only
/// accepts lifecycle updates and complete visual snapshots. It never launches
/// other agents or sends input to them.
pub fn run_cli(arguments: &[String]) -> Result<bool> {
    let Some(mode) = arguments.first().map(String::as_str) else {
        return Ok(false);
    };
    if mode == "agent" {
        run_agent_setup_cli(&arguments[1..])?;
        return Ok(true);
    }
    if mode == "visualize" {
        super::visuals::run(&arguments[1..])?;
        return Ok(true);
    }
    if matches!(mode, "+pane" | "+skill") {
        bail!("the pane and agent orchestration CLI is no longer available");
    }
    if mode != "+agent" {
        return Ok(false);
    }

    let detached = arguments
        .get(1)
        .is_some_and(|operation| operation == "hook");
    let command = if detached {
        match parse_agent_hook(&arguments[2..])? {
            Some(command) => command,
            // Lifecycle noise, such as a compaction restarting the session.
            None => return Ok(true),
        }
    } else {
        parse_cli_command(mode, &arguments[1..])?
    };
    let data = send(command, detached)?;
    // Hook stdout is reserved for provider-specific context.
    if !detached && let Some(data) = data {
        if let Some(text) = data.as_str() {
            println!("{text}");
        } else {
            println!("{}", serde_json::to_string_pretty(&data)?);
        }
    }
    Ok(true)
}

pub(super) fn send(command: AutomationCommand, detached: bool) -> Result<Option<Value>> {
    let socket = std::env::var_os("VIBRA_AUTOMATION_SOCKET")
        .map(PathBuf::from)
        .context("VIBRA_AUTOMATION_SOCKET is unavailable; run this inside Vibra")?;
    let pane_id = std::env::var("VIBRA_PANE_ID")
        .context("missing VIBRA_PANE_ID")?
        .parse()?;
    let token = std::env::var("VIBRA_AUTOMATION_TOKEN")
        .context("missing VIBRA_AUTOMATION_TOKEN")?
        .parse()?;
    let envelope = AutomationEnvelope {
        pane_id,
        token,
        command,
        detached,
    };
    let stream = UnixStream::connect(&socket)
        .with_context(|| format!("could not connect to {}", socket.display()))?;
    let response = exchange_request(stream, &envelope, AUTOMATION_IO_TIMEOUT)?;
    if !response.ok {
        bail!(
            response
                .error
                .unwrap_or_else(|| "could not update agent tracking".into())
        );
    }
    Ok(response.data)
}

fn exchange_request(
    mut stream: UnixStream,
    envelope: &AutomationEnvelope,
    timeout: std::time::Duration,
) -> Result<AutomationResponse> {
    stream.set_read_timeout(Some(timeout))?;
    stream.set_write_timeout(Some(timeout))?;
    stream.write_all(&serde_json::to_vec(&envelope)?)?;
    stream.shutdown(std::net::Shutdown::Write)?;
    super::read_message(stream, MAX_AUTOMATION_RESPONSE_BYTES)
        .context("invalid agent tracking response")
}

pub(super) fn shell_quote(value: &str) -> String {
    if value.is_empty() {
        return "''".into();
    }
    if value.chars().all(|ch| {
        ch.is_ascii_alphanumeric()
            || matches!(ch, '-' | '_' | '.' | '/' | '=' | ':' | '@' | '+' | ',')
    }) {
        return value.to_owned();
    }
    format!("'{}'", value.replace('\'', "'\\''"))
}

pub(super) fn parse_cli_command(mode: &str, arguments: &[String]) -> Result<AutomationCommand> {
    if mode != "+agent" {
        bail!("the agent bridge can only be used with +agent");
    }
    let operation = arguments
        .first()
        .map(String::as_str)
        .context("usage: +agent [presence|attention|hook|clear|idle|working|waiting]")?;
    match operation {
        "presence" => parse_agent_presence(&arguments[1..]),
        "attention" => parse_agent_attention(&arguments[1..]),
        "hook" => parse_agent_hook(&arguments[1..])?
            .context("this hook event does not change the agent status"),
        "clear" => {
            let options = parse_agent_options(&arguments[1..], false)?;
            Ok(AutomationCommand::ClearAgentPresence {
                session_id: options.session_id,
            })
        }
        "idle" | "working" | "waiting" => {
            if arguments.len() != 1 {
                bail!("{operation} does not accept arguments");
            }
            Ok(AutomationCommand::SetAgentState {
                state: parse_agent_runtime_state(Some(operation))?,
            })
        }
        _ => bail!("usage: +agent [presence|attention|hook|clear|idle|working|waiting]"),
    }
}

fn parse_agent_presence(arguments: &[String]) -> Result<AutomationCommand> {
    let kind = arguments
        .first()
        .and_then(|kind| AgentKind::parse(kind))
        .with_context(|| {
            format!(
                "expected agent: {}",
                AgentKind::ALL
                    .iter()
                    .map(|kind| kind.cli_name())
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        })?;
    let state = parse_agent_runtime_state(arguments.get(1).map(String::as_str))?;
    let explicit_attention = arguments.get(2).filter(|value| !value.starts_with("--"));
    let attention = match explicit_attention {
        Some(value) => Some(parse_attention(value)?),
        None if state == AgentRuntimeState::Waiting => Some(AgentAttention::Notification),
        None => None,
    };
    let options = parse_agent_options(
        &arguments[2 + usize::from(explicit_attention.is_some())..],
        true,
    )?;
    Ok(AutomationCommand::SetAgentPresence {
        task_title: None,
        kind,
        state,
        attention,
        model: options.model,
        visualization: None,
        session_id: options.session_id,
    })
}

fn parse_agent_attention(arguments: &[String]) -> Result<AutomationCommand> {
    let kind = arguments
        .first()
        .and_then(|kind| AgentKind::parse(kind))
        .context("expected agent after attention")?;
    let explicit_attention = arguments.get(1).filter(|value| !value.starts_with("--"));
    let attention = explicit_attention
        .map(|value| parse_attention(value))
        .transpose()?
        .unwrap_or(AgentAttention::Notification);
    let options = parse_agent_options(
        &arguments[1 + usize::from(explicit_attention.is_some())..],
        true,
    )?;
    Ok(AutomationCommand::SetAgentPresence {
        task_title: None,
        kind,
        state: AgentRuntimeState::Waiting,
        attention: Some(attention),
        model: options.model,
        visualization: None,
        session_id: options.session_id,
    })
}

fn parse_agent_hook(arguments: &[String]) -> Result<Option<AutomationCommand>> {
    let kind = arguments
        .first()
        .and_then(|kind| AgentKind::parse(kind))
        .context("usage: +agent hook <claude|codex> <event>")?;
    let event = arguments
        .get(1)
        .map(String::as_str)
        .context("missing hook event")?;
    if arguments.len() != 2 {
        bail!("usage: +agent hook <claude|codex> <event>");
    }
    if !matches!(kind, AgentKind::Claude | AgentKind::Codex) {
        bail!("Vibra does not yet include hooks for {}", kind.cli_name());
    }
    let mut input = String::new();
    std::io::stdin()
        .take(MAX_AGENT_HOOK_BYTES + 1)
        .read_to_string(&mut input)
        .context("could not read hook JSON")?;
    if input.len() as u64 > MAX_AGENT_HOOK_BYTES {
        bail!("the hook payload exceeds 1 MiB");
    }
    let payload = if input.trim().is_empty() {
        Value::Null
    } else {
        serde_json::from_str(&input).context("invalid hook JSON")?
    };
    let mut command = agent_hook_command(kind, event, &payload)?;
    if codex_host::in_terminal(|key| std::env::var(key).ok()) {
        if let Some(output) = codex_host::context(kind, event, &payload) {
            // SessionStart also runs during compaction, when no agent
            // activity update needs to be sent to the window.
            println!("{output}");
        }
        if let Some(command) = &mut command {
            codex_host::attach_result(command, event, &payload);
            for publication in codex_host::fallback(command, event, &payload) {
                // The hook must still report its lifecycle event if a
                // preview could not be queued.
                if send(AutomationCommand::PublishVisual { publication }, true).is_err() {
                    break;
                }
            }
        }
    }
    Ok(command)
}

/// The status a hook event reports, or `None` when it changes nothing.
pub(super) fn agent_hook_command(
    kind: AgentKind,
    event: &str,
    payload: &Value,
) -> Result<Option<AutomationCommand>> {
    let session_id = payload
        .get("session_id")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let model = agent_hook_model(payload);
    let presence = |state, attention| AutomationCommand::SetAgentPresence {
        task_title: (event == "prompt")
            .then(|| {
                payload
                    .get("prompt")
                    .and_then(Value::as_str)
                    .and_then(agent_task_title)
            })
            .flatten(),
        kind,
        state,
        attention,
        model: model.clone(),
        visualization: None,
        session_id: session_id.clone(),
    };
    let field = |name| payload.get(name).and_then(Value::as_str);
    // Subagents report through the same hooks; their turn is not the lead's.
    let lead = field("agent_id").is_none();
    // A nested tool may carry a child thread ID. It must not replace or
    // clear the owning terminal's thread, activity label, or artifact history.
    if kind == AgentKind::Codex
        && !lead
        && matches!(event, "prompt" | "tool" | "tool-failure" | "session-end")
    {
        return Ok(None);
    }
    let attention = match field("tool_name") {
        Some("AskUserQuestion") => AgentAttention::Question,
        Some("ExitPlanMode") => AgentAttention::Plan,
        _ => AgentAttention::Permission,
    };
    match (kind, event) {
        (AgentKind::Claude | AgentKind::Codex, "session-end") => {
            Ok(Some(AutomationCommand::ClearAgentPresence { session_id }))
        }
        // A finished tool call means any permission prompt was answered and
        // the turn is still running (also after a blocked stop or a resumed
        // background task, which emit no prompt event). A failed or denied
        // tool leaves the turn running too.
        (AgentKind::Claude | AgentKind::Codex, "prompt" | "tool" | "tool-failure") => {
            Ok(Some(presence(AgentRuntimeState::Working, None)))
        }
        // `stop-failure` ends a turn on an API or model error.
        (AgentKind::Claude | AgentKind::Codex, "stop" | "stop-failure") => {
            Ok(lead.then(|| presence(AgentRuntimeState::Idle, None)))
        }
        // A compaction restarts the session in the middle of a turn; only a
        // launch, a resume or a /clear leaves the agent at its prompt.
        (AgentKind::Claude | AgentKind::Codex, "session-start") => {
            let at_prompt = field("source")
                .is_none_or(|source| matches!(source, "startup" | "resume" | "clear"));
            Ok((lead && at_prompt).then(|| presence(AgentRuntimeState::Idle, None)))
        }
        // A manual /compact ends at the prompt without a Stop; an automatic
        // one runs inside a turn that ends on its own.
        (AgentKind::Claude, "compact") => {
            Ok((field("trigger") == Some("manual"))
                .then(|| presence(AgentRuntimeState::Idle, None)))
        }
        (AgentKind::Claude | AgentKind::Codex, "permission") | (AgentKind::Claude, "ask") => {
            Ok(Some(presence(AgentRuntimeState::Waiting, Some(attention))))
        }
        (AgentKind::Claude, "notification") => match field("notification_type") {
            Some("permission_prompt") => Ok(Some(presence(
                AgentRuntimeState::Waiting,
                Some(AgentAttention::Permission),
            ))),
            Some("idle_prompt") => Ok(Some(presence(AgentRuntimeState::Idle, None))),
            _ => bail!("unsupported Claude notification"),
        },
        (AgentKind::Claude | AgentKind::Codex, _) => bail!("unsupported hook event: {event}"),
        _ => bail!("Vibra does not yet include hooks for {}", kind.cli_name()),
    }
}

/// Hook payloads are provider-owned and have changed names over time. Accept
/// the common scalar forms while leaving the model absent when it is not
/// explicitly provided; presenting an invented default would be misleading.
fn agent_hook_model(payload: &Value) -> Option<String> {
    let value = payload
        .get("model")
        .and_then(|model| {
            model
                .as_str()
                .or_else(|| model.get("id").and_then(Value::as_str))
                .or_else(|| model.get("name").and_then(Value::as_str))
        })
        .or_else(|| payload.get("model_name").and_then(Value::as_str))
        .or_else(|| payload.get("model_id").and_then(Value::as_str))?;
    let value = value.trim();
    (!value.is_empty()).then(|| value.to_owned())
}

fn parse_agent_runtime_state(value: Option<&str>) -> Result<AgentRuntimeState> {
    match value {
        Some("idle") => Ok(AgentRuntimeState::Idle),
        Some("working") => Ok(AgentRuntimeState::Working),
        Some("waiting") => Ok(AgentRuntimeState::Waiting),
        _ => bail!("expected state: idle, working, or waiting"),
    }
}

fn parse_attention(value: &str) -> Result<AgentAttention> {
    AgentAttention::parse(value)
        .context("expected attention: permission, question, plan, or notification")
}

#[derive(Default)]
struct AgentOptions {
    model: Option<String>,
    session_id: Option<String>,
}

fn parse_agent_options(arguments: &[String], allow_model: bool) -> Result<AgentOptions> {
    let mut options = AgentOptions::default();
    let mut arguments = arguments.iter();
    while let Some(flag) = arguments.next() {
        let destination = match flag.as_str() {
            "--model" if allow_model => &mut options.model,
            "--session" => &mut options.session_id,
            _ => bail!("unrecognized argument: {flag}"),
        };
        if destination.is_some() {
            bail!("{flag} appears more than once");
        }
        let value = arguments
            .next()
            .filter(|value| !value.is_empty() && !value.starts_with("--"))
            .with_context(|| format!("missing value for {flag}"))?;
        *destination = Some(value.clone());
    }
    Ok(options)
}

/// A local, bounded label from the user's first prose line. Follow-up acknowledgements
/// do not replace the task; code and injected context are not useful sidebar labels.
fn agent_task_title(prompt: &str) -> Option<String> {
    let line = prompt
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())?;
    if line.starts_with(['<', '/', '#']) || line.starts_with("```") {
        return None;
    }
    let clean: String = line.chars().filter(|ch| !ch.is_control()).collect();
    let mut text = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    let normalized = text
        .trim_matches(|ch: char| !ch.is_alphanumeric())
        .to_lowercase();
    if matches!(
        normalized.as_str(),
        "sí" | "si"
            | "no"
            | "ok"
            | "okay"
            | "dale"
            | "haz eso"
            | "hazlo"
            | "continúa"
            | "continua"
            | "sigue"
            | "perfecto"
            | "gracias"
            | "yes"
            | "continue"
            | "go ahead"
            | "do it"
            | "thanks"
            | "proceed"
    ) {
        return None;
    }
    text = text.trim_start_matches(['¿', '¡']).trim().to_owned();
    for prefix in [
        "por favor, ",
        "por favor ",
        "puedes ",
        "podrías ",
        "quiero que ",
        "necesito que ",
        "please ",
        "can you ",
        "could you ",
    ] {
        if text.to_lowercase().starts_with(prefix) {
            text = text[prefix.len()..].trim().to_owned();
        }
    }
    let text = text
        .trim_matches(|ch: char| ch.is_whitespace() || matches!(ch, '¿' | '?' | '¡' | '!' | '.'));
    if text.chars().count() < 4 {
        return None;
    }
    let mut title = String::new();
    for word in text.split_whitespace().take(9) {
        if title.chars().count() + usize::from(!title.is_empty()) + word.chars().count() > 56 {
            break;
        }
        if !title.is_empty() {
            title.push(' ');
        }
        title.push_str(word);
    }
    if title.is_empty() {
        title = text.chars().take(56).collect();
    }
    if title != text {
        title.push('…');
    }
    let mut chars = title.chars();
    Some(chars.next()?.to_uppercase().collect::<String>() + chars.as_str())
}

#[cfg(test)]
mod task_title_tests {
    use super::*;

    #[test]
    fn agent_bridge_times_out_when_the_server_does_not_respond() {
        let (client, _unresponsive_server) = UnixStream::pair().unwrap();
        let envelope = AutomationEnvelope {
            pane_id: uuid::Uuid::nil(),
            token: uuid::Uuid::nil(),
            command: AutomationCommand::SetAgentState {
                state: AgentRuntimeState::Idle,
            },
            detached: true,
        };
        let started = std::time::Instant::now();
        let error =
            exchange_request(client, &envelope, std::time::Duration::from_millis(50)).unwrap_err();
        let error = error.downcast_ref::<std::io::Error>().unwrap();
        assert!(matches!(
            error.kind(),
            std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
        ));
        assert!(started.elapsed() < std::time::Duration::from_secs(2));
    }

    #[test]
    fn prompt_hooks_carry_titles_but_lifecycle_events_do_not() {
        for kind in [AgentKind::Claude, AgentKind::Codex] {
            let payload = serde_json::json!({
                "prompt": "¿Puedes corregir el login?",
                "session_id": "one"
            });
            assert!(matches!(
                agent_hook_command(kind, "prompt", &payload).unwrap().unwrap(),
                AutomationCommand::SetAgentPresence {
                    task_title: Some(title),
                    state: AgentRuntimeState::Working,
                    ..
                } if title == "Corregir el login"
            ));
            for event in ["stop", "session-start", "permission"] {
                assert!(matches!(
                    agent_hook_command(kind, event, &payload).unwrap().unwrap(),
                    AutomationCommand::SetAgentPresence {
                        task_title: None,
                        ..
                    }
                ));
            }
        }
    }

    #[test]
    fn titles_ignore_acknowledgements_and_non_prose_and_bound_unicode() {
        for prompt in [
            "Sí!",
            "continúa",
            "haz eso",
            "OK",
            "",
            "<environment_context>",
            "```rust",
            "/help",
        ] {
            assert_eq!(agent_task_title(prompt), None, "{prompt}");
        }
        assert_eq!(
            agent_task_title("por favor corregir el login\nDetalles adicionales"),
            Some("Corregir el login".into())
        );
        let title = agent_task_title(&"á".repeat(100)).unwrap();
        assert_eq!(title.chars().count(), 57);
        assert!(title.ends_with('…'));
        let title = agent_task_title(concat!(
            "Agregar soporte para notificaciones cuando el agente ",
            "termine de ejecutar todas las pruebas",
        ))
        .unwrap();
        assert!(title.chars().count() <= 57);
        assert!(title.ends_with('…'));
    }
}
