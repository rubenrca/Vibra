//! Headless providers. Only fixed arguments, validated model IDs and a resume UUID
//! reach the login shell. Message text always travels over stdin.
mod activity;
pub mod catalog;
mod host;
pub mod skills;
pub mod visualize;
use std::path::PathBuf;
use std::process::Command;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use async_channel::{Receiver, Sender};
use serde_json::Value;
use uuid::Uuid;

use super::{
    login_shell,
    process::{CommandLimits, stream_command},
};
use crate::domain::chat::{
    ChatAccess, ChatAgent, Effort, MAX_PROMPT_BYTES, MAX_REPLY_BYTES, Progress, StepKind,
};

pub struct ChatRequest {
    pub directory: PathBuf,
    pub agent: ChatAgent,
    pub access: ChatAccess,
    pub thread: Option<Uuid>,
    pub model: Option<String>,
    pub effort: Option<Effort>,
    pub prompt: String,
}

#[derive(Debug, PartialEq)]
pub enum ChatEvent {
    Thread(Uuid),
    Activity(StepKind),
    Working,
    Update(String),
    Plan(Progress),
    Subagents(Progress),
    Text(String),
    Finished(Result<(), String>),
}

pub struct ChatJob(Arc<JobState>);

struct JobState {
    baseline: Receiver<()>,
    cancelled: AtomicBool,
    started: AtomicBool,
}

impl ChatJob {
    #[cfg(test)]
    pub(crate) fn without_worker() -> Self {
        Self::new(async_channel::bounded(1).1)
    }

    fn new(baseline: Receiver<()>) -> Self {
        Self(Arc::new(JobState {
            baseline,
            cancelled: AtomicBool::new(false),
            started: AtomicBool::new(false),
        }))
    }

    pub fn stop(&self) {
        self.0.cancelled.store(true, Ordering::Release);
        self.0.baseline.close();
    }

    pub fn started(&self) -> bool {
        self.0.started.load(Ordering::Acquire)
    }
}

impl Drop for ChatJob {
    fn drop(&mut self) {
        self.stop();
    }
}

pub fn start(
    request: ChatRequest,
    baseline: Receiver<()>,
) -> Result<(ChatJob, Receiver<ChatEvent>)> {
    ensure!(
        !request.prompt.trim().is_empty() && request.prompt.len() <= MAX_PROMPT_BYTES,
        "Enter a message of up to 64 KiB."
    );
    let command = agent_command(&request)?;
    let job = ChatJob::new(baseline);
    let state = job.0.clone();
    let (tx, rx) = async_channel::bounded(128);
    std::thread::Builder::new()
        .name("vibra-chat".into())
        .spawn(move || {
            // Even a very fast tool must not race the initial Git snapshot.
            // A missing repository or a failed capture never blocks chat.
            let _ = state.baseline.recv_blocking();
            let result = if state.cancelled.load(Ordering::Acquire) {
                Err(anyhow::anyhow!("Stopped."))
            } else {
                state.started.store(true, Ordering::Release);
                run(command, &request, &state.cancelled, &tx)
            };
            let _ = tx.send_blocking(ChatEvent::Finished(result.map_err(|e| format!("{e:#}"))));
        })
        .context("Could not start the chat worker.")?;
    Ok((job, rx))
}

fn agent_command(request: &ChatRequest) -> Result<Command> {
    ensure!(
        request.directory.is_absolute() && request.directory.is_dir(),
        "This folder is no longer available. Open the project folder again."
    );
    let edit = request.access == ChatAccess::Edit;
    let mut args = match request.agent {
        ChatAgent::Codex => vec![
            "codex",
            "exec",
            "--json",
            "--skip-git-repo-check",
            "--sandbox",
            if edit { "workspace-write" } else { "read-only" },
        ],
        ChatAgent::Claude => {
            let mut args = vec![
                "claude",
                "-p",
                "--output-format",
                "stream-json",
                "--verbose",
                "--include-partial-messages",
                "--permission-mode",
                if edit { "acceptEdits" } else { "plan" },
            ];
            if !edit {
                args.extend(["--tools", "Read,Grep,Glob"]);
            }
            args
        }
        ChatAgent::Gemini => vec![
            "gemini",
            "--output-format",
            "stream-json",
            "--approval-mode",
            if edit { "auto_edit" } else { "plan" },
        ],
    };
    if let Some(model) = &request.model {
        ensure!(valid_model(model), "Invalid model name.");
        args.extend(["--model", model.as_str()]);
    }
    let codex_config;
    if let Some(effort) = request.effort {
        match request.agent {
            ChatAgent::Codex => {
                codex_config = format!("model_reasoning_effort={}", effort.id());
                args.extend(["-c", &codex_config]);
            }
            ChatAgent::Claude
                if catalog::claude_efforts(request.model.as_deref()).contains(&effort) =>
            {
                args.extend(["--effort", effort.id()]);
            }
            _ => anyhow::bail!("Choose a supported reasoning level or use the default."),
        }
    }
    let thread = request.thread.map(|id| id.to_string());
    if let Some(id) = thread.as_deref() {
        args.push(if request.agent == ChatAgent::Codex {
            "resume"
        } else {
            "--resume"
        });
        args.push(id);
    }
    if request.agent == ChatAgent::Codex {
        args.push("-");
    }
    // The login profile can change the working directory. Restore it
    // explicitly, keeping the path (which may contain spaces) as data.
    let script = host::launch_script(&args);
    let mut command = login_shell::command(&script);
    command
        .current_dir(&request.directory)
        .env("VIBRA_CHAT_DIRECTORY", &request.directory)
        .env("NO_COLOR", "1");
    host::configure(&mut command);
    Ok(command)
}

pub fn valid_model(id: &str) -> bool {
    id.len() <= 128
        && id.starts_with(|c: char| c.is_ascii_alphanumeric())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._:/-".contains(&b))
}

fn run(
    mut command: Command,
    request: &ChatRequest,
    cancelled: &AtomicBool,
    tx: &Sender<ChatEvent>,
) -> Result<()> {
    let mut decoder = Decoder::default();
    let limits = CommandLimits {
        timeout: Duration::from_secs(3600),
        stdout: 32 * 1024 * 1024,
        stderr: 8192,
    };
    let (status, stderr) = stream_command(
        &mut command,
        host::message(request.agent, request.access, &request.prompt).as_bytes(),
        limits,
        cancelled,
        |line| {
            let Ok(event) = serde_json::from_slice::<Value>(line) else {
                return Ok(());
            };
            decoder.consume(request.agent, &event, tx)
        },
    )?;
    if !status.success() || decoder.failure.is_some() || !decoder.complete {
        let details = decoder
            .failure
            .unwrap_or_else(|| diagnostic(&String::from_utf8_lossy(&stderr)));
        if status.code() == Some(127) {
            anyhow::bail!(
                "{} was not found. Install {} and sign in from a terminal.",
                request.agent.label(),
                request.agent.kind().cli_name()
            );
        }
        if !details.is_empty() {
            anyhow::bail!("{details}");
        }
        anyhow::bail!(
            "{} exited before finishing. Check its sign-in and permissions in a terminal.",
            request.agent.label()
        );
    }
    ensure!(
        decoder.written > 0,
        "The agent finished without sending a reply."
    );
    ensure!(
        decoder.thread.is_some() || request.thread.is_some(),
        "The agent did not provide a conversation ID. Start a new chat to continue."
    );
    Ok(())
}

/// Expose short, printable diagnostics, never a raw event stream or tool output.
fn diagnostic(message: &str) -> String {
    message
        .chars()
        .filter(|c| !c.is_control() || *c == '\n')
        .take(1000)
        .collect::<String>()
        .trim()
        .to_owned()
}

#[derive(Default)]
struct Decoder {
    workers: activity::Workers,
    thread: Option<Uuid>,
    written: usize,
    partial: bool,
    complete: bool,
    failure: Option<String>,
}

impl Decoder {
    fn text(&mut self, tx: &Sender<ChatEvent>, text: &str, paragraph: bool) -> Result<()> {
        if text.is_empty() {
            return Ok(());
        }
        let prefix = if paragraph && self.written > 0 {
            "\n\n"
        } else {
            ""
        };
        self.written += prefix.len() + text.len();
        ensure!(
            self.written <= MAX_REPLY_BYTES,
            "The reply exceeded 256 KiB. Ask for a shorter answer."
        );
        tx.send_blocking(ChatEvent::Text(format!("{prefix}{text}")))?;
        Ok(())
    }

    fn consume(&mut self, agent: ChatAgent, event: &Value, tx: &Sender<ChatEvent>) -> Result<()> {
        if !event["parent_tool_use_id"].is_null() {
            return Ok(());
        }
        let kind = event["type"].as_str().unwrap_or_default();
        if self.thread.is_none()
            && let Some(id) = event["thread_id"]
                .as_str()
                .or_else(|| event["session_id"].as_str())
            && let Ok(id) = Uuid::parse_str(id)
        {
            self.thread = Some(id);
            tx.send_blocking(ChatEvent::Thread(id))?;
        }
        match (agent, kind) {
            (ChatAgent::Codex, "item.started" | "item.updated" | "item.completed") => {
                self.codex_item(kind, &event["item"], tx)?;
            }
            (ChatAgent::Codex, "turn.completed") => {
                self.complete = true;
                self.failure = None;
            }
            (ChatAgent::Claude, "stream_event") => {
                let inner = &event["event"];
                if inner["type"] == "content_block_delta"
                    && inner["delta"]["type"] == "text_delta"
                    && let Some(text) = inner["delta"]["text"].as_str()
                {
                    self.text(tx, text, !self.partial)?;
                    self.partial = true;
                }
            }
            (ChatAgent::Claude, "assistant") => {
                for block in event["message"]["content"].as_array().into_iter().flatten() {
                    if block["type"] == "tool_use" {
                        self.tool(block, tx)?;
                    } else if !self.partial
                        && block["type"] == "text"
                        && let Some(text) = block["text"].as_str()
                    {
                        self.text(tx, text, true)?;
                    }
                }
                self.partial = false;
            }
            (ChatAgent::Gemini, "message") if event["role"] == "assistant" => {
                if let Some(text) = event["content"].as_str() {
                    self.text(tx, text, false)?;
                }
            }
            (ChatAgent::Claude, "user") => {
                for block in event["message"]["content"].as_array().into_iter().flatten() {
                    if block["type"] == "tool_result" {
                        self.tool_done(block, tx)?;
                    }
                }
            }
            (ChatAgent::Gemini, "tool_use") => self.tool(event, tx)?,
            (ChatAgent::Gemini, "tool_result") => self.tool_done(event, tx)?,
            (_, "turn.failed" | "error") => {
                self.failure = Some(event_error(event));
            }
            (_, "result") => {
                if event["is_error"] == true
                    || event["status"] == "error"
                    || event["status"] == "failed"
                {
                    self.failure = Some(event_error(event));
                } else {
                    if self.written == 0
                        && let Some(text) = event["result"].as_str()
                    {
                        self.text(tx, text, true)?;
                    }
                    self.complete = true;
                    self.failure = None;
                }
            }
            _ => {}
        }
        Ok(())
    }
}

fn event_error(event: &Value) -> String {
    diagnostic(
        event["error"]["message"]
            .as_str()
            .or_else(|| event["message"].as_str())
            .or_else(|| event["result"].as_str())
            .or_else(|| event["error"].as_str())
            .unwrap_or("The agent could not finish this turn."),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn request() -> ChatRequest {
        ChatRequest {
            directory: std::env::temp_dir(),
            agent: ChatAgent::Codex,
            access: ChatAccess::ReadOnly,
            thread: None,
            model: None,
            effort: None,
            prompt: "answer safely\n$(exit 12)".into(),
        }
    }

    #[test]
    fn command_scopes_access_and_resumes_only_the_requested_uuid() {
        for (agent, read, edit) in [
            (ChatAgent::Codex, "read-only", "workspace-write"),
            (ChatAgent::Claude, "plan", "acceptEdits"),
            (ChatAgent::Gemini, "plan", "auto_edit"),
        ] {
            let mut req = request();
            req.agent = agent;
            let id = Uuid::new_v4();
            req.thread = Some(id);
            req.model = Some("example/model-1.0".into());
            for (access, expected) in [(ChatAccess::ReadOnly, read), (ChatAccess::Edit, edit)] {
                req.access = access;
                let cmd = agent_command(&req).unwrap();
                let script = cmd
                    .get_envs()
                    .find(|(k, _)| *k == "VIBRA_INTERNAL_POSIX_SCRIPT")
                    .unwrap()
                    .1
                    .unwrap()
                    .to_str()
                    .unwrap();
                assert!(script.contains(expected));
                assert!(script.contains(&format!("resume {id}")));
                assert!(script.contains("--model example/model-1.0"));
                assert!(!script.contains(&req.prompt));
                assert!(!script.contains("--last"));
            }
            req.model = Some("x; exit".into());
            assert!(agent_command(&req).is_err());
        }
    }

    #[test]
    fn effort_uses_the_matching_provider_argument_on_both_new_and_resumed_turns() {
        let mut req = request();
        for thread in [None, Some(Uuid::new_v4())] {
            req.thread = thread;
            for (agent, model, level, expected) in [
                (
                    ChatAgent::Codex,
                    "test",
                    Effort::XHigh,
                    "-c model_reasoning_effort=xhigh",
                ),
                (ChatAgent::Claude, "opus", Effort::Max, "--effort max"),
            ] {
                req.agent = agent;
                req.model = Some(model.into());
                req.effort = Some(level);
                let cmd = agent_command(&req).unwrap();
                let script = cmd
                    .get_envs()
                    .find(|(key, _)| *key == "VIBRA_INTERNAL_POSIX_SCRIPT")
                    .unwrap()
                    .1
                    .unwrap()
                    .to_str()
                    .unwrap();
                assert!(script.contains(expected));
                assert_eq!(script.contains("resume"), thread.is_some());
            }
        }
        req.model = Some("haiku".into());
        assert!(agent_command(&req).is_err());
        req.agent = ChatAgent::Gemini;
        assert!(agent_command(&req).is_err());
    }

    #[test]
    fn codex_returns_paragraphs_and_discards_raw_tool_output() {
        let mut state = Decoder::default();
        let (tx, rx) = async_channel::bounded(8);
        let id = Uuid::new_v4();
        for event in [
            json!({"type":"thread.started","thread_id":id}),
            json!({"type":"item.started","item":{"type":"command_execution","command":"sensitive"}}),
            json!({"type":"item.completed","item":{"type":"agent_message","text":"one"}}),
            json!({"type":"item.completed","item":{"type":"agent_message","text":"two"}}),
            json!({"type":"turn.completed"}),
        ] {
            state.consume(ChatAgent::Codex, &event, &tx).unwrap();
        }
        assert!(state.complete);
        assert_eq!(rx.try_recv(), Ok(ChatEvent::Thread(id)));
        assert_eq!(rx.try_recv(), Ok(ChatEvent::Activity(StepKind::Command)));
        assert_eq!(rx.try_recv(), Ok(ChatEvent::Text("one".into())));
        assert_eq!(rx.try_recv(), Ok(ChatEvent::Text("\n\ntwo".into())));
        assert!(rx.is_empty());
    }

    #[test]
    fn claude_deltas_do_not_repeat_the_assistant_or_final_result() {
        let mut state = Decoder::default();
        let (tx, rx) = async_channel::bounded(8);
        for event in [
            json!({"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"Hi"}}}),
            json!({"type":"assistant","message":{"content":[{"type":"text","text":"Hi"}]}}),
            json!({"type":"assistant","parent_tool_use_id":"hidden","message":{"content":[{"type":"text","text":"secret"}]}}),
            json!({"type":"result","result":"Hi","is_error":false}),
        ] {
            state.consume(ChatAgent::Claude, &event, &tx).unwrap();
        }
        assert!(state.complete);
        assert_eq!(rx.try_recv(), Ok(ChatEvent::Text("Hi".into())));
        assert!(rx.is_empty());
    }

    #[test]
    fn gemini_omits_echoes_and_reports_errors() {
        let mut state = Decoder::default();
        let (tx, rx) = async_channel::bounded(8);
        for event in [
            json!({"type":"message","role":"user","content":"private"}),
            json!({"type":"message","role":"assistant","content":"Hello"}),
            json!({"type":"result","status":"error","error":{"message":"Sign in"}}),
        ] {
            state.consume(ChatAgent::Gemini, &event, &tx).unwrap();
        }
        assert_eq!(state.failure.as_deref(), Some("Sign in"));
        assert_eq!(rx.try_recv(), Ok(ChatEvent::Text("Hello".into())));
        assert!(rx.is_empty());
    }

    #[test]
    fn streams_final_unterminated_line_and_literal_input() {
        let req = request();
        let (tx, rx) = async_channel::bounded(8);
        let mut command = Command::new("/bin/sh");
        command.arg("-c").arg(r#"
            input=$(cat)
            [ "${input#*</vibra_chat>}" = '

answer safely
$(exit 12)' ] || exit 17
            printf '%s\n' '{"type":"thread.started","thread_id":"00000000-0000-4000-8000-000000000001"}'
            printf '%s\n' '{"type":"item.completed","item":{"type":"agent_message","text":"OK"}}'
            printf '%s' '{"type":"turn.completed"}'
        "#);
        run(command, &req, &AtomicBool::new(false), &tx).unwrap();
        assert!(matches!(rx.try_recv(), Ok(ChatEvent::Thread(_))));
        assert_eq!(rx.try_recv(), Ok(ChatEvent::Text("OK".into())));
    }

    #[test]
    fn visual_guidance_reaches_every_provider_on_new_and_resumed_turns() {
        use std::os::unix::fs::PermissionsExt;

        // Run the real launch script with local stand-ins. The test PATH
        // contains no installed CLIs, so a typo cannot start a real account.
        let root = std::env::temp_dir().join(format!("vibra visualize {}", Uuid::new_v4()));
        std::fs::create_dir(&root).unwrap();
        let fixture = r#"#!/bin/sh
            set -eu
            test "$TERM_PROGRAM" = Vibra && test "$VIBRA_CHAT" = 1 || exit 2
            test -z "${REX_BLOCK-}${REX_SERVER-}${VIBRA_PANE_ID-}" || exit 3
            input=$(/bin/cat)
            case "$AGENT:$input" in
              codex:'<vibra_chat>'*'Codex Visualize'*'</vibra_chat>'*'Muéstrame un gráfico 👋') ;;
              claude:*'Codex Visualize'*|gemini:*'Codex Visualize'*) exit 5 ;;
              claude:'<vibra_chat>'*'vibra-chart'*'</vibra_chat>'*'Muéstrame un gráfico 👋'|gemini:'<vibra_chat>'*'vibra-chart'*'</vibra_chat>'*'Muéstrame un gráfico 👋') ;;
              *) exit 4 ;;
            esac
            printf '%s\n' "$EVENTS"
        "#;
        let id = Uuid::new_v4();
        let head = "Aquí está.\n\n```visualize\n";
        let tail = "<section>Mar</section>\n```";
        let reply = format!("{head}{tail}");
        for agent in ChatAgent::ALL {
            let path = root.join(agent.kind().cli_name());
            std::fs::write(&path, fixture).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
            let events = match agent {
                ChatAgent::Codex => vec![
                    json!({"type":"thread.started","thread_id":id}),
                    json!({"type":"item.completed","item":{"type":"agent_message","phase":"final_answer","text":reply}}),
                    json!({"type":"turn.completed"}),
                ],
                ChatAgent::Claude => vec![
                    json!({"type":"system","session_id":id}),
                    json!({"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":head}}}),
                    json!({"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":tail}}}),
                    json!({"type":"result","result":reply,"is_error":false}),
                ],
                ChatAgent::Gemini => vec![
                    json!({"type":"init","session_id":id}),
                    json!({"type":"message","role":"assistant","content":head}),
                    json!({"type":"message","role":"assistant","content":tail}),
                    json!({"type":"result","status":"success"}),
                ],
            };
            let stream = events
                .iter()
                .map(Value::to_string)
                .collect::<Vec<_>>()
                .join("\n");
            for thread in [None, Some(id)] {
                let req = ChatRequest {
                    directory: root.clone(),
                    agent,
                    thread,
                    prompt: "Muéstrame un gráfico 👋".into(),
                    ..request()
                };
                let launcher = agent_command(&req).unwrap();
                let script = launcher
                    .get_envs()
                    .find(|(k, _)| *k == "VIBRA_INTERNAL_POSIX_SCRIPT")
                    .unwrap()
                    .1
                    .unwrap();
                let mut cmd = Command::new("/bin/sh");
                cmd.env_clear()
                    .env("PATH", &root)
                    .env("VIBRA_CHAT_DIRECTORY", &root)
                    .env("REX_BLOCK", "old")
                    .env("REX_SERVER", "old")
                    .env("VIBRA_PANE_ID", "old")
                    .env("AGENT", agent.kind().cli_name())
                    .env("EVENTS", &stream)
                    .arg("-c")
                    .arg(script);
                let (tx, rx) = async_channel::bounded(8);
                run(cmd, &req, &AtomicBool::new(false), &tx).unwrap();
                assert_eq!(rx.try_recv(), Ok(ChatEvent::Thread(id)));
                let mut actual = String::new();
                while let Ok(event) = rx.try_recv() {
                    let ChatEvent::Text(part) = event else {
                        panic!("unexpected {event:?}");
                    };
                    actual.push_str(&part);
                }
                assert_eq!(actual, reply);
                assert_eq!(req.prompt, "Muéstrame un gráfico 👋");
            }
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn cancellation_releases_the_worker_even_if_git_never_answers() {
        let (ready, baseline) = async_channel::bounded(1);
        let (job, events) = start(request(), baseline).unwrap();
        job.stop();
        assert!(ready.is_closed());
        assert_eq!(
            events.recv_blocking(),
            Ok(ChatEvent::Finished(Err("Stopped.".into())))
        );
        assert!(!job.started());
    }

    #[test]
    fn cancelling_a_silent_agent_returns_without_waiting_for_its_descendant() {
        let (tx, _) = async_channel::bounded(4);
        let mut command = Command::new("/bin/sh");
        command.args(["-c", "cat >/dev/null; sleep 30 & wait"]);
        let start = std::time::Instant::now();
        let job = ChatJob::new(async_channel::bounded(1).1);
        let state = job.0.clone();
        let stop = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(70));
            drop(job);
        });
        assert_eq!(
            run(command, &request(), &state.cancelled, &tx)
                .unwrap_err()
                .to_string(),
            "Stopped."
        );
        stop.join().unwrap();
        assert!(start.elapsed() < Duration::from_secs(4));
    }
}
