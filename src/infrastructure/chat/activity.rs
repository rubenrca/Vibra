//! Translate provider events into a small, bounded set of UI facts. Tool inputs,
//! tool results, reasoning, child prompts and child IDs stay out of the transcript.
use anyhow::Result;
use async_channel::Sender;
use serde_json::Value;
use std::collections::HashMap;

use super::{ChatEvent, Decoder};
use crate::domain::chat::{Progress, StepKind};

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Active,
    Done,
    Failed,
}

#[derive(Default)]
pub(super) struct Workers(HashMap<String, State>);

impl Workers {
    fn set(&mut self, id: &str, state: State) {
        if !id.is_empty() && id.len() <= 128 && (self.0.len() < 128 || self.0.contains_key(id)) {
            self.0.insert(id.to_owned(), state);
        }
    }

    fn publish(&self, tx: &Sender<ChatEvent>) -> Result<()> {
        if !self.0.is_empty() {
            tx.send_blocking(ChatEvent::Subagents(Progress {
                total: self.0.len(),
                completed: self.0.values().filter(|s| **s == State::Done).count(),
                failed: self.0.values().filter(|s| **s == State::Failed).count(),
            }))?;
        }
        Ok(())
    }

    fn codex(&mut self, item: &Value, tx: &Sender<ChatEvent>) -> Result<()> {
        if matches!(item["tool"].as_str(), Some("spawn_agent" | "followup_task")) {
            for id in item["receiver_thread_ids"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                self.set(id, State::Active);
            }
        }
        if let Some(states) = item["agents_states"].as_object() {
            for (id, agent) in states {
                let state = match agent["status"].as_str() {
                    Some("running" | "pending_init") => State::Active,
                    Some("completed") => State::Done,
                    Some("interrupted" | "errored" | "not_found") => State::Failed,
                    _ => continue,
                };
                self.set(id, state);
            }
        }
        self.publish(tx)
    }
}

fn tool_kind(name: &str) -> StepKind {
    match name {
        "Read" | "read_file" | "read_many_files" | "list_directory" => StepKind::Read,
        "Grep"
        | "Glob"
        | "WebSearch"
        | "WebFetch"
        | "grep_search"
        | "search_file_content"
        | "glob"
        | "web_fetch"
        | "google_web_search" => StepKind::Search,
        "Bash" | "run_shell_command" | "exec_command" | "shell" => StepKind::Command,
        "Edit" | "MultiEdit" | "Write" | "NotebookEdit" | "write_file" | "replace"
        | "apply_patch" => StepKind::Edit,
        "Agent" | "Task" | "delegate_to_agent" | "spawn_agent" => StepKind::Delegate,
        "TodoWrite" | "write_todos" | "update_plan" => StepKind::Plan,
        _ => StepKind::Tool,
    }
}

/// Distinguish common inspection tools from other shell work without
/// recording the command, its arguments, paths, search terms or output.
fn command_kind(command: &str) -> StepKind {
    fn binary(s: &str) -> &str {
        s.rsplit('/').next().unwrap_or_default()
    }
    let mut words = command.split_ascii_whitespace();
    let mut program = binary(words.next().unwrap_or_default());
    if matches!(program, "sh" | "bash" | "zsh" | "fish")
        && matches!(words.next(), Some("-c" | "-lc"))
    {
        program = binary(words.next().unwrap_or_default().trim_matches(['\'', '"']));
    }
    match program {
        "rg" | "grep" | "find" | "fd" | "ag" => StepKind::Search,
        "cat" | "head" | "tail" | "ls" | "less" | "wc" | "stat" => StepKind::Read,
        "sed" if words.next() == Some("-n") => StepKind::Read,
        "git"
            if matches!(
                words.next(),
                Some("log" | "diff" | "status" | "show" | "ls-files")
            ) =>
        {
            StepKind::Read
        }
        _ => StepKind::Command,
    }
}

fn plan(items: &Value, tx: &Sender<ChatEvent>) -> Result<()> {
    if let Some(items) = items.as_array() {
        tx.send_blocking(ChatEvent::Plan(Progress {
            total: items.len(),
            completed: items
                .iter()
                .filter(|item| item["completed"] == true || item["status"] == "completed")
                .count(),
            failed: 0,
        }))?;
    }
    Ok(())
}

impl Decoder {
    pub(super) fn tool(&mut self, tool: &Value, tx: &Sender<ChatEvent>) -> Result<()> {
        let name = tool["name"]
            .as_str()
            .or_else(|| tool["tool_name"].as_str())
            .unwrap_or_default();
        let kind = tool_kind(name);
        tx.send_blocking(ChatEvent::Activity(kind))?;
        if kind == StepKind::Delegate
            && let Some(id) = tool["id"].as_str().or_else(|| tool["tool_id"].as_str())
        {
            self.workers.set(id, State::Active);
            self.workers.publish(tx)?;
        }
        if kind == StepKind::Plan {
            plan(&tool["input"]["todos"], tx)?;
            plan(&tool["parameters"]["todos"], tx)?;
        }
        Ok(())
    }

    pub(super) fn tool_done(&mut self, result: &Value, tx: &Sender<ChatEvent>) -> Result<()> {
        if let Some(id) = result["tool_use_id"]
            .as_str()
            .or_else(|| result["tool_id"].as_str())
            && self.workers.0.contains_key(id)
        {
            let failed = result["is_error"] == true || result["status"] == "error";
            self.workers
                .set(id, if failed { State::Failed } else { State::Done });
            self.workers.publish(tx)?;
        }
        tx.send_blocking(ChatEvent::Working)?;
        Ok(())
    }

    pub(super) fn codex_item(
        &mut self,
        phase: &str,
        item: &Value,
        tx: &Sender<ChatEvent>,
    ) -> Result<()> {
        let start = phase == "item.started";
        let done = phase == "item.completed";
        let kind = match item["type"].as_str() {
            Some("agent_message") => {
                if done && let Some(text) = item["text"].as_str() {
                    if item["phase"] == "commentary" {
                        tx.send_blocking(ChatEvent::Update(text.chars().take(1200).collect()))?;
                    } else {
                        self.text(tx, text, true)?;
                    }
                }
                return Ok(());
            }
            Some("todo_list") => {
                plan(&item["items"], tx)?;
                StepKind::Plan
            }
            Some("collab_tool_call") => {
                self.workers.codex(item, tx)?;
                StepKind::Delegate
            }
            Some("command_execution") => command_kind(item["command"].as_str().unwrap_or_default()),
            // Codex reports a file change only on completion.
            Some("file_change") if done => {
                tx.send_blocking(ChatEvent::Activity(StepKind::Edit))?;
                tx.send_blocking(ChatEvent::Working)?;
                return Ok(());
            }
            Some("web_search") => StepKind::Search,
            Some("mcp_tool_call" | "tool_call") => {
                tool_kind(item["tool"].as_str().unwrap_or_default())
            }
            _ => return Ok(()),
        };
        if start || (done && item["type"] == "tool_call") {
            tx.send_blocking(ChatEvent::Activity(kind))?;
        }
        if done {
            tx.send_blocking(ChatEvent::Working)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::chat::ChatAgent;
    use serde_json::json;

    #[test]
    fn public_updates_and_summary_counts_never_leak_into_the_final_reply() {
        let mut decoder = Decoder::default();
        let (tx, rx) = async_channel::bounded(32);
        for event in [
            json!({"type":"item.completed","item":{"type":"reasoning","text":"hidden"}}),
            json!({"type":"item.completed","item":{"type":"agent_message","phase":"commentary","text":"Checking the issue"}}),
            json!({"type":"item.updated","item":{"type":"todo_list","items":[{"completed":true,"text":"hidden"},{"completed":false}]}}),
            json!({"type":"item.started","item":{"type":"collab_tool_call","tool":"spawn_agent","prompt":"hidden","receiver_thread_ids":["id1"]}}),
            json!({"type":"item.completed","item":{"type":"collab_tool_call","tool":"wait","agents_states":{"id1":{"status":"completed","message":"hidden"},"id2":{"status":"errored","message":"hidden"}}}}),
            json!({"type":"item.completed","item":{"type":"file_change","changes":[{"path":"hidden"}]}}),
            json!({"type":"item.completed","item":{"type":"agent_message","phase":"final_answer","text":"Done."}}),
        ] {
            decoder.consume(ChatAgent::Codex, &event, &tx).unwrap();
        }
        let events: Vec<_> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
        assert!(!format!("{events:?}").contains("hidden"));
        assert!(events.contains(&ChatEvent::Update("Checking the issue".into())));
        assert!(events.contains(&ChatEvent::Plan(Progress {
            total: 2,
            completed: 1,
            failed: 0
        })));
        assert!(events.contains(&ChatEvent::Subagents(Progress {
            total: 2,
            completed: 1,
            failed: 1
        })));
        assert!(events.contains(&ChatEvent::Activity(StepKind::Edit)));
        assert_eq!(events.last(), Some(&ChatEvent::Text("Done.".into())));
        assert_eq!(decoder.written, 5);
    }

    #[test]
    fn claude_tasks_are_counted_once_and_gemini_tools_are_categorized() {
        let mut decoder = Decoder::default();
        let (tx, rx) = async_channel::bounded(24);
        let task = json!({"type":"assistant","message":{"content":[{"type":"tool_use","name":"Agent","id":"one","input":{"prompt":"private"}}]}});
        decoder.consume(ChatAgent::Claude, &task, &tx).unwrap();
        decoder.consume(ChatAgent::Claude, &task, &tx).unwrap();
        decoder.consume(ChatAgent::Claude,&json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"one","content":"private"}]}}),&tx).unwrap();
        decoder.consume(ChatAgent::Gemini,&json!({"type":"tool_use","tool_name":"read_file","parameters":{"file_path":"private"}}),&tx).unwrap();
        let events: Vec<_> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
        assert!(events.contains(&ChatEvent::Subagents(Progress {
            total: 1,
            completed: 1,
            failed: 0
        })));
        assert!(!format!("{events:?}").contains("private"));
        assert_eq!(events.last(), Some(&ChatEvent::Activity(StepKind::Read)));
    }

    #[test]
    fn shell_work_has_terse_labels_without_exposing_arguments() {
        for (cmd, kind) in [
            ("/bin/zsh -lc 'rg private src'", StepKind::Search),
            ("/bin/sh -c 'cat path'", StepKind::Read),
            ("/usr/bin/git diff HEAD", StepKind::Read),
            ("sed -i '' update", StepKind::Command),
            ("cargo test", StepKind::Command),
        ] {
            assert_eq!(command_kind(cmd), kind);
        }
    }
}
