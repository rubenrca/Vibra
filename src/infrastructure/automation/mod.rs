mod cli;
mod codex_host;
mod hooks;
mod server;
mod types;
pub mod visuals;

pub use cli::run_cli;
pub use hooks::{
    AgentHookStatus, agent_hook_status, initialize_agent_hooks, install_agent_hooks,
    uninstall_agent_hooks,
};
pub use server::AutomationServer;
pub use types::{
    AgentAttention, AgentKind, AgentRuntimeState, AutomationCommand, AutomationIncoming,
    AutomationResponse,
};

/// The bridge sends one JSON object per direction. Finish at the object's
/// closing brace, even if the peer has not closed its write half yet.
fn read_message<T: serde::de::DeserializeOwned>(
    input: impl std::io::Read,
    limit: u64,
) -> anyhow::Result<T> {
    let mut reader = std::io::BufReader::new(input.take(limit + 1));
    let message = T::deserialize(&mut serde_json::Deserializer::from_reader(&mut reader));
    anyhow::ensure!(
        reader.get_ref().limit() != 0,
        "the message exceeds {} bytes",
        limit
    );
    let message = message.map_err(std::io::Error::from)?;
    anyhow::ensure!(
        reader.buffer().iter().all(u8::is_ascii_whitespace),
        "unexpected data after the message"
    );
    Ok(message)
}

#[cfg(test)]
use cli::*;
#[cfg(test)]
use hooks::*;
#[cfg(test)]
use server::*;

#[cfg(test)]
mod tests {
    use super::types::AutomationEnvelope;
    use super::*;
    use std::fs;
    use std::os::unix::fs::{PermissionsExt, symlink};
    use std::os::unix::net::UnixStream;
    use std::path::PathBuf;
    use std::sync::mpsc;
    use std::thread;
    use std::time::{Duration, Instant};

    use serde_json::Value;
    use uuid::Uuid;

    struct TestHome(PathBuf);

    impl TestHome {
        fn new() -> Self {
            let path =
                std::env::temp_dir().join(format!("vibra automation test-{}", Uuid::new_v4()));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TestHome {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn cli_parser_only_accepts_agent_status_reporting_commands() {
        assert!(matches!(
            parse_cli_command("+agent", &["working".into()]).unwrap(),
            AutomationCommand::SetAgentState {
                state: AgentRuntimeState::Working
            }
        ));
        assert!(matches!(
            parse_cli_command(
                "+agent",
                &[
                    "presence".into(),
                    "codex".into(),
                    "waiting".into(),
                    "permission".into(),
                    "--model".into(),
                    "gpt-5.4".into(),
                    "--session".into(),
                    "session-1".into(),
                ],
            )
            .unwrap(),
            AutomationCommand::SetAgentPresence {
                kind: AgentKind::Codex,
                state: AgentRuntimeState::Waiting,
                attention: Some(AgentAttention::Permission),
                model: Some(model),
                session_id: Some(session_id),
                task_title: None,
                visualization: None,
            } if session_id == "session-1" && model == "gpt-5.4"
        ));
        assert!(matches!(
            parse_cli_command(
                "+agent",
                &["attention".into(), "claude".into(), "question".into()]
            )
            .unwrap(),
            AutomationCommand::SetAgentPresence {
                kind: AgentKind::Claude,
                state: AgentRuntimeState::Waiting,
                attention: Some(AgentAttention::Question),
                ..
            }
        ));
        assert!(matches!(
            parse_cli_command("+agent", &["clear".into()]).unwrap(),
            AutomationCommand::ClearAgentPresence { session_id: None }
        ));
        assert!(parse_cli_command("+agent", &["open".into(), "codex".into()]).is_err());
        assert!(parse_cli_command("+agent", &["prompt".into(), "reviewer".into()]).is_err());
        assert!(parse_cli_command("+agent", &["list".into()]).is_err());
        assert!(parse_cli_command("+pane", &["split".into(), "right".into()]).is_err());
        assert!(parse_cli_command("+skill", &[]).is_err());
        assert!(run_cli(&["+pane".into(), "split".into(), "right".into()]).is_err());
        assert!(run_cli(&["+skill".into()]).is_err());
    }

    #[test]
    fn agent_cli_rejects_unknown_targets_and_malformed_flags() {
        for arguments in [
            vec!["uninstall".into(), "claud".into()],
            vec!["status".into(), "cursor".into()],
            vec!["setup".into(), "--unknown".into()],
            vec!["uninstall".into(), "--dry-run".into()],
        ] {
            assert!(run_agent_setup_cli(&arguments).is_err(), "{arguments:?}");
        }
        for arguments in [
            vec!["attention", "claude", "questionn"],
            vec!["attention", "claude", "--session", "--model", "x"],
            vec!["presence", "codex", "waiting", "permisson"],
            vec![
                "presence", "codex", "waiting", "--model", "x", "--model", "y",
            ],
            vec!["clear", "--model", "x"],
            vec!["working", "unexpected"],
        ] {
            assert!(
                parse_cli_command(
                    "+agent",
                    &arguments
                        .iter()
                        .map(|value| (*value).into())
                        .collect::<Vec<_>>()
                )
                .is_err(),
                "{arguments:?}"
            );
        }
    }

    #[test]
    fn managed_hook_scripts_require_private_directories_and_regular_files() {
        let home = TestHome::new();
        let selected = [AgentKind::Claude].into_iter().collect();
        manage_agent_hooks(&home.0, &selected, AgentHookOperation::Install, false, None).unwrap();
        for directory in [home.0.join(".vibra"), home.0.join(".vibra/agent-hooks")] {
            let mode = fs::metadata(directory).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o700);
        }

        let script = home.0.join(".vibra/agent-hooks/vibra-claude.sh");
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        let status =
            manage_agent_hooks(&home.0, &selected, AgentHookOperation::Status, false, None)
                .unwrap();
        assert_eq!(status["agents"][0]["installed"], false);
        let repaired =
            manage_agent_hooks(&home.0, &selected, AgentHookOperation::Install, false, None)
                .unwrap();
        assert_eq!(repaired["agents"][0]["changed"], true);
        assert_eq!(
            fs::metadata(&script).unwrap().permissions().mode() & 0o777,
            0o700
        );

        fs::remove_file(&script).unwrap();
        let outside = home.0.join("outside.sh");
        fs::write(&outside, "unchanged").unwrap();
        symlink(&outside, &script).unwrap();
        assert!(
            manage_agent_hooks(&home.0, &selected, AgentHookOperation::Install, false, None)
                .is_err()
        );
        assert_eq!(fs::read_to_string(&outside).unwrap(), "unchanged");

        fs::remove_file(&script).unwrap();
        fs::remove_dir(home.0.join(".vibra/agent-hooks")).unwrap();
        symlink(&home.0, home.0.join(".vibra/agent-hooks")).unwrap();
        assert!(
            manage_agent_hooks(&home.0, &selected, AgentHookOperation::Install, false, None)
                .is_err()
        );
    }

    #[test]
    fn hook_setup_checks_every_provider_before_changing_any_configuration() {
        let home = TestHome::new();
        let codex_config = home.0.join(".codex/hooks.json");
        write_text_atomically(&codex_config, "invalid json", 0o600).unwrap();
        let selected = [AgentKind::Claude, AgentKind::Codex].into_iter().collect();

        let error =
            manage_agent_hooks(&home.0, &selected, AgentHookOperation::Install, false, None)
                .unwrap_err();

        assert!(error.to_string().contains("Codex"));
        assert!(!home.0.join(".claude/settings.json").exists());
        assert!(!home.0.join(".vibra/agent-hooks/vibra-claude.sh").exists());
    }

    #[test]
    fn oversized_hook_settings_are_rejected_without_overwriting_user_configuration() {
        let home = TestHome::new();
        let settings = home.0.join(".claude/settings.json");
        let content = format!("{{\"userSetting\":true}}{}", " ".repeat(4 * 1024 * 1024));
        write_text_atomically(&settings, &content, 0o600).unwrap();
        let selected = [AgentKind::Claude].into_iter().collect();

        for operation in [AgentHookOperation::Install, AgentHookOperation::Uninstall] {
            let error = manage_agent_hooks(&home.0, &selected, operation, false, None).unwrap_err();
            assert!(format!("{error:#}").contains("4 MiB"));
            assert_eq!(fs::read_to_string(&settings).unwrap(), content);
            assert!(!home.0.join(".claude/settings.json.vibra-backup").exists());
            assert!(!home.0.join(".vibra/agent-hooks/vibra-claude.sh").exists());
        }
    }

    #[test]
    fn oversized_managed_scripts_are_rejected_without_replacing_them() {
        let home = TestHome::new();
        let selected = [AgentKind::Claude].into_iter().collect();
        manage_agent_hooks(&home.0, &selected, AgentHookOperation::Install, false, None).unwrap();
        let settings = home.0.join(".claude/settings.json");
        let original_settings = fs::read(&settings).unwrap();
        let script = home.0.join(".vibra/agent-hooks/vibra-claude.sh");
        let content = "#".repeat(64 * 1024 + 1);
        fs::write(&script, &content).unwrap();

        let error =
            manage_agent_hooks(&home.0, &selected, AgentHookOperation::Install, false, None)
                .unwrap_err();
        assert!(format!("{error:#}").contains("64 KiB"));
        assert_eq!(fs::read(&settings).unwrap(), original_settings);
        assert_eq!(fs::read_to_string(&script).unwrap(), content);
    }

    #[test]
    fn agent_setup_merges_hooks_and_uninstall_leaves_user_hooks() {
        let home = TestHome::new();
        let claude_settings = home.0.join(".claude/settings.json");
        let codex_hooks = home.0.join(".codex/hooks.json");
        let existing =
            r#"{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"echo keep"}]}]}}"#;
        write_text_atomically(&claude_settings, existing, 0o600).unwrap();
        write_text_atomically(&codex_hooks, existing, 0o600).unwrap();
        let agents = [AgentKind::Claude, AgentKind::Codex].into_iter().collect();

        let report =
            manage_agent_hooks(&home.0, &agents, AgentHookOperation::Install, false, None).unwrap();
        assert!(
            report["agents"]
                .as_array()
                .unwrap()
                .iter()
                .all(|agent| agent["changed"] == true)
        );
        assert!(home.0.join(".vibra/agent-hooks/vibra-claude.sh").exists());
        assert!(home.0.join(".vibra/agent-hooks/vibra-codex.sh").exists());
        assert!(!home.0.join(".codex/config.toml").exists());

        for path in [&claude_settings, &codex_hooks] {
            let config: Value = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
            let handlers: Vec<_> = config["hooks"]
                .as_object()
                .unwrap()
                .values()
                .flat_map(|groups| groups.as_array().unwrap())
                .flat_map(|group| group["hooks"].as_array().unwrap())
                .collect();
            assert!(
                handlers
                    .iter()
                    .any(|handler| handler["command"] == "echo keep")
            );
            assert!(handlers.iter().any(|handler| {
                handler["command"]
                    .as_str()
                    .is_some_and(|command| command.contains(".vibra/agent-hooks"))
                    && handler["timeout"] == 3
                    && handler.get("async").is_none()
            }));
        }

        let repeat =
            manage_agent_hooks(&home.0, &agents, AgentHookOperation::Install, false, None).unwrap();
        assert!(
            repeat["agents"]
                .as_array()
                .unwrap()
                .iter()
                .all(|agent| agent["changed"] == false)
        );

        fs::write(
            home.0.join(".vibra/agent-hooks/vibra-codex.sh"),
            "#!/bin/sh\nexit 0\n",
        )
        .unwrap();
        let status =
            manage_agent_hooks(&home.0, &agents, AgentHookOperation::Status, false, None).unwrap();
        assert_eq!(status["agents"][0]["installed"], true);
        assert_eq!(status["agents"][1]["installed"], false);
        let repaired =
            manage_agent_hooks(&home.0, &agents, AgentHookOperation::Install, false, None).unwrap();
        assert_eq!(repaired["agents"][1]["changed"], true);

        manage_agent_hooks(&home.0, &agents, AgentHookOperation::Uninstall, false, None).unwrap();
        assert!(!home.0.join(".vibra/agent-hooks/vibra-claude.sh").exists());
        assert!(!home.0.join(".vibra/agent-hooks/vibra-codex.sh").exists());
        for path in [&claude_settings, &codex_hooks] {
            let config: Value = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
            assert_eq!(
                config["hooks"]["Stop"][0]["hooks"][0]["command"],
                "echo keep"
            );
        }
    }

    #[test]
    fn agent_hook_status_reads_each_agent_from_a_report() {
        let status = agent_hook_status_from_report(&serde_json::json!({
            "agents": [
                { "agent": "Claude", "installed": true },
                { "agent": "Codex", "installed": false },
            ]
        }));

        assert!(status.claude_installed);
        assert!(!status.codex_installed);
        assert!(status.any_installed());
        assert!(!status.all_installed());
    }

    #[test]
    fn repairing_a_managed_hook_does_not_rewrite_neighboring_user_hooks() {
        let command = "'/tmp/vibra hook.sh' prompt";
        let mut config = serde_json::json!({
            "hooks": {
                "UserPromptSubmit": [{
                    "matcher": "old-matcher",
                    "hooks": [
                        {
                            "type": "command",
                            "command": command,
                            "timeout": 1,
                            "async": true
                        },
                        { "type": "command", "command": "echo user-hook" }
                    ]
                }]
            }
        });

        assert!(
            ensure_hook_entry(
                &mut config,
                "UserPromptSubmit",
                Some("new-matcher"),
                command
            )
            .unwrap()
        );
        let groups = config["hooks"]["UserPromptSubmit"].as_array().unwrap();
        assert!(groups.iter().any(|group| {
            group["matcher"] == "old-matcher"
                && group["hooks"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|handler| handler["command"] == "echo user-hook")
        }));
        assert!(groups.iter().any(|group| {
            group["matcher"] == "new-matcher"
                && group["hooks"].as_array().unwrap().iter().any(|handler| {
                    handler["command"] == command
                        && handler["timeout"] == 3
                        && handler.get("async").is_none()
                })
        }));
    }

    #[test]
    fn hook_events_normalize_to_presence_commands() {
        let session = serde_json::json!({ "session_id": "session-1" });
        assert!(matches!(
            agent_hook_command(AgentKind::Codex, "prompt", &session).unwrap().unwrap(),
            AutomationCommand::SetAgentPresence {
                kind: AgentKind::Codex,
                state: AgentRuntimeState::Working,
                attention: None,
                model: None,
                session_id: Some(session_id),
                task_title: None,
                visualization: None,
            } if session_id == "session-1"
        ));
        assert!(matches!(
            agent_hook_command(
                AgentKind::Codex,
                "prompt",
                &serde_json::json!({ "session_id": "session-2", "model": { "id": "gpt-5.4" } }),
            )
            .unwrap()
            .unwrap(),
            AutomationCommand::SetAgentPresence {
                model: Some(model),
                ..
            } if model == "gpt-5.4"
        ));
        assert!(matches!(
            agent_hook_command(
                AgentKind::Claude,
                "notification",
                &serde_json::json!({ "notification_type": "permission_prompt" }),
            )
            .unwrap()
            .unwrap(),
            AutomationCommand::SetAgentPresence {
                kind: AgentKind::Claude,
                state: AgentRuntimeState::Waiting,
                attention: Some(AgentAttention::Permission),
                ..
            }
        ));
        assert!(matches!(
            agent_hook_command(AgentKind::Codex, "session-end", &session).unwrap().unwrap(),
            AutomationCommand::ClearAgentPresence {
                session_id: Some(session_id),
            } if session_id == "session-1"
        ));
    }

    #[test]
    fn hook_events_cover_failures_compaction_questions_and_subagents() {
        let state = |kind, event, payload: Value| match agent_hook_command(kind, event, &payload)
            .unwrap()
        {
            Some(AutomationCommand::SetAgentPresence {
                state, attention, ..
            }) => Some((state, attention)),
            Some(other) => panic!("unexpected {other:?}"),
            None => None,
        };
        let idle = Some((AgentRuntimeState::Idle, None));
        let working = Some((AgentRuntimeState::Working, None));
        let claude = AgentKind::Claude;
        assert_eq!(state(claude, "stop-failure", serde_json::json!({})), idle);
        assert_eq!(
            state(claude, "tool-failure", serde_json::json!({})),
            working
        );
        assert_eq!(
            state(
                claude,
                "compact",
                serde_json::json!({ "trigger": "manual" })
            ),
            idle
        );
        assert_eq!(
            state(claude, "compact", serde_json::json!({ "trigger": "auto" })),
            None
        );
        assert_eq!(
            state(
                claude,
                "ask",
                serde_json::json!({ "tool_name": "AskUserQuestion" })
            ),
            Some((AgentRuntimeState::Waiting, Some(AgentAttention::Question)))
        );
        assert_eq!(
            state(
                claude,
                "permission",
                serde_json::json!({ "tool_name": "ExitPlanMode" })
            ),
            Some((AgentRuntimeState::Waiting, Some(AgentAttention::Plan)))
        );
        assert_eq!(
            state(
                AgentKind::Codex,
                "permission",
                serde_json::json!({ "tool_name": "Bash" })
            ),
            Some((AgentRuntimeState::Waiting, Some(AgentAttention::Permission)))
        );
        for source in ["startup", "resume", "clear"] {
            assert_eq!(
                state(
                    claude,
                    "session-start",
                    serde_json::json!({ "source": source })
                ),
                idle
            );
        }
        assert_eq!(
            state(
                claude,
                "session-start",
                serde_json::json!({ "source": "compact" })
            ),
            None,
            "a compaction restart happens mid-turn"
        );
        assert_eq!(
            state(
                claude,
                "stop-failure",
                serde_json::json!({ "agent_id": "a1" })
            ),
            None,
            "a subagent's failure does not end the lead's turn"
        );
        assert!(agent_hook_command(AgentKind::Codex, "ask", &Value::Null).is_err());
    }

    #[test]
    fn claude_hook_events_follow_the_installed_release() {
        let home = TestHome::new();
        let selected: std::collections::HashSet<_> = [AgentKind::Claude].into_iter().collect();
        let settings = home.0.join(".claude/settings.json");
        let slots = || -> Vec<String> {
            let config: Value =
                serde_json::from_str(&fs::read_to_string(&settings).unwrap()).unwrap();
            config["hooks"]
                .as_object()
                .unwrap()
                .keys()
                .cloned()
                .collect()
        };
        let status = |version| {
            manage_agent_hooks(
                &home.0,
                &selected,
                AgentHookOperation::Status,
                false,
                version,
            )
            .unwrap()["agents"][0]
                .clone()
        };

        // An unknown release gets only the events every release accepts.
        manage_agent_hooks(&home.0, &selected, AgentHookOperation::Install, false, None).unwrap();
        assert!(slots().contains(&"PreToolUse".to_owned()));
        assert!(!slots().contains(&"StopFailure".to_owned()));
        assert_eq!(status(None)["installed"], true);

        // A known current release is missing events: outdated until upgraded.
        let current = Some([2, 1, 307]);
        assert_eq!(status(current)["installed"], false);
        assert_eq!(status(current)["outdated"], true);
        manage_agent_hooks(
            &home.0,
            &selected,
            AgentHookOperation::Install,
            false,
            current,
        )
        .unwrap();
        for slot in ["StopFailure", "PostToolUseFailure", "PostCompact"] {
            assert!(slots().contains(&slot.to_owned()), "{slot}");
        }
        assert_eq!(status(current)["installed"], true);
        assert_eq!(status(current)["version"], "2.1.307");
        // Without a version, nothing a version-aware install wrote is removed.
        manage_agent_hooks(&home.0, &selected, AgentHookOperation::Install, false, None).unwrap();
        assert!(slots().contains(&"StopFailure".to_owned()));

        // An older release would reject the newer events: they are retired.
        let old = Some([2, 0, 60]);
        assert_eq!(status(old)["installed"], false);
        manage_agent_hooks(&home.0, &selected, AgentHookOperation::Install, false, old).unwrap();
        assert!(!slots().contains(&"StopFailure".to_owned()));
        assert!(!slots().contains(&"PostCompact".to_owned()));
        assert!(slots().contains(&"PostToolUseFailure".to_owned()));
        assert_eq!(status(old)["installed"], true);
    }

    #[test]
    fn installed_claude_release_is_the_older_of_its_records() {
        let home = TestHome::new();
        assert_eq!(installed_claude_version(&home.0), None);
        write_text_atomically(
            &home.0.join(".claude.json"),
            r#"{"lastReleaseNotesSeen":"2.1.90"}"#,
            0o600,
        )
        .unwrap();
        assert_eq!(installed_claude_version(&home.0), Some([2, 1, 90]));
        fs::create_dir_all(home.0.join(".local/bin")).unwrap();
        symlink(
            home.0.join(".local/share/claude/versions/2.1.307"),
            home.0.join(".local/bin/claude"),
        )
        .unwrap();
        assert_eq!(installed_claude_version(&home.0), Some([2, 1, 90]));
        write_text_atomically(
            &home.0.join(".claude.json"),
            r#"{"lastReleaseNotesSeen":"2.2.0"}"#,
            0o600,
        )
        .unwrap();
        assert_eq!(installed_claude_version(&home.0), Some([2, 1, 307]));
        assert_eq!(parse_cli_version("1.0.64-beta.1"), Some([1, 0, 64]));
        assert_eq!(parse_cli_version("2.1"), None);
        assert_eq!(parse_cli_version("v2.1.3"), None);
    }

    #[test]
    fn complete_messages_do_not_need_eof_and_incomplete_or_excess_data_is_rejected() {
        use std::io::Write;
        let (mut client, server) = UnixStream::pair().unwrap();
        server.set_nonblocking(true).unwrap();
        let data = br#"{"ok":true}"#;
        client.write_all(data).unwrap();
        let limit = data.len() as u64;
        assert!(
            read_message::<AutomationResponse>(server, limit)
                .unwrap()
                .ok
        );
        assert!(read_message::<AutomationResponse>(&data[..], limit - 1).is_err());
        assert!(read_message::<AutomationResponse>(&data[..data.len() - 1], limit).is_err());
        assert!(read_message::<Value>(&b"{}{}"[..], limit).is_err());
    }

    #[test]
    fn detached_requests_are_acknowledged_without_waiting_for_the_ui() {
        let server = AutomationServer::start().unwrap();
        let path = server.path().to_path_buf();
        let client = thread::spawn(move || {
            let mut stream = UnixStream::connect(path).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            serde_json::to_writer(
                &mut stream,
                &AutomationEnvelope {
                    pane_id: Uuid::new_v4(),
                    token: Uuid::new_v4(),
                    command: AutomationCommand::SetAgentState {
                        state: AgentRuntimeState::Working,
                    },
                    detached: true,
                },
            )
            .unwrap();
            stream.shutdown(std::net::Shutdown::Write).unwrap();
            serde_json::from_reader::<_, AutomationResponse>(stream).unwrap()
        });
        let started = Instant::now();
        assert!(client.join().unwrap().ok);
        assert!(started.elapsed() < Duration::from_secs(2));
        // The update itself is still queued for the UI, in order.
        let incoming = server.receiver().try_recv().unwrap();
        assert!(incoming.envelope.detached);
    }

    #[test]
    fn unix_socket_round_trips_a_capability_request() {
        let server = AutomationServer::start().unwrap();
        let path = server.path().to_path_buf();
        let pane_id = Uuid::new_v4();
        let token = Uuid::new_v4();
        let client = thread::spawn(move || {
            let mut stream = UnixStream::connect(path).unwrap();
            serde_json::to_writer(
                &mut stream,
                &AutomationEnvelope {
                    pane_id,
                    token,
                    command: AutomationCommand::SetAgentState {
                        state: AgentRuntimeState::Idle,
                    },
                    detached: false,
                },
            )
            .unwrap();
            stream.shutdown(std::net::Shutdown::Write).unwrap();
            serde_json::from_reader::<_, AutomationResponse>(stream).unwrap()
        });

        let incoming = server.receiver().recv_blocking().unwrap();
        assert_eq!(incoming.envelope.pane_id, pane_id);
        assert_eq!(incoming.envelope.token, token);
        incoming
            .response
            .send(AutomationResponse::success(
                serde_json::json!({ "count": 1 }),
            ))
            .unwrap();

        let response = client.join().unwrap();
        assert!(response.ok);
        assert_eq!(response.data.unwrap()["count"], 1);
    }

    #[test]
    fn automation_server_stops_when_its_socket_path_was_removed() {
        let server = AutomationServer::start().unwrap();
        fs::remove_file(server.path()).unwrap();
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            drop(server);
            tx.send(()).unwrap();
        });
        rx.recv_timeout(Duration::from_secs(1))
            .expect("automation server blocked during shutdown");
    }

    #[test]
    fn automation_server_accepts_a_second_request_while_the_first_is_pending() {
        let server = AutomationServer::start().unwrap();
        let path = server.path().to_path_buf();
        let start_client = |path: PathBuf| {
            thread::spawn(move || {
                let mut stream = UnixStream::connect(path).unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                stream
                    .set_write_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                serde_json::to_writer(
                    &mut stream,
                    &AutomationEnvelope {
                        pane_id: Uuid::new_v4(),
                        token: Uuid::new_v4(),
                        command: AutomationCommand::SetAgentState {
                            state: AgentRuntimeState::Idle,
                        },
                        detached: false,
                    },
                )
                .unwrap();
                stream.shutdown(std::net::Shutdown::Write).unwrap();
                serde_json::from_reader::<_, AutomationResponse>(stream).unwrap()
            })
        };

        let first_client = start_client(path.clone());
        let receiver = server.receiver();
        let first_deadline = Instant::now() + Duration::from_secs(5);
        let first = loop {
            match receiver.try_recv() {
                Ok(incoming) => break incoming,
                Err(async_channel::TryRecvError::Empty) if Instant::now() < first_deadline => {
                    thread::sleep(Duration::from_millis(5));
                }
                Err(error) => panic!("first automation request did not arrive: {error}"),
            }
        };
        let second_client = start_client(path);
        let (incoming_tx, incoming_rx) = mpsc::channel();
        let relay = thread::spawn(move || incoming_tx.send(receiver.recv_blocking()).unwrap());

        let (second, concurrent) = match incoming_rx.recv_timeout(Duration::from_secs(2)) {
            Ok(second) => (second.unwrap(), true),
            Err(_) => {
                first
                    .response
                    .send(AutomationResponse::success(Value::Null))
                    .unwrap();
                let second = incoming_rx.recv_timeout(Duration::from_secs(5)).unwrap();
                (second.unwrap(), false)
            }
        };
        second
            .response
            .send(AutomationResponse::success(Value::Null))
            .unwrap();
        if concurrent {
            first
                .response
                .send(AutomationResponse::success(Value::Null))
                .unwrap();
        }

        relay.join().unwrap();
        assert!(first_client.join().unwrap().ok);
        assert!(second_client.join().unwrap().ok);
        assert!(concurrent, "the first response blocked the second request");
    }

    #[test]
    fn enqueue_fails_closed_when_the_request_channel_is_full() {
        let (sender, receiver) = async_channel::bounded(1);
        let (tx, _rx) = mpsc::channel();
        enqueue_automation_request(
            &sender,
            AutomationIncoming {
                envelope: AutomationEnvelope {
                    pane_id: Uuid::new_v4(),
                    token: Uuid::new_v4(),
                    command: AutomationCommand::SetAgentState {
                        state: AgentRuntimeState::Idle,
                    },
                    detached: false,
                },
                response: tx,
            },
        )
        .unwrap();
        let (tx, _rx) = mpsc::channel();
        let error = enqueue_automation_request(
            &sender,
            AutomationIncoming {
                envelope: AutomationEnvelope {
                    pane_id: Uuid::new_v4(),
                    token: Uuid::new_v4(),
                    command: AutomationCommand::SetAgentState {
                        state: AgentRuntimeState::Idle,
                    },
                    detached: false,
                },
                response: tx,
            },
        )
        .unwrap_err();
        assert_eq!(error, "too many automation requests");
        drop(receiver);
    }
}
