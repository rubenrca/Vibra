use super::*;
use crate::domain::workspace::PaneSplitDirection;
use crate::ui::terminal::TerminalInsertStatus;
use crate::ui::workspace_view::{WorkspaceSection, tests::open_recording_workspace};
use gpui::{Focusable, Modifiers, VisualTestContext};

#[test]
fn saved_chat_board_keeps_latest_frames_in_the_current_conversation_only() {
    use crate::domain::chat::{ChatSession, visualize::Source};
    let mut chat: ChatSession = serde_json::from_value(serde_json::json!({
        "agent":"claude",
        "turns":[
            {"timestamp":1, "prompt":"Past", "reply":"```vibra-artifact Previous\nOld chat\n```"},
            {"timestamp":2, "contextReset":true, "prompt":"Design", "reply":"```vibra-artifact A\nFirst\n```\n\n```vibra-artifact B\nSecond\n```"},
            {"timestamp":3, "prompt":"Update", "reply":"```visualize A\nFinal\n```", "work":{"continuedArtifact":true}},
            {"timestamp":4, "prompt":"@Visualize", "reply":"```vibra-artifact Inline\nInline\n```", "work":{"continuedArtifact":true}},
            {"timestamp":5, "prompt":"Failed", "reply":"```vibra-artifact Failed\nCancelled\n```", "error":"Cancelled"},
            {"timestamp":6, "prompt":"What changed?", "reply":"Shorter title."}
        ]
    })).unwrap();
    for agent in ChatAgent::ALL {
        chat.agent = agent;
        let frames = saved_chat_board(&chat);
        assert_eq!(frames.len(), 2);
        assert_eq!(frames[0].visual.title, "B");
        assert_eq!(frames[1].visual.title, "A");
        assert!(matches!(&frames[1].visual.source, Source::Inline(body) if body.trim() == "Final"));
    }
    Arc::make_mut(chat.turns.back_mut().unwrap()).context_reset = true;
    assert!(saved_chat_board(&chat).is_empty());
}

#[test]
fn saved_chat_board_uses_the_recorded_codex_thread_for_file_references() {
    use crate::domain::chat::ChatSession;
    let thread = Uuid::parse_str("019b5750-7c72-7777-8050-07645fda4e5b").unwrap();
    let mut chat: ChatSession = serde_json::from_value(serde_json::json!({
        "threadId":Uuid::new_v4(),
        "turns":[{
            "timestamp":1, "prompt":"Design", "reply":r#"::codex-inline-vis{file="artifact-old.html"}"#,
            "work":{"visualizationThread":thread},
        }]
    })).unwrap();
    let board = saved_chat_board(&chat);
    assert_eq!(board.len(), 1);
    assert_eq!(board[0].thread, Some(thread));
    chat.agent = ChatAgent::Gemini;
    assert!(saved_chat_board(&chat).is_empty());
    chat.agent = ChatAgent::Codex;
    chat.thread_id = None;
    Arc::make_mut(chat.turns.back_mut().unwrap()).work = None;
    assert!(saved_chat_board(&chat).is_empty());
}

#[test]
fn a_chat_name_fits_a_breadcrumb_without_cutting_a_sentence_in_half() {
    assert_eq!(
        chat_title("  Investigate the retry. Check the CLI too."),
        "Investigate the retry"
    );
    assert_eq!(chat_title("What changed?\n\nDetails"), "What changed?");
    let title = chat_title(&"顔".repeat(96));
    assert!(title.chars().count() <= 72 && title.ends_with('…'));
}

#[gpui::test]
fn tab_bar_opens_the_default_or_a_specific_session_without_replacing_panes(
    cx: &mut gpui::TestAppContext,
) {
    let (root, snapshot, _, window) = open_recording_workspace(cx, "tab-session-picker");
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    cx.run_until_parked();
    let spaces = cx
        .debug_bounds("spaces-heading")
        .expect("Spaces is always visible");
    let agents = cx
        .debug_bounds("agents-heading")
        .expect("Agents is visible even when idle");
    assert!(agents.top() > spaces.bottom());
    let plus = cx.debug_bounds("tab-bar-new-tab").expect("New tab");
    cx.simulate_click(plus.center(), Modifiers::none());
    cx.run_until_parked();
    let id = window
        .update(&mut cx, |view, window, cx| {
            let id = view.snapshot.selected_session().unwrap().id;
            assert!(view.snapshot.chat(id).is_some());
            assert!(!view.terminals.contains_key(&id));
            assert!(
                view.chats[&id]
                    .composer
                    .read(cx)
                    .focus_handle(cx)
                    .is_focused(window)
            );
            assert_eq!(view.terminals.len(), snapshot.terminal_sessions().count());
            id
        })
        .unwrap();
    let launch = cx
        .debug_bounds(Box::leak(format!("launch-terminal-{id}").into_boxed_str()))
        .expect("shell shortcut on the welcome screen");
    cx.simulate_click(launch.center(), Modifiers::none());
    cx.run_until_parked();
    window
        .update(&mut cx, |view, _, cx| {
            assert_eq!(view.snapshot.selected_session().unwrap().id, id);
            assert!(view.terminals.contains_key(&id));
            assert!(view.snapshot.chat(id).is_none());
            assert!(!view.chats.contains_key(&id));
            view.settings.new_session_mode = NewSessionMode::Terminal;
            cx.notify();
        })
        .unwrap();
    cx.run_until_parked();
    let plus = cx.debug_bounds("tab-bar-new-tab").unwrap();
    cx.simulate_click(plus.center(), Modifiers::none());
    cx.run_until_parked();
    window
        .update(&mut cx, |view, _, _| {
            let current = view.snapshot.selected_session().unwrap().id;
            assert_ne!(current, id);
            assert!(view.terminals.contains_key(&current));
        })
        .unwrap();
    let plus = cx.debug_bounds("tab-bar-new-tab").unwrap();
    cx.simulate_mouse_down(plus.center(), gpui::MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(plus.center(), gpui::MouseButton::Right, Modifiers::none());
    cx.run_until_parked();
    let primary = cx.debug_bounds("context-menu-item-0").expect("Terminal");
    assert!(primary.top() >= plus.bottom());
    let alt = cx.debug_bounds("context-menu-item-1").expect("Chat");
    cx.simulate_click(alt.center(), Modifiers::none());
    window
        .update(&mut cx, |view, window, _| {
            assert!(view.snapshot.selected_session().unwrap().chat.is_some());
            assert_eq!(
                view.terminals.len(),
                snapshot.terminal_sessions().count() + 2
            );
            window.remove_window();
        })
        .unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn a_chat_can_share_a_split_and_receive_review_text_without_sending(cx: &mut gpui::TestAppContext) {
    let (root, snapshot, inputs, window) = open_recording_workspace(cx, "chat-split");
    let n = snapshot.terminal_sessions().count();
    let chat = window
        .update(cx, |view, window, cx| {
            view.new_chat(window, cx);
            let chat = view.snapshot.selected_session().unwrap().id;
            view.split_pane_for(chat, PaneSplitDirection::Right, window, cx);
            let terminal = view.snapshot.selected_session().unwrap().id;
            assert_ne!(terminal, chat);
            assert_eq!(view.terminals.len(), n + 1);
            assert!(view.terminals.contains_key(&terminal));
            assert!(view.snapshot.chat(chat).is_some());
            let result = view.send_review_to_agent("Explain this diff", Uuid::new_v4(), cx);
            assert!(result == TerminalInsertStatus::Accepted);
            assert_eq!(view.snapshot.selected_session().unwrap().id, chat);
            assert_eq!(
                view.chats[&chat].composer.read(cx).text(),
                "Explain this diff"
            );
            assert!(!view.chats[&chat].running());
            assert!(view.snapshot.chat(chat).unwrap().turns.is_empty());
            view.close_pane(terminal, window, cx);
            view.open_pane(chat, window, cx);
            chat
        })
        .unwrap();
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    cx.run_until_parked();
    cx.simulate_keystrokes("shift-enter");
    cx.simulate_input("Next");
    window
        .update(&mut cx, |view, window, cx| {
            assert_eq!(
                view.chats[&chat].composer.read(cx).text(),
                "Explain this diff\nNext"
            );
            assert!(inputs.lock().unwrap().is_empty());
            view.launch_terminal(chat, None, window, cx);
            assert!(view.snapshot.selected_session().unwrap().chat.is_none());
            assert_eq!(
                view.chats[&chat].composer.read(cx).text(),
                "Explain this diff\nNext"
            );
            view.close_pane(chat, window, cx);
            assert!(!view.chats.contains_key(&chat));
            assert_eq!(view.terminals.len(), n + 1);
            window.remove_window();
        })
        .unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn drafts_move_between_spaces_but_conversations_keep_their_project_and_agent(
    cx: &mut gpui::TestAppContext,
) {
    let (root, _, _, window) = open_recording_workspace(cx, "chat-spaces");
    let other = root.join("second");
    std::fs::create_dir_all(&other).unwrap();
    window
        .update(cx, |view, window, cx| {
            let original = view.snapshot.selected_project_id.unwrap();
            let project = view.snapshot.add_project(&other);
            view.open_chat(original, window, cx);
            let first = view.snapshot.selected_session().unwrap().id;
            assert!(view.append_chat_draft(first, "How is this structured?", cx));
            view.choose_chat(first, ChatChoice::Agent(ChatAgent::Gemini), window, cx);
            view.choose_chat(first, ChatChoice::Access(ChatAccess::Edit), window, cx);
            view.choose_chat(first, ChatChoice::Project(project), window, cx);
            let moved = view.snapshot.selected_session().unwrap();
            let id = moved.id;
            assert_eq!(Path::new(&moved.working_directory), other);
            assert_eq!(moved.chat.as_ref().unwrap().agent, ChatAgent::Gemini);
            assert!(view.snapshot.chat(first).is_none());
            assert_eq!(view.chats[&id].access, ChatAccess::ReadOnly);
            assert_eq!(
                view.chats[&id].composer.read(cx).text(),
                "How is this structured?"
            );
            let chat = view.snapshot.chat_mut(id).unwrap();
            chat.thread_id = Some(Uuid::new_v4());
            chat.turns.push_back(Arc::new(ChatTurn {
                context_reset: false,
                work: None,
                model: None,
                effort: None,
                prompt: "Hi".into(),
                reply: "Hello".into(),
                timestamp: 10,
                error: None,
            }));
            view.move_chat_draft(id, original, window, cx);
            assert_eq!(view.snapshot.project_for_session(id).unwrap().id, project);
            view.choose_chat(id, ChatChoice::Agent(ChatAgent::Claude), window, cx);
            assert_eq!(view.snapshot.chat(id).unwrap().agent, ChatAgent::Gemini);
            let next = view
                .snapshot
                .selected_session()
                .unwrap()
                .chat
                .as_ref()
                .unwrap();
            assert_eq!(next.agent, ChatAgent::Claude);
            assert!(next.thread_id.is_none() && next.turns.is_empty());
            assert_eq!(view.workspace_section, WorkspaceSection::Workspace);
            window.remove_window();
        })
        .unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn a_response_expands_work_and_files_and_opens_its_own_review(cx: &mut gpui::TestAppContext) {
    use crate::domain::chat::ChatFileChange;
    let (root, _, _, window) = open_recording_workspace(cx, "chat-response-review");
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    cx.simulate_resize(gpui::size(gpui::px(1280.0), gpui::px(820.0)));
    let id = window
        .update(&mut cx, |view, window, cx| {
            view.new_chat(window, cx);
            let id = view.snapshot.selected_session().unwrap().id;
            let mut work = ChatWork {
                duration: 12,
                changes: Some(ChatChanges {
                    base: "1".repeat(40),
                    head: "2".repeat(40),
                    files: 7,
                    additions: 9,
                    deletions: 1,
                    preview: vec![ChatFileChange {
                        path: "src/tabs.rs".into(),
                        additions: 3,
                        deletions: 1,
                    }],
                }),
                ..Default::default()
            };
            work.record(crate::domain::chat::StepKind::Read, "Reading files");
            work.record(crate::domain::chat::StepKind::Edit, "Editing files");
            view.snapshot
                .chat_mut(id)
                .unwrap()
                .turns
                .push_back(Arc::new(ChatTurn {
                    context_reset: false,
                    timestamp: 42,
                    prompt: "Restore my tabs".into(),
                    reply: "Restored the selection.".into(),
                    work: Some(work),
                    model: None,
                    effort: None,
                    error: None,
                }));
            cx.notify();
            id
        })
        .unwrap();
    cx.run_until_parked();
    let click = |cx: &mut VisualTestContext, kind: &str| {
        let selector = Box::leak(format!("chat-{kind}-{id}-0").into_boxed_str());
        let target = cx.debug_bounds(selector).expect("response action");
        cx.simulate_click(target.center(), Modifiers::none());
        cx.run_until_parked();
    };
    click(&mut cx, "work");
    click(&mut cx, "files");
    click(&mut cx, "more-files");
    window
        .update(&mut cx, |view, window, cx| {
            assert!(view.diff_view.read(cx).review_expanded());
            view.close_review(window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    click(&mut cx, "diff");
    window
        .update(&mut cx, |view, window, cx| {
            let pane = &view.chats[&id];
            assert!(pane.expanded_work.contains(&(42, 0)));
            assert!(pane.expanded_files.contains(&(42, 0)));
            let review = view.diff_view.read(cx);
            assert_eq!(review.scope_for_test(), "git-scope-ChatTurn");
            assert!(review.review_expanded());
            assert_eq!(view.snapshot.selected_session().unwrap().id, id);
            window.remove_window();
        })
        .unwrap();
    cx.run_until_parked();
    std::fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn scroll_back_in_a_long_chat_and_jump_to_the_latest_reply(cx: &mut gpui::TestAppContext) {
    use gpui::{ScrollDelta, ScrollWheelEvent, point, px, size};
    let (root, _, _, window) = open_recording_workspace(cx, "chat-follow");
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    cx.simulate_resize(size(px(1120.0), px(680.0)));
    let id = window
        .update(&mut cx, |view, window, cx| {
            view.new_chat(window, cx);
            let id = view.snapshot.selected_session().unwrap().id;
            let chat = view.snapshot.chat_mut(id).unwrap();
            for timestamp in 1..=8 {
                chat.turns.push_back(Arc::new(ChatTurn {
                    context_reset: false,
                    timestamp,
                    prompt: format!("Explain #{timestamp}"),
                    reply: format!("Reply #{timestamp}"),
                    error: None,
                    work: None,
                    model: None,
                    effort: None,
                }));
            }
            cx.notify();
            id
        })
        .unwrap();
    cx.run_until_parked();
    let history = cx
        .debug_bounds(Box::leak(format!("chat-history-{id}").into_boxed_str()))
        .unwrap();
    window
        .update(&mut cx, |view, _, _| {
            assert!(view.chats[&id].scroll.near_latest())
        })
        .unwrap();
    cx.simulate_event(ScrollWheelEvent {
        position: history.center(),
        delta: ScrollDelta::Pixels(point(px(0.), px(300.))),
        ..Default::default()
    });
    cx.run_until_parked();
    window
        .update(&mut cx, |view, _, _| {
            assert!(!view.chats[&id].scroll.near_latest())
        })
        .unwrap();
    let latest = cx
        .debug_bounds(Box::leak(format!("chat-latest-{id}").into_boxed_str()))
        .unwrap();
    assert!(history.contains(&latest.center()));
    cx.simulate_click(latest.center(), Modifiers::none());
    cx.run_until_parked();
    window
        .update(&mut cx, |view, _, _| {
            assert!(view.chats[&id].scroll.near_latest())
        })
        .unwrap();
    let copy = cx
        .debug_bounds(Box::leak(format!("copy-response-{id}-7").into_boxed_str()))
        .unwrap();
    cx.simulate_click(copy.center(), Modifiers::none());
    cx.run_until_parked();
    window
        .update(&mut cx, |view, window, _| {
            assert_eq!(view.chats[&id].copied, Some((8, 7, false)));
            window.remove_window();
        })
        .unwrap();
    cx.run_until_parked();
    std::fs::remove_dir_all(root).unwrap();
}

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let rect = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("Missing {selector}"));
    cx.simulate_click(rect.center(), Modifiers::none());
    cx.run_until_parked();
}

fn pane_item(key: &str, id: Uuid) -> &'static str {
    Box::leak(format!("chat-{key}-{id}").into_boxed_str())
}

#[gpui::test]
fn picker_previews_without_mutating_a_draft_and_commits_model_and_effort_together(
    cx: &mut gpui::TestAppContext,
) {
    use crate::domain::chat::Effort;
    use gpui::{px, size};
    let (root, _, inputs, window) = open_recording_workspace(cx, "chat-model-picker");
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    cx.simulate_resize(size(px(1180.), px(780.)));
    let id = window
        .update(&mut cx, |view, window, cx| {
            view.new_chat(window, cx);
            let id = view.snapshot.selected_session().unwrap().id;
            view.append_chat_draft(id, "Leave this draft alone", cx);
            id
        })
        .unwrap();
    cx.run_until_parked();
    let trigger = pane_item("agent", id);
    click(&mut cx, trigger);
    let bounds = cx.debug_bounds("chat-model-picker").unwrap();
    click(&mut cx, "chat-provider-Claude");
    click(&mut cx, "chat-model-row-1");
    click(&mut cx, "chat-effort-high");
    assert_eq!(cx.debug_bounds("chat-model-picker").unwrap(), bounds);
    cx.simulate_keystrokes("escape");
    window
        .update(&mut cx, |view, _, cx| {
            assert!(view.context_menu.is_none());
            assert_eq!(view.snapshot.chat(id).unwrap().agent, ChatAgent::Codex);
            assert_eq!(view.snapshot.chat(id).unwrap().effort, None);
            assert_eq!(
                view.chats[&id].composer.read(cx).text(),
                "Leave this draft alone"
            );
        })
        .unwrap();
    click(&mut cx, trigger);
    click(&mut cx, "chat-provider-Claude");
    click(&mut cx, "chat-model-row-1");
    click(&mut cx, "chat-effort-high");
    click(&mut cx, "chat-model-confirm");
    window
        .update(&mut cx, |view, window, cx| {
            let chat = view.snapshot.chat(id).unwrap();
            assert_eq!(chat.agent, ChatAgent::Claude);
            assert_eq!(chat.model.as_deref(), Some("opus"));
            assert_eq!(chat.effort, Some(Effort::High));
            assert!(
                view.chats[&id]
                    .composer
                    .read(cx)
                    .focus_handle(cx)
                    .is_focused(window)
            );
        })
        .unwrap();
    click(&mut cx, trigger);
    cx.simulate_keystrokes("s o n n e t right down enter");
    window
        .update(&mut cx, |view, _, cx| {
            let chat = view.snapshot.chat(id).unwrap();
            assert_eq!(chat.model.as_deref(), Some("sonnet"));
            assert_eq!(chat.effort, None);
            assert_eq!(
                view.chats[&id].composer.read(cx).text(),
                "Leave this draft alone"
            );
            assert!(inputs.lock().unwrap().is_empty());
        })
        .unwrap();
    click(&mut cx, trigger);
    click(&mut cx, "chat-provider-Gemini");
    assert!(cx.debug_bounds("chat-reasoning-managed").is_some());
    click(&mut cx, "chat-model-row-2");
    click(&mut cx, "chat-model-confirm");
    window
        .update(&mut cx, |view, window, _| {
            let chat = view.snapshot.chat(id).unwrap();
            assert_eq!(chat.agent, ChatAgent::Gemini);
            assert_eq!(chat.model.as_deref(), Some("pro"));
            assert_eq!(chat.effort, None);
            window.remove_window();
        })
        .unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn completions_are_keyboard_and_pointer_accessible_and_undoable(cx: &mut gpui::TestAppContext) {
    use gpui::{px, size};
    let (root, _, inputs, window) = open_recording_workspace(cx, "chat-completions");
    let dir = root.join("src/feature");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("answer file.rs"), "do not read this file").unwrap();
    let skill = root.join(".agents/skills/vibra-test-tool");
    std::fs::create_dir_all(&skill).unwrap();
    std::fs::write(
        skill.join("SKILL.md"),
        "---\nname: vibra-test-tool\n---\nprivate",
    )
    .unwrap();
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    cx.simulate_resize(size(px(1280.), px(780.)));
    let id = window
        .update(&mut cx, |view, window, cx| {
            view.new_chat(window, cx);
            view.snapshot.selected_session().unwrap().id
        })
        .unwrap();
    cx.run_until_parked();
    let draft = |cx: &mut VisualTestContext| {
        window
            .update(cx, |view, _, cx| {
                view.chats[&id].composer.read(cx).text().to_string()
            })
            .unwrap()
    };
    cx.simulate_input("@Arti");
    cx.run_until_parked();
    cx.simulate_keystrokes("tab");
    assert_eq!(draft(&mut cx), "@Artifact ");
    cx.simulate_keystrokes("cmd-a backspace");
    cx.simulate_input("@Vis");
    cx.run_until_parked();
    cx.simulate_keystrokes("tab");
    assert_eq!(draft(&mut cx), "@Visualize ");
    cx.simulate_keystrokes("cmd-z");
    assert_eq!(draft(&mut cx), "@Vis");
    cx.simulate_keystrokes("cmd-a backspace");
    cx.simulate_input("Read @ans");
    cx.run_until_parked();
    let menu = cx.debug_bounds("chat-suggestions").expect("a file menu");
    let first = cx
        .debug_bounds("chat-suggestion-0")
        .expect("the first file");
    assert!(menu.contains(&first.center()));
    cx.simulate_keystrokes("tab");
    assert_eq!(draft(&mut cx), "Read @\"src/feature/answer file.rs\" ");
    cx.simulate_keystrokes("cmd-z");
    assert_eq!(draft(&mut cx), "Read @ans");
    cx.simulate_keystrokes("escape");
    window
        .update(&mut cx, |view, _, _| {
            assert!(view.chats[&id].suggestions.is_none())
        })
        .unwrap();
    cx.simulate_input("w");
    click(&mut cx, "chat-suggestion-0");
    assert_eq!(draft(&mut cx), "Read @\"src/feature/answer file.rs\" ");
    cx.simulate_input("$vibra-test");
    cx.simulate_keystrokes("tab");
    assert_eq!(
        draft(&mut cx),
        "Read @\"src/feature/answer file.rs\" $vibra-test-tool "
    );
    cx.simulate_keystrokes("shift-enter");
    cx.simulate_input("/mod");
    cx.simulate_keystrokes("tab");
    assert!(cx.debug_bounds("chat-model-picker").is_some());
    cx.simulate_keystrokes("escape");
    assert_eq!(
        draft(&mut cx),
        "Read @\"src/feature/answer file.rs\" $vibra-test-tool \n"
    );
    cx.simulate_input("/side");
    cx.simulate_keystrokes("tab");
    window
        .update(&mut cx, |view, window, cx| {
            assert_eq!(view.snapshot.selected_tab().unwrap().sessions.len(), 2);
            let next = view.snapshot.selected_session().unwrap();
            assert_ne!(next.id, id);
            assert!(next.chat.as_ref().unwrap().is_draft());
            assert!(view.chats[&next.id].composer.read(cx).text().is_empty());
            assert!(view.snapshot.chat(id).unwrap().turns.is_empty());
            assert!(inputs.lock().unwrap().is_empty());
            window.remove_window();
        })
        .unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn clear_preserves_history_and_can_be_cancelled_before_sending(cx: &mut gpui::TestAppContext) {
    let (root, _, _, window) = open_recording_workspace(cx, "chat-new-context");
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    let thread = Uuid::new_v4();
    let id = window
        .update(&mut cx, |view, window, cx| {
            view.new_chat(window, cx);
            let id = view.snapshot.selected_session().unwrap().id;
            let chat = view.snapshot.chat_mut(id).unwrap();
            chat.thread_id = Some(thread);
            chat.turns.push_back(Arc::new(ChatTurn {
                context_reset: false,
                prompt: "Question".into(),
                reply: "Answer".into(),
                model: None,
                effort: None,
                timestamp: 55,
                error: None,
                work: None,
            }));
            cx.notify();
            id
        })
        .unwrap();
    cx.run_until_parked();
    cx.simulate_input("/clear");
    cx.simulate_keystrokes("tab");
    window
        .update(&mut cx, |view, _, cx| {
            assert!(view.chats[&id].reset_context);
            assert!(view.chats[&id].composer.read(cx).text().is_empty());
            assert_eq!(view.snapshot.chat(id).unwrap().thread_id, Some(thread));
        })
        .unwrap();
    click(&mut cx, pane_item("undo-reset", id));
    window
        .update(&mut cx, |view, window, _| {
            assert!(!view.chats[&id].reset_context);
            let chat = view.snapshot.chat(id).unwrap();
            assert_eq!(chat.turns.len(), 1);
            assert_eq!(chat.thread_id, Some(thread));
            window.remove_window();
        })
        .unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn changing_provider_from_a_thread_protects_the_original_and_resets_write_access(
    cx: &mut gpui::TestAppContext,
) {
    use crate::domain::chat::Effort;
    let (root, _, _, window) = open_recording_workspace(cx, "chat-model-thread");
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    cx.simulate_resize(gpui::size(gpui::px(1000.), gpui::px(560.)));
    let old_thread = Uuid::new_v4();
    let id = window
        .update(&mut cx, |view, window, cx| {
            view.new_chat(window, cx);
            let id = view.snapshot.selected_session().unwrap().id;
            let chat = view.snapshot.chat_mut(id).unwrap();
            chat.thread_id = Some(old_thread);
            chat.model = Some("custom-model".into());
            chat.effort = Some(Effort::High);
            view.append_chat_draft(id, "Unsent notes", cx);
            cx.notify();
            id
        })
        .unwrap();
    cx.run_until_parked();
    click(&mut cx, pane_item("access", id));
    cx.simulate_keystrokes("down enter");
    window
        .update(&mut cx, |view, _, _| {
            assert_eq!(view.chats[&id].access, ChatAccess::Edit);
        })
        .unwrap();
    click(&mut cx, pane_item("agent", id));
    click(&mut cx, "chat-provider-Claude");
    click(&mut cx, "chat-model-row-1");
    click(&mut cx, "chat-effort-medium");
    click(&mut cx, "chat-model-confirm");
    window
        .update(&mut cx, |view, window, cx| {
            let next = view.snapshot.selected_session().unwrap().id;
            assert_ne!(id, next);
            let old = view.snapshot.chat(id).unwrap();
            let new = view.snapshot.chat(next).unwrap();
            assert_eq!(old.thread_id, Some(old_thread));
            assert_eq!(old.model.as_deref(), Some("custom-model"));
            assert_eq!(old.effort, Some(Effort::High));
            assert_eq!(view.chats[&id].composer.read(cx).text(), "Unsent notes");
            assert_eq!(view.chats[&next].access, ChatAccess::ReadOnly);
            assert_eq!(view.chats[&next].composer.read(cx).text(), "");
            assert_eq!(new.model.as_deref(), Some("opus"));
            assert_eq!(new.effort, Some(Effort::Medium));
            assert!(new.is_draft());
            window.remove_window();
        })
        .unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn reuse_is_undoable_and_does_not_rewrite_a_previous_reply(cx: &mut gpui::TestAppContext) {
    use crate::domain::chat::Progress;
    let (root, _, _, window) = open_recording_workspace(cx, "chat-edit-previous");
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    let id = window
        .update(&mut cx, |view, window, cx| {
            view.new_chat(window, cx);
            let id = view.snapshot.selected_session().unwrap().id;
            let mut work = ChatWork {
                duration: 20,
                plan: Some(Progress {
                    total: 4,
                    completed: 3,
                    failed: 0,
                }),
                subagents: Some(Progress {
                    total: 4,
                    completed: 4,
                    failed: 0,
                }),
                ..Default::default()
            };
            work.record(StepKind::Read, "Reading files");
            work.record(StepKind::Read, "Reading files");
            work.record(StepKind::Update, "I found the affected files.");
            view.snapshot
                .chat_mut(id)
                .unwrap()
                .turns
                .push_back(Arc::new(ChatTurn {
                    prompt: "Find the problem".into(),
                    reply: "Reply".into(),
                    timestamp: 5,
                    context_reset: true,
                    model: None,
                    effort: None,
                    error: None,
                    work: Some(work),
                }));
            view.append_chat_draft(id, "Existing draft", cx);
            cx.notify();
            id
        })
        .unwrap();
    cx.run_until_parked();
    let edit = Box::leak(format!("edit-message-{id}-0-prompt").into_boxed_str());
    let work = Box::leak(format!("chat-work-{id}-0").into_boxed_str());
    let before = cx.debug_bounds(work).unwrap();
    click(&mut cx, edit);
    window
        .update(&mut cx, |view, _, cx| {
            assert_eq!(
                view.chats[&id].composer.read(cx).text(),
                "Existing draft\n\nFind the problem"
            );
            let chat = view.snapshot.chat(id).unwrap();
            assert_eq!(chat.turns.len(), 1);
            assert_eq!(chat.turns[0].reply, "Reply");
            assert_eq!(chat.turns[0].work.as_ref().unwrap().steps[0].count, 2);
        })
        .unwrap();
    cx.simulate_keystrokes("cmd-z");
    assert_eq!(cx.debug_bounds(work).unwrap(), before);
    window
        .update(&mut cx, |view, window, cx| {
            assert_eq!(view.chats[&id].composer.read(cx).text(), "Existing draft");
            window.remove_window();
        })
        .unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn composer_popups_follow_their_anchor_through_window_and_sidebar_resizes(
    cx: &mut gpui::TestAppContext,
) {
    use gpui::{px, size};
    let (root, _, _, window) = open_recording_workspace(cx, "chat-anchoring");
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    cx.simulate_resize(size(px(1360.), px(840.)));
    let id = window
        .update(&mut cx, |view, window, cx| {
            view.new_chat(window, cx);
            let id = view.snapshot.selected_session().unwrap().id;
            let project = view.snapshot.selected_project_id.unwrap();
            view.snapshot.rename_project(
                project,
                "Extra long title with モデル and enough words to require wrapping",
            );
            cx.notify();
            id
        })
        .unwrap();
    cx.run_until_parked();
    let trigger = pane_item("agent", id);
    let measure = |cx: &mut VisualTestContext| {
        window
            .update(cx, |view, _, _| view.chats[&id].surface_bounds.get())
            .unwrap()
    };
    let check_position = |cx: &mut VisualTestContext| {
        let menu = cx.debug_bounds("chat-suggestions").unwrap();
        let surface = measure(cx);
        assert!(
            (menu.left() - surface.left()).abs() <= px(1.),
            "menu {menu:?}, surface {surface:?}"
        );
        assert!(
            menu.bottom() <= surface.top() || menu.top() >= surface.bottom(),
            "menu {menu:?}, surface {surface:?}"
        );
    };
    cx.simulate_input("/");
    cx.run_until_parked();
    check_position(&mut cx);
    for (w, h) in [(874., 535.), (1140., 680.), (1500., 940.)] {
        cx.simulate_resize(size(px(w), px(h)));
        cx.run_until_parked();
        check_position(&mut cx);
    }
    cx.simulate_keystrokes("escape");
    click(&mut cx, trigger);
    for (w, show) in [(1260., false), (960., true), (1120., false)] {
        cx.simulate_resize(size(px(w), px(830.)));
        window
            .update(&mut cx, |view, _, cx| {
                view.settings.right_sidebar_visible = show;
                view.right_sidebar_progress = if show { 1. } else { 0. };
                cx.notify();
            })
            .unwrap();
        cx.run_until_parked();
        let panel = cx.debug_bounds("chat-model-picker").unwrap();
        let button = cx.debug_bounds(trigger).unwrap();
        assert!(
            (panel.right() - button.right()).abs() <= px(1.),
            "panel {panel:?}, trigger {button:?}"
        );
        assert!(panel.bottom() <= button.top());
        assert!(panel.left() >= px(7.) && panel.top() >= px(7.));
    }
    cx.simulate_keystrokes("escape");
    for (kind, w) in [("access", 980.), ("folder", 1380.)] {
        let trigger = pane_item(kind, id);
        click(&mut cx, trigger);
        cx.simulate_resize(size(px(w), px(810.)));
        cx.run_until_parked();
        let panel = cx.debug_bounds("context-menu-panel").unwrap();
        let button = cx.debug_bounds(trigger).unwrap();
        assert!(
            (panel.left() - button.left()).abs() <= px(1.),
            "panel {panel:?}, trigger {button:?}"
        );
        assert!(panel.bottom() <= button.top() || panel.top() >= button.bottom());
        cx.simulate_keystrokes("escape");
    }
    window
        .update(&mut cx, |_, window, _| window.remove_window())
        .unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn visualize_moves_only_a_reviewed_selection_from_claude_to_a_new_gemini_draft(
    cx: &mut gpui::TestAppContext,
) {
    let (root, _, inputs, window) = open_recording_workspace(cx, "visualize-claude-gemini");
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    let id = window.update(&mut cx, |view, window, cx| {
        view.new_chat(window, cx);
        let id = view.snapshot.selected_session().unwrap().id;
        let chat = view.snapshot.chat_mut(id).unwrap();
        chat.agent = ChatAgent::Claude;
        chat.turns.push_back(Arc::new(ChatTurn {
            timestamp: 1, context_reset:false, prompt:"Compare two layouts for the library".into(),
            reply:String::new(), error:None, work:None, model:None, effort:None,
        }));
        let pane = view.chats.get_mut(&id).unwrap();
        pane.scroll.sync_count(1);
        pane.turn = Some(LiveTurn {
            job: ChatJob::without_worker(), _reader: Task::ready(()), started: Instant::now(),
            work: ChatWork::default(), activity:"Responding".into(),
            reply: "```vibra-artifact Compact\n<div>Small</div>\n```\n\n```vibra-artifact Spacious\n<div>Large</div>\n```".into(),
        });
        view.finish_chat(id, None, None, cx);
        view.append_chat_draft(id,"Keep my draft",cx);
        id
    }).unwrap();
    cx.run_until_parked();
    assert!(cx.debug_bounds("artifact-board-surface").is_some());
    click(&mut cx, "artifact-preview");
    let player = window
        .update(&mut cx, |view, _, cx| {
            let session = &view.chats[&id].artifacts;
            assert_eq!(session.target(cx).unwrap().visual.title, "Spacious");
            session.memory.simulate_selection(
                r#"{"modelContent":{"gap":12},"privateContent":"do not share"}"#,
                cx,
            )
        })
        .unwrap();
    cx.run_until_parked();
    let action =
        |suffix: &str| -> &'static str { Box::leak(format!("{player}-{suffix}").into_boxed_str()) };
    click(&mut cx, action("continue"));
    click(&mut cx, action("include"));
    window
        .update(&mut cx, |view, _, cx| {
            assert_eq!(view.chats.len(), 1);
            assert_eq!(view.chats[&id].composer.read(cx).text(), "Keep my draft");
        })
        .unwrap();
    click(&mut cx, action("draft-gemini"));
    window
        .update(&mut cx, |view, window, cx| {
            let to = view.snapshot.selected_session().unwrap().id;
            let chat = view.snapshot.chat(to).unwrap();
            assert_eq!(chat.agent, ChatAgent::Gemini);
            assert!(chat.turns.is_empty() && chat.thread_id.is_none());
            assert_eq!(view.chats[&to].access, ChatAccess::ReadOnly);
            assert!(view.chats[&to].turn.is_none());
            let draft = view.chats[&to].composer.read(cx).text();
            assert!(
                draft.contains("Spacious")
                    && draft.contains("gap")
                    && draft.contains("<div>Large</div>")
            );
            assert!(!draft.contains("do not share") && !draft.contains("Small"));
            assert_eq!(view.chats[&id].composer.read(cx).text(), "Keep my draft");
            window.remove_window();
        })
        .unwrap();
    assert!(inputs.lock().unwrap().is_empty());
    cx.run_until_parked();
    std::fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn completed_artifacts_follow_edits_and_keep_inline_requests_separate(
    cx: &mut gpui::TestAppContext,
) {
    use crate::domain::chat::visualize::Source;
    use crate::domain::workspace::{PaneLayoutSnapshot, WorkspaceSplitAxis};
    cx.update(|cx| cx.bind_keys([crate::artifact_binding()]));
    let (root, _, inputs, window) = open_recording_workspace(cx, "chat-canvas");
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    let id = window
        .update(&mut cx, |view, window, cx| {
            view.new_chat(window, cx);
            let id = view.snapshot.selected_session().unwrap().id;
            view.focus_terminal(id, window, cx);
            view.append_chat_draft(id, "Unsent idea", cx);
            id
        })
        .unwrap();
    cx.run_until_parked();
    let finish = |cx: &mut VisualTestContext, prompt: &str, html: &str, failed: bool| {
        window
            .update(cx, |view, _, cx| {
                let chat = view.snapshot.chat_mut(id).unwrap();
                let timestamp = chat.turns.len() as u64;
                chat.turns.push_back(Arc::new(ChatTurn {
                    timestamp,
                    context_reset: false,
                    prompt: prompt.into(),
                    reply: String::new(),
                    error: None,
                    work: None,
                    model: None,
                    effort: None,
                }));
                let pane = view.chats.get_mut(&id).unwrap();
                pane.scroll.sync_count(chat.turns.len());
                pane.turn = Some(LiveTurn {
                    job: ChatJob::without_worker(),
                    _reader: Task::ready(()),
                    started: Instant::now(),
                    work: ChatWork::default(),
                    activity: "Responding".into(),
                    reply: format!("```visualize-wide\n<p>{html}</p>\n```"),
                });
                view.finish_chat(id, failed.then(|| "Cancelled".into()), None, cx);
            })
            .unwrap();
        cx.run_until_parked();
    };
    let check = |cx: &mut VisualTestContext, open: bool, current: Option<&str>| {
        window
            .update(cx, |view, _, cx| {
                let pane = &view.chats[&id];
                assert_eq!(pane.artifacts.open(), open);
                assert_eq!(
                    pane.artifacts.target(cx).map(|t| &t.visual.source),
                    current
                        .map(|text| Source::Inline(format!("<p>{text}</p>\n").into()))
                        .as_ref()
                );
                assert_eq!(pane.access, ChatAccess::ReadOnly);
                assert_eq!(pane.composer.read(cx).text(), "Unsent idea");
            })
            .unwrap();
    };
    finish(&mut cx, "@Artifact first draft", "Interrupted", true);
    check(&mut cx, false, None);
    finish(&mut cx, "@Artifact first draft", "One", false);
    check(&mut cx, true, Some("One"));
    assert_eq!(cx.windows().len(), 1);
    assert!(cx.debug_bounds("artifact-canvas").is_some());
    let first_tab = window
        .update(&mut cx, |view, _, _| {
            let session = view.snapshot.selected_session().unwrap();
            assert_eq!(session.artifact_owner, Some(id));
            assert_eq!(view.artifact_panes.len(), 1);
            session.id
        })
        .unwrap();
    click(&mut cx, "artifact-preview");
    click(&mut cx, "artifact-phone");
    click(&mut cx, "artifact-agent");
    finish(&mut cx, "Make this bigger", "Two", false);
    finish(&mut cx, "@Visualize a separate chart", "Three", false);
    check(&mut cx, true, Some("Two"));
    window
        .update(&mut cx, |view, _, _| {
            assert_eq!(
                view.snapshot.selected_session().unwrap().id,
                id,
                "edits must leave focus with the agent"
            );
            assert_eq!(view.artifact_panes.len(), 1);
        })
        .unwrap();
    cx.simulate_keystrokes("shift-cmd-a");
    assert_eq!(cx.windows().len(), 1);
    click(&mut cx, "artifact-code");
    click(&mut cx, "artifact-history");
    cx.simulate_keystrokes("escape");
    assert!(cx.debug_bounds("artifact-versions").is_none());
    click(&mut cx, "artifact-history");
    click(&mut cx, "artifact-version-1");
    cx.simulate_keystrokes("cmd-s");
    assert!(cx.did_prompt_for_new_path());
    cx.simulate_new_path_selection(|_| None);
    cx.simulate_keystrokes("cmd-r");
    // Browsing revisions preserves the user's preview/source choice.
    click(&mut cx, "artifact-copy");
    assert_eq!(
        cx.update(|_, cx| cx.read_from_clipboard().unwrap().text().unwrap()),
        "<p>One</p>\n"
    );
    click(&mut cx, "artifact-preview");
    click(&mut cx, "artifact-phone");
    click(&mut cx, "artifact-code");
    for axis in [WorkspaceSplitAxis::Horizontal, WorkspaceSplitAxis::Vertical] {
        let split = cx.debug_bounds("artifact-split").unwrap();
        cx.simulate_click(
            split.center(),
            Modifiers {
                shift: axis == WorkspaceSplitAxis::Vertical,
                ..Modifiers::none()
            },
        );
        cx.run_until_parked();
        window.update(&mut cx, |view, _, _| {
            let tab = view.snapshot.selected_tab().unwrap();
            assert!(matches!(&tab.layout, PaneLayoutSnapshot::Split { axis: split, .. } if *split == axis));
            assert_eq!(tab.layout.terminal_ids(), [id, first_tab]);
            assert_eq!(tab.selected_session_id, Some(first_tab));
            assert_eq!(view.artifact_panes.len(), 1);
        }).unwrap();
        click(&mut cx, "artifact-to-tab");
        assert_eq!(cx.windows().len(), 1);
    }
    let tab_pane = window
        .update(&mut cx, |view, window, _| {
            let session = view.snapshot.selected_session().unwrap();
            assert_eq!(session.artifact_owner, Some(id));
            assert!(!view.terminals.contains_key(&session.id));
            assert!(!view.chats.contains_key(&session.id));
            assert!(view.artifact_panes[&session.id].focus.is_focused(window));
            assert_eq!(view.snapshot.selected_tab().unwrap().sessions.len(), 1);
            session.id
        })
        .unwrap();
    assert_eq!(tab_pane, first_tab, "splitting must preserve the canvas");
    // Separating a pane keeps the pinned source open in the new tab.
    cx.simulate_keystrokes("cmd-s");
    assert!(cx.did_prompt_for_new_path());
    cx.simulate_new_path_selection(|_| None);
    click(&mut cx, "artifact-copy");
    assert_eq!(
        cx.update(|_, cx| cx.read_from_clipboard().unwrap().text().unwrap()),
        "<p>One</p>\n"
    );
    for expected in [id, tab_pane] {
        cx.simulate_keystrokes("shift-cmd-a");
        cx.run_until_parked();
        window
            .update(&mut cx, |view, _, _| {
                assert_eq!(view.snapshot.selected_session().unwrap().id, expected);
            })
            .unwrap();
    }
    check(&mut cx, true, Some("Two"));
    finish(&mut cx, "Add a filter", "Four", false);
    check(&mut cx, true, Some("Four"));
    assert_eq!(cx.windows().len(), 1);
    click(&mut cx, "artifact-latest");
    click(&mut cx, "artifact-copy");
    assert_eq!(
        cx.update(|_, cx| cx.read_from_clipboard().unwrap().text().unwrap()),
        "<p>Four</p>\n"
    );
    window
        .update(&mut cx, |view, window, cx| {
            let tab = view.snapshot.selected_tab().unwrap().id;
            view.dock_tab_at_pane(
                crate::domain::workspace::WorkspaceTabId::Terminal(tab),
                id,
                PaneSplitDirection::Right,
                window,
                cx,
            );
            let split = view.snapshot.selected_tab().unwrap();
            assert_eq!(split.layout.terminal_ids(), [id, tab_pane]);
            assert_eq!(split.selected_session_id, Some(tab_pane));
            view.toggle_pane_zoom_for(tab_pane, window, cx);
            assert_eq!(
                view.snapshot.selected_tab().unwrap().zoomed_session_id,
                Some(tab_pane)
            );
            view.detach_pane(tab_pane, None, window, cx);
            assert_eq!(view.snapshot.selected_session().unwrap().id, tab_pane);
            assert_eq!(view.snapshot.selected_tab().unwrap().sessions.len(), 1);
            view.split_pane(PaneSplitDirection::Down, window, cx);
            assert_eq!(view.snapshot.selected_tab().unwrap().sessions.len(), 2);
            assert!(!view.terminals.contains_key(&tab_pane));
            let shell = view.snapshot.selected_session().unwrap().id;
            assert!(view.terminals.contains_key(&shell));
            view.close_pane(shell, window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    window
        .update(&mut cx, |view, _, cx| {
            view.detach_artifact(tab_pane, false, cx)
        })
        .unwrap();
    cx.run_until_parked();
    let mut artifact = crate::ui::visualization::artifact_window(&cx);
    artifact.simulate_keystrokes("cmd-s");
    assert!(artifact.did_prompt_for_new_path());
    artifact.simulate_new_path_selection(|_| None);
    window
        .update(&mut cx, |view, _, _| {
            assert!(view.artifact_panes.is_empty());
            assert_eq!(view.snapshot.selected_session().unwrap().id, id);
        })
        .unwrap();
    click(&mut artifact, "artifact-dock");
    cx.dispatch_action(crate::CloseTerminal);
    cx.run_until_parked();
    assert_eq!(cx.windows().len(), 1);
    check(&mut cx, false, Some("Four"));
    window
        .update(&mut cx, |view, window, cx| {
            assert!(view.artifact_panes.is_empty());
            view.open_pane(id, window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    cx.simulate_keystrokes("shift-cmd-a");
    cx.run_until_parked();
    check(&mut cx, true, Some("Four"));
    assert_eq!(cx.windows().len(), 1, "reopening always starts in a tab");
    assert!(cx.debug_bounds("artifact-canvas").is_some());
    window
        .update(&mut cx, |view, _, cx| {
            let session = view.snapshot.selected_session().unwrap();
            assert_eq!(session.artifact_owner, Some(id));
            view.detach_artifact(session.id, false, cx);
        })
        .unwrap();
    cx.run_until_parked();
    assert_eq!(cx.windows().len(), 2);
    window
        .update(&mut cx, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
    assert!(
        cx.windows().is_empty(),
        "closing the workspace must also close its artifact"
    );
    assert!(inputs.lock().unwrap().is_empty());
    std::fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn visualize_in_a_restored_chat_preserves_read_only_draft_and_original_messages(
    cx: &mut gpui::TestAppContext,
) {
    use gpui::{px, size};
    cx.update(|cx| cx.bind_keys([crate::artifact_binding()]));
    let (root, _, inputs, window) = open_recording_workspace(cx, "chat-codex-visualize");
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    cx.simulate_resize(size(px(1340.), px(840.)));
    let reply = r#"Sample data

```visualize
<div>Example</div>
```"#;
    let id = window
        .update(&mut cx, |view, window, cx| {
            view.new_chat(window, cx);
            let id = view.snapshot.selected_session().unwrap().id;
            let chat = view.snapshot.chat_mut(id).unwrap();
            chat.thread_id = Some(Uuid::new_v4());
            chat.turns.push_back(Arc::new(ChatTurn {
                context_reset: false,
                timestamp: 5,
                prompt: "Show a sample chart".into(),
                reply: reply.into(),
                error: None,
                work: None,
                model: None,
                effort: None,
            }));
            *chat = serde_json::from_slice(&serde_json::to_vec(chat).unwrap()).unwrap();
            view.append_chat_draft(id, "A different question", cx);
            cx.notify();
            id
        })
        .unwrap();
    cx.run_until_parked();
    let selector = |part: &str| -> &'static str {
        Box::leak(format!("visual-chat-answer-{id}-5-0-1{part}").into_boxed_str())
    };
    let history = cx.debug_bounds(pane_item("history", id)).unwrap();
    let card = cx.debug_bounds(selector("")).unwrap();
    assert!(history.contains(&card.center()));
    click(&mut cx, selector("-source"));
    assert!(cx.debug_bounds(selector("-html")).is_some());
    click(&mut cx, selector("-source"));
    assert!(cx.debug_bounds(selector("-html")).is_none());
    assert!(cx.debug_bounds(selector("-expand")).is_some());
    let question = "Explain the January figure.";
    let suggest = |cx: &mut VisualTestContext| {
        window
            .update(cx, |view, _, cx| {
                let pane = &view.chats[&id];
                pane.visualization_memory.simulate_follow_up(question, cx);
                assert_eq!(pane.composer.read(cx).text(), "A different question");
            })
            .unwrap();
        cx.run_until_parked();
    };
    suggest(&mut cx);
    window
        .update(&mut cx, |view, _, cx| {
            view.chats[&id].visualization_memory.simulate_suspend(cx)
        })
        .unwrap();
    cx.run_until_parked();
    click(&mut cx, selector("-dismiss"));
    suggest(&mut cx);
    click(&mut cx, selector("-use"));
    window
        .update(&mut cx, |view, _, cx| {
            assert_eq!(
                view.chats[&id].composer.read(cx).text(),
                format!("A different question\n\n{question}")
            );
        })
        .unwrap();
    cx.simulate_keystrokes("cmd-z");
    // An old chat card can move to the canvas without rerunning the turn,
    // losing the composer, or granting the provider permission to write.
    let state = r#"{"modelContent":{"choice":"A"},"privateContent":"local"}"#;
    window
        .update(&mut cx, |view, _, cx| {
            view.chats[&id]
                .visualization_memory
                .simulate_selection(state, cx);
        })
        .unwrap();
    cx.run_until_parked();
    click(&mut cx, selector("-canvas"));
    window
        .update(&mut cx, |view, _, cx| {
            let pane = &view.chats[&id];
            assert!(pane.artifacts.open());
            assert_eq!(pane.access, ChatAccess::ReadOnly);
            assert_eq!(pane.composer.read(cx).text(), "A different question");
        })
        .unwrap();
    assert_eq!(cx.windows().len(), 1);
    click(&mut cx, "artifact-code");
    click(&mut cx, "artifact-copy");
    assert_eq!(
        cx.update(|_, cx| cx.read_from_clipboard().unwrap().text().unwrap())
            .trim(),
        "<div>Example</div>"
    );
    click(&mut cx, "artifact-preview");
    let question_id = window
        .update(&mut cx, |view, _, cx| {
            view.chats[&id]
                .artifacts
                .memory
                .simulate_follow_up(question, cx)
        })
        .unwrap();
    window
        .update(&mut cx, |view, _, _| {
            assert_eq!(view.chats[&id].artifacts.memory.get(&question_id), state);
        })
        .unwrap();
    cx.run_until_parked();
    click(
        &mut cx,
        Box::leak(format!("{question_id}-use").into_boxed_str()),
    );
    window
        .update(&mut cx, |view, _, cx| {
            let pane = &view.chats[&id];
            assert_eq!(
                pane.composer.read(cx).text(),
                format!("A different question\n\n{question}")
            );
        })
        .unwrap();
    cx.simulate_keystrokes("cmd-z");
    cx.simulate_keystrokes("shift-cmd-a");
    assert!(cx.debug_bounds("artifact-canvas").is_some());
    cx.dispatch_action(crate::CloseTerminal);
    cx.run_until_parked();
    assert_eq!(cx.windows().len(), 1);
    for agent in [ChatAgent::Claude, ChatAgent::Gemini, ChatAgent::Codex] {
        window
            .update(&mut cx, |view, _, cx| {
                view.snapshot.chat_mut(id).unwrap().agent = agent;
                cx.notify();
            })
            .unwrap();
        cx.run_until_parked();
        assert!(cx.debug_bounds(selector("")).is_some(), "{agent:?}");
    }
    window
        .update(&mut cx, |view, window, cx| {
            let pane = &view.chats[&id];
            assert!(!pane.running());
            assert_eq!(pane.access, ChatAccess::ReadOnly);
            assert_eq!(pane.composer.read(cx).text(), "A different question");
            let chat = view.snapshot.chat(id).unwrap();
            assert_eq!(chat.turns.len(), 1);
            assert_eq!(chat.turns[0].prompt, "Show a sample chart");
            assert_eq!(chat.turns[0].reply, reply);
            window.remove_window();
        })
        .unwrap();
    assert!(inputs.lock().unwrap().is_empty());
    std::fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn trimming_preserves_the_reading_anchor_and_turn_actions_even_with_tied_timestamps(
    cx: &mut gpui::TestAppContext,
) {
    let (root, _, _, window) = open_recording_workspace(cx, "chat-trim");
    window
        .update(cx, |view, window, cx| {
            view.new_chat(window, cx);
            let id = view.snapshot.selected_session().unwrap().id;
            let chat = view.snapshot.chat_mut(id).unwrap();
            for n in 0..81 {
                chat.turns.push_back(Arc::new(ChatTurn {
                    context_reset: n == 40,
                    timestamp: 42,
                    prompt: format!("Prompt {n}"),
                    reply: format!("Reply {n}"),
                    error: None,
                    work: None,
                    model: None,
                    effort: None,
                }));
            }
            let pane = view.chats.get_mut(&id).unwrap();
            pane.scroll.sync_count(81);
            pane.scroll.0.scroll_to(ListOffset {
                item_ix: 40,
                offset_in_item: px(14.),
            });
            pane.expanded_work.extend([(42, 0), (42, 40)]);
            pane.expanded_files.insert((42, 40));
            view.trim_chat_history();
            let pane = &view.chats[&id];
            assert_eq!(pane.scroll.0.item_count(), 80);
            let top = pane.scroll.0.logical_scroll_top();
            assert_eq!((top.item_ix, top.offset_in_item), (39, px(14.)));
            assert_eq!(pane.expanded_work, HashSet::from([(42, 40)]));
            assert_eq!(pane.expanded_work, pane.expanded_files);
            assert!(view.response(id, (42, 0)).is_none());
            assert_eq!(view.response(id, (42, 40)).unwrap().0.reply, "Reply 40");
            window.remove_window();
        })
        .unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn background_artifact_opens_after_its_agent_without_intercepting_another_chat(
    cx: &mut gpui::TestAppContext,
) {
    use crate::domain::chat::visualize::{Source, Visual};
    let (root, _, inputs, window) = open_recording_workspace(cx, "background-artifact");
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    let (owner, current) = window
        .update(&mut cx, |view, window, cx| {
            view.new_chat(window, cx);
            let owner = view.snapshot.selected_session().unwrap().id;
            view.new_chat(window, cx);
            let current = view.snapshot.selected_session().unwrap().id;
            assert_ne!(owner, current);
            view.append_chat_draft(current, "Still typing", cx);
            (owner, current)
        })
        .unwrap();
    cx.run_until_parked();
    let mut first = None;
    for title in ["Lake", "Lake at night"] {
        window
            .update(&mut cx, |view, _, cx| {
                view.show_chat_artifact(
                    owner,
                    Visual {
                        title: title.into(),
                        canvas: false,
                        wide: true,
                        source: Source::Inline(format!("<p>{title}</p>").into()),
                    },
                    None,
                    Delivery::Agent,
                    cx,
                );
            })
            .unwrap();
        cx.run_until_parked();
        assert_eq!(cx.windows().len(), 1);
        assert!(cx.debug_bounds("artifact-canvas").is_none());
        window
            .update(&mut cx, |view, window, cx| {
                assert_eq!(view.snapshot.selected_session().unwrap().id, current);
                let composer = view.chats[&current].composer.read(cx);
                assert_eq!(composer.text(), "Still typing");
                assert!(composer.focus_handle(cx).is_focused(window));
                let tabs = &view.snapshot.selected_workspace().unwrap().tabs;
                let origin = tabs
                    .iter()
                    .position(|tab| tab.layout.contains_terminal(owner))
                    .unwrap();
                let pane = &tabs[origin + 1].sessions[0];
                assert_eq!(pane.artifact_owner, Some(owner));
                assert_eq!(pane.title, title);
                assert_eq!(*first.get_or_insert(pane.id), pane.id);
                assert_eq!(view.artifact_panes.len(), 1);
            })
            .unwrap();
    }
    window
        .update(&mut cx, |view, window, cx| {
            view.open_pane(first.unwrap(), window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    click(&mut cx, "artifact-code");
    click(&mut cx, "artifact-copy");
    assert_eq!(
        cx.update(|_, cx| cx.read_from_clipboard().unwrap().text().unwrap()),
        "<p>Lake at night</p>"
    );
    window
        .update(&mut cx, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
    assert!(inputs.lock().unwrap().is_empty());
    std::fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn detached_artifact_can_split_with_its_own_agent_even_after_navigating_away(
    cx: &mut gpui::TestAppContext,
) {
    use crate::domain::chat::visualize::{Source, Visual};
    use crate::domain::workspace::{PaneLayoutSnapshot, WorkspaceSplitAxis};
    use gpui::KeyBinding;
    cx.update(|cx| {
        cx.bind_keys([
            crate::artifact_binding(),
            KeyBinding::new("shift-cmd-d", crate::SplitPaneDown, None),
        ])
    });
    let (root, _, inputs, window) = open_recording_workspace(cx, "split-artifact");
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    let owner = window
        .update(&mut cx, |view, window, cx| {
            view.new_chat(window, cx);
            let id = view.snapshot.selected_session().unwrap().id;
            view.show_chat_artifact(
                id,
                Visual {
                    title: "Cash flow".into(),
                    canvas: false,
                    wide: true,
                    source: Source::Inline("<p>Quarter</p>".into()),
                },
                None,
                Delivery::Agent,
                cx,
            );
            id
        })
        .unwrap();
    cx.run_until_parked();
    assert_eq!(cx.windows().len(), 1, "initial open stays in Vibra");
    window
        .update(&mut cx, |view, _, cx| {
            let session = view.snapshot.selected_session().unwrap();
            assert_eq!(session.artifact_owner, Some(owner));
            view.detach_artifact(session.id, false, cx);
        })
        .unwrap();
    cx.run_until_parked();
    let unrelated = window
        .update(&mut cx, |view, window, cx| {
            view.new_chat(window, cx);
            view.snapshot.selected_session().unwrap().id
        })
        .unwrap();
    cx.run_until_parked();
    for axis in [WorkspaceSplitAxis::Horizontal, WorkspaceSplitAxis::Vertical] {
        assert_eq!(cx.windows().len(), 2, "before split {axis:?}");
        let mut artifact = crate::ui::visualization::artifact_window(&cx);
        match axis {
            WorkspaceSplitAxis::Horizontal => click(&mut artifact, "artifact-split"),
            WorkspaceSplitAxis::Vertical => artifact.simulate_keystrokes("shift-cmd-d"),
        }
        cx.run_until_parked();
        assert_eq!(cx.windows().len(), 1);
        window.update(&mut cx, |view, _, _| {
            let tab = view.snapshot.selected_tab().unwrap();
            assert!(matches!(&tab.layout, PaneLayoutSnapshot::Split { axis: split, .. } if *split == axis));
            assert_eq!(tab.layout.terminal_ids(), [owner, tab.selected_session_id.unwrap()]);
            assert_eq!(view.snapshot.selected_session().unwrap().artifact_owner, Some(owner));
            assert_eq!(view.terminals.len(), 2);
        }).unwrap();
        click(&mut cx, "artifact-agent");
        window
            .update(&mut cx, |view, window, cx| {
                assert_eq!(view.snapshot.selected_session().unwrap().id, owner);
                assert!(
                    view.chats[&owner]
                        .composer
                        .read(cx)
                        .focus_handle(cx)
                        .is_focused(window)
                );
            })
            .unwrap();
        if axis == WorkspaceSplitAxis::Horizontal {
            assert!(cx.debug_bounds("artifact-to-tab").is_some());
            window
                .update(&mut cx, |view, _, cx| {
                    let id = *view.artifact_panes.keys().next().unwrap();
                    view.detach_artifact(id, false, cx);
                })
                .unwrap();
            cx.run_until_parked();
            assert_eq!(cx.windows().len(), 2, "remaining split did not detach");
        }
    }
    window
        .update(&mut cx, |view, window, cx| {
            view.close_pane(owner, window, cx);
            assert!(view.artifact_panes.is_empty());
            assert!(view.snapshot.chat(unrelated).is_some());
            assert_eq!(view.terminals.len(), 2);
            assert!(
                view.snapshot
                    .terminal_sessions()
                    .all(|s| s.artifact_owner.is_none())
            );
            window.remove_window();
        })
        .unwrap();
    cx.run_until_parked();
    assert!(cx.windows().is_empty());
    assert!(inputs.lock().unwrap().is_empty());
    std::fs::remove_dir_all(root).unwrap();
}
