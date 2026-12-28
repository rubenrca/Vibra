use super::render::{TerminalBackgroundRun, collect_background_runs, selection_corners, to_hsla};
use super::*;
use crate::domain::agents::AgentRuntimeState;
use crate::ports::terminal::TerminalAgentKindSource;
use crate::ports::terminal_keyboard::{TerminalKeyEventType, TerminalKeyInput};
use anyhow::Result;
use async_channel::{Receiver, Sender};
use gpui::{Context, KeyBinding, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, TestAppContext};
use std::{cell::RefCell, rc::Rc};

struct MockTerminalPort {
    handle: Arc<MockTerminalHandle>,
}

struct MockTerminalHandle {
    events: Receiver<TerminalEvent>,
    _events_tx: Sender<TerminalEvent>,
    inputs: Mutex<Vec<Vec<u8>>>,
    reject_input: Mutex<bool>,
    resizes: Mutex<Vec<TerminalSize>>,
    mode: Mutex<TerminalInputMode>,
    foreground: Mutex<Option<u32>>,
    program: Mutex<Option<String>>,
    frame: Mutex<Option<Arc<TerminalSnapshot>>>,
    selection: Mutex<Option<String>>,
}

impl MockTerminalPort {
    fn new() -> Self {
        let (events_tx, events) = async_channel::unbounded();
        Self {
            handle: Arc::new(MockTerminalHandle {
                events,
                _events_tx: events_tx,
                inputs: Mutex::new(Vec::new()),
                reject_input: Mutex::new(false),
                resizes: Mutex::new(Vec::new()),
                mode: Mutex::new(TerminalInputMode::default()),
                foreground: Mutex::new(None),
                program: Mutex::new(None),
                frame: Mutex::new(None),
                selection: Mutex::new(None),
            }),
        }
    }
}

impl TerminalPort for MockTerminalPort {
    fn backend_name(&self) -> &'static str {
        "mock"
    }

    fn spawn(
        &self,
        _: Uuid,
        _: &Path,
        _: &std::collections::HashMap<String, String>,
    ) -> Result<Arc<dyn TerminalHandle>> {
        Ok(self.handle.clone())
    }
}

impl TerminalHandle for MockTerminalHandle {
    fn events(&self) -> Receiver<TerminalEvent> {
        self.events.clone()
    }

    fn send_input(&self, input: Vec<u8>) -> Result<()> {
        if *self.reject_input.lock().unwrap() {
            anyhow::bail!("cola PTY llena");
        }
        self.inputs.lock().unwrap().push(input);
        Ok(())
    }

    fn send_key_input(&self, input: TerminalKeyInput) -> Result<()> {
        self.send_input(input.bytes(self.input_mode()))
    }

    fn resize(&self, size: TerminalSize) -> Result<()> {
        self.resizes.lock().unwrap().push(size);
        Ok(())
    }

    fn scroll(&self, _: i32) {}

    fn clear_scrollback(&self) {}

    fn snapshot(&self) -> Arc<TerminalSnapshot> {
        if let Some(frame) = self.frame.lock().unwrap().as_ref() {
            return frame.clone();
        }
        Arc::new(TerminalSnapshot {
            columns: 80,
            rows: 24,
            lines: (0..24)
                .map(|row| {
                    Arc::from(
                        (0..80)
                            .map(|column| {
                                let mut cell = TerminalCell::blank(row, column);
                                cell.foreground = TerminalRgb::new(0xe5, 0xe5, 0xe6);
                                cell.background = TerminalRgb::new(0x10, 0x10, 0x11);
                                cell.underline_color = TerminalRgb::new(0xe5, 0xe5, 0xe6);
                                cell
                            })
                            .collect::<Vec<_>>(),
                    )
                })
                .collect(),
            cursor: None,
            display_offset: 0,
            history_size: 0,
            images: Vec::new(),
        })
    }

    fn input_mode(&self) -> TerminalInputMode {
        *self.mode.lock().unwrap()
    }

    fn foreground_process_id(&self) -> Option<u32> {
        *self.foreground.lock().unwrap()
    }

    fn shell_process_id(&self) -> Option<u32> {
        Some(100)
    }

    fn foreground_process_name(&self) -> Option<String> {
        self.program.lock().unwrap().clone()
    }

    fn clear_selection(&self) {}

    fn start_selection(&self, _: TerminalSelectionType, _: TerminalPoint, _: TerminalCellSide) {}

    fn update_selection(&self, _: TerminalPoint, _: TerminalCellSide) {}

    fn selection_text(&self) -> Option<String> {
        self.selection.lock().unwrap().clone()
    }

    fn search(&self, _: &str, _: TerminalSearchDirection) -> Result<bool> {
        Ok(true)
    }

    fn hyperlink_at(&self, at: TerminalPoint) -> Option<String> {
        self.frame
            .lock()
            .unwrap()
            .as_ref()?
            .lines
            .get(at.row)?
            .get(at.column)?
            .hyperlink
            .as_deref()
            .map(str::to_owned)
    }

    fn acknowledge_wakeup(&self) {}

    fn shutdown(&self) {}
}

fn key(key: &str, modifiers: Modifiers) -> Keystroke {
    Keystroke {
        key: key.into(),
        key_char: Some(key.into()),
        modifiers,
    }
}

fn mock_port() -> (Arc<MockTerminalPort>, Arc<MockTerminalHandle>) {
    let port = Arc::new(MockTerminalPort::new());
    let handle = port.handle.clone();
    (port, handle)
}

fn spawn_terminal(port: Arc<MockTerminalPort>, cx: &mut Context<TerminalView>) -> TerminalView {
    spawn_terminal_with_id(Uuid::new_v4(), port, cx)
}

pub(super) fn agent_terminal(program: &str, cx: &mut Context<TerminalView>) -> TerminalView {
    let (port, handle) = mock_port();
    *handle.program.lock().unwrap() = Some(program.into());
    *handle.foreground.lock().unwrap() = Some(254321);
    spawn_terminal(port, cx)
}

fn spawn_terminal_with_id(
    session_id: Uuid,
    port: Arc<MockTerminalPort>,
    cx: &mut Context<TerminalView>,
) -> TerminalView {
    TerminalView::new_with_environment(
        session_id,
        "Terminal".into(),
        Path::new("/"),
        port,
        HashMap::new(),
        cx,
    )
}

fn open_terminal(
    cx: &mut TestAppContext,
    configure: impl FnOnce(&MockTerminalHandle),
) -> (gpui::WindowHandle<TerminalView>, Arc<MockTerminalHandle>) {
    let (port, handle) = mock_port();
    configure(&handle);
    let window = cx
        .update(|cx| {
            let port = port.clone();
            cx.open_window(Default::default(), |_, cx| {
                cx.new(|cx| spawn_terminal(port, cx))
            })
        })
        .unwrap();
    (window, handle)
}

#[gpui::test]
fn terminal_only_resizes_pty_when_grid_metrics_change(cx: &mut TestAppContext) {
    let (port, handle) = mock_port();
    let (view, cx) = cx.add_window_view(|_, cx| spawn_terminal(port, cx));
    let draw = |cx: &mut gpui::VisualTestContext| {
        cx.update(|window, cx| window.draw(cx).clear());
        cx.run_until_parked();
    };

    draw(cx);
    assert_eq!(handle.resizes.lock().unwrap().len(), 1);
    draw(cx);
    assert_eq!(handle.resizes.lock().unwrap().len(), 1);

    view.update(cx, |view, cx| {
        view.apply_font_size(TERMINAL_FONT_SIZE + 1.0, cx)
    });
    draw(cx);
    let resizes = handle.resizes.lock().unwrap();
    assert_eq!(resizes.len(), 2);
    assert_ne!(resizes[0], resizes[1]);
}

#[gpui::test]
fn a_pending_resize_never_squeezes_or_stretches_terminal_text(cx: &mut TestAppContext) {
    let (port, handle) = mock_port();
    let (view, cx) = cx.add_window_view(|_, cx| spawn_terminal(port, cx));
    // The mock keeps its initial snapshot while the target grid changes.
    for (width, height) in [(1100., 660.), (190., 210.), (920., 520.)] {
        cx.simulate_resize(gpui::size(gpui::px(width), gpui::px(height)));
        cx.update(|window, cx| window.draw(cx).clear());
        cx.run_until_parked();
        let requested = *handle.resizes.lock().unwrap().last().unwrap();
        view.update(cx, |view, _| {
            let bounds = view.last_terminal_bounds.unwrap();
            let cell_width = f32::from(view.last_cell_width.unwrap());
            let line_height = f32::from(view.last_line_height.unwrap());
            assert!(cell_width >= requested.cell_width - 0.01);
            assert!(line_height >= requested.cell_height - 0.01);
            assert!(
                (cell_width * f32::from(requested.columns) - f32::from(bounds.size.width)).abs()
                    < 0.1
            );
            assert!(
                (line_height * f32::from(requested.rows) - f32::from(bounds.size.height)).abs()
                    < 0.1
            );
        });
    }
}

#[gpui::test]
fn copying_a_selection_lights_it_and_its_sweep_ends(cx: &mut TestAppContext) {
    let (port, handle) = mock_port();
    let (view, cx) = cx.add_window_view(|_, cx| spawn_terminal(port, cx));

    // Nothing selected: nothing is copied and nothing lights up.
    view.update(cx, |view, cx| assert!(!view.copy_selection(cx)));
    view.update(cx, |view, _| assert!(view.copy_shine.is_none()));

    *handle.selection.lock().unwrap() = Some("cargo test".into());
    view.update(cx, |view, cx| assert!(view.copy_selection(cx)));
    assert_eq!(
        cx.read_from_clipboard().and_then(|item| item.text()),
        Some("cargo test".into())
    );
    view.update(cx, |view, _| assert!(view.copy_shine.is_some()));

    // Once the sweep has run its course, the next frame lets it go.
    view.update(cx, |view, _| {
        view.copy_shine = Instant::now().checked_sub(COPY_SHINE_DURATION);
    });
    cx.update(|window, cx| window.draw(cx).clear());
    view.update(cx, |view, _| assert!(view.copy_shine.is_none()));
}

#[gpui::test]
fn terminal_key_context_dispatches_product_shortcuts(cx: &mut TestAppContext) {
    cx.update(|cx| {
        cx.bind_keys([
            KeyBinding::new("cmd-f", SearchTerminal, Some("Terminal")),
            KeyBinding::new("cmd-=", IncreaseTerminalFontSize, Some("Terminal")),
        ]);
    });
    let (window, mock_handle) = open_terminal(cx, |_| {});
    window
        .update(cx, |terminal, window, cx| {
            terminal.focus_handle(cx).focus(window);
        })
        .unwrap();

    cx.dispatch_keystroke(*window, Keystroke::parse("cmd-f").unwrap());
    window
        .update(cx, |terminal, _, _| assert!(terminal.search_active))
        .unwrap();

    cx.dispatch_keystroke(*window, Keystroke::parse("escape").unwrap());
    cx.dispatch_keystroke(*window, Keystroke::parse("cmd-=").unwrap());
    window
        .update(cx, |terminal, _, _| {
            assert!(!terminal.search_active);
            assert_eq!(terminal.font_size, TERMINAL_FONT_SIZE + 1.0);
        })
        .unwrap();

    cx.simulate_input(*window, "x");
    assert_eq!(
        mock_handle.inputs.lock().unwrap().as_slice(),
        [b"x".to_vec()]
    );
}

#[gpui::test]
fn key_release_does_not_follow_exited_foreground_job_into_shell(cx: &mut TestAppContext) {
    let (window, handle) = open_terminal(cx, |handle| {
        *handle.mode.lock().unwrap() = TerminalInputMode {
            disambiguate_escape_codes: true,
            report_event_types: true,
            ..TerminalInputMode::default()
        };
        *handle.foreground.lock().unwrap() = Some(200);
    });
    let ctrl_c = key(
        "c",
        Modifiers {
            control: true,
            ..Modifiers::default()
        },
    );
    window
        .update(cx, |terminal, window, cx| {
            terminal.on_key_down(
                &KeyDownEvent {
                    keystroke: ctrl_c.clone(),
                    is_held: false,
                },
                window,
                cx,
            );
        })
        .unwrap();
    *handle.foreground.lock().unwrap() = Some(100);
    window
        .update(cx, |terminal, window, cx| {
            terminal.on_key_up(
                &KeyUpEvent {
                    keystroke: ctrl_c.clone(),
                },
                window,
                cx,
            );
        })
        .unwrap();
    assert_eq!(handle.inputs.lock().unwrap().as_slice(), [b"\x1b[99;5u"]);

    *handle.foreground.lock().unwrap() = Some(300);
    window
        .update(cx, |terminal, window, cx| {
            terminal.on_key_down(
                &KeyDownEvent {
                    keystroke: ctrl_c.clone(),
                    is_held: false,
                },
                window,
                cx,
            );
            terminal.on_key_up(
                &KeyUpEvent {
                    keystroke: ctrl_c.clone(),
                },
                window,
                cx,
            );
        })
        .unwrap();
    assert_eq!(
        handle.inputs.lock().unwrap().as_slice(),
        [
            b"\x1b[99;5u".to_vec(),
            b"\x1b[99;5u".to_vec(),
            b"\x1b[99;5:3u".to_vec(),
        ]
    );
}

#[gpui::test]
fn osc52_clipboard_reads_wait_for_explicit_consent(cx: &mut TestAppContext) {
    cx.write_to_clipboard(ClipboardItem::new_string("token-super-secreto".into()));
    let (window, mock_handle) = open_terminal(cx, |_| {});

    window
        .update(cx, |terminal, _, cx| {
            terminal.handle_terminal_event(
                TerminalEvent::ClipboardLoad(Arc::new(|text| format!("OSC52:{text}"))),
                cx,
            );
            assert_eq!(terminal.pending_confirmations.len(), 1);
        })
        .unwrap();
    assert!(mock_handle.inputs.lock().unwrap().is_empty());

    window
        .update(cx, |terminal, _, cx| {
            terminal.confirm_pending_action(cx);
        })
        .unwrap();
    assert_eq!(
        mock_handle.inputs.lock().unwrap().as_slice(),
        [b"OSC52:token-super-secreto".to_vec()]
    );
}

#[gpui::test]
fn denying_an_osc52_clipboard_read_sends_empty_response(cx: &mut TestAppContext) {
    cx.write_to_clipboard(ClipboardItem::new_string("no-compartir".into()));
    let (window, mock_handle) = open_terminal(cx, |_| {});

    window
        .update(cx, |terminal, _, cx| {
            terminal.handle_terminal_event(
                TerminalEvent::ClipboardLoad(Arc::new(|text| format!("\x1b]52;c;{text}\x07"))),
                cx,
            );
            terminal.cancel_pending_action(cx);
        })
        .unwrap();

    assert_eq!(
        mock_handle.inputs.lock().unwrap().as_slice(),
        [b"\x1b]52;c;\x07".to_vec()]
    );
}

#[gpui::test]
fn osc52_read_flood_caps_pending_confirmations(cx: &mut TestAppContext) {
    cx.write_to_clipboard(ClipboardItem::new_string("private".into()));
    let (window, mock_handle) = open_terminal(cx, |_| {});
    window
        .update(cx, |terminal, _, cx| {
            for _ in 0..MAX_CLIPBOARD_CONFIRMATIONS + 1 {
                terminal.handle_terminal_event(
                    TerminalEvent::ClipboardLoad(Arc::new(|text| format!("OSC52:{text}"))),
                    cx,
                );
            }
            assert_eq!(
                terminal.pending_confirmations.len(),
                MAX_CLIPBOARD_CONFIRMATIONS
            );
        })
        .unwrap();
    assert_eq!(
        mock_handle.inputs.lock().unwrap().as_slice(),
        [b"OSC52:".to_vec()]
    );
}

#[gpui::test]
fn rejected_terminal_input_shows_error_until_a_write_succeeds(cx: &mut TestAppContext) {
    let (window, handle) = open_terminal(cx, |_| {});

    *handle.reject_input.lock().unwrap() = true;
    window
        .update(cx, |terminal, _, cx| {
            assert!(!terminal.send_protocol(b"\x1b[6n".to_vec(), cx));
            assert!(
                terminal
                    .input_error
                    .as_deref()
                    .is_some_and(|message| message.contains("cola PTY llena"))
            );
            assert!(!terminal.send_key(
                &key("a", Modifiers::default()),
                TerminalKeyEventType::Press,
                cx,
            ));
            assert!(terminal.input_error.is_some());
        })
        .unwrap();
    assert!(handle.inputs.lock().unwrap().is_empty());

    *handle.reject_input.lock().unwrap() = false;
    window
        .update(cx, |terminal, _, cx| {
            assert!(terminal.send(b"ok".to_vec(), cx));
            assert!(terminal.input_error.is_none());
        })
        .unwrap();
    assert_eq!(handle.inputs.lock().unwrap().as_slice(), [b"ok".to_vec()]);
}

#[gpui::test]
fn external_paste_reports_confirmation_cancellation_and_exit(cx: &mut TestAppContext) {
    let (port, handle) = mock_port();
    let session_id = Uuid::new_v4();
    let (view, cx) = cx.add_window_view(|_, cx| spawn_terminal_with_id(session_id, port, cx));
    let resolved = Rc::new(RefCell::new(Vec::new()));
    let sink = resolved.clone();
    cx.update(|_, cx| {
        cx.subscribe(&view, move |_, event: &TerminalViewEvent, _| {
            if let TerminalViewEvent::ExternalPasteResolved {
                session_id,
                token,
                accepted,
            } = event
            {
                sink.borrow_mut().push((*session_id, *token, *accepted));
            }
        })
        .detach();
    });

    let accepted_token = Uuid::new_v4();
    view.update(cx, |terminal, cx| {
        assert_eq!(
            terminal.insert_external_text("review\nbody", accepted_token, cx),
            TerminalInsertStatus::Pending
        );
        assert!(handle.inputs.lock().unwrap().is_empty());
        terminal.confirm_pending_action(cx);
    });
    cx.run_until_parked();
    assert_eq!(
        resolved.borrow().as_slice(),
        [(session_id, accepted_token, true)]
    );
    assert_eq!(handle.inputs.lock().unwrap().len(), 1);

    let cancelled_token = Uuid::new_v4();
    view.update(cx, |terminal, cx| {
        assert_eq!(
            terminal.insert_external_text("review\nbody", cancelled_token, cx),
            TerminalInsertStatus::Pending
        );
        terminal.cancel_pending_action(cx);
    });
    cx.run_until_parked();
    assert_eq!(resolved.borrow()[1], (session_id, cancelled_token, false));
    assert_eq!(handle.inputs.lock().unwrap().len(), 1);

    let rejected_token = Uuid::new_v4();
    *handle.reject_input.lock().unwrap() = true;
    view.update(cx, |terminal, cx| {
        assert_eq!(
            terminal.insert_external_text("review\nbody", rejected_token, cx),
            TerminalInsertStatus::Pending
        );
        terminal.confirm_pending_action(cx);
        assert!(terminal.input_error.is_some());
    });
    cx.run_until_parked();
    assert_eq!(resolved.borrow()[2], (session_id, rejected_token, false));
    assert_eq!(handle.inputs.lock().unwrap().len(), 1);
    *handle.reject_input.lock().unwrap() = false;

    let exited_token = Uuid::new_v4();
    view.update(cx, |terminal, cx| {
        assert_eq!(
            terminal.insert_external_text("review\nbody", exited_token, cx),
            TerminalInsertStatus::Pending
        );
        terminal.handle_terminal_event(TerminalEvent::Exit(Some(0)), cx);
        assert!(terminal.pending_confirmations.is_empty());
    });
    cx.run_until_parked();
    assert_eq!(resolved.borrow()[3], (session_id, exited_token, false));
    assert_eq!(handle.inputs.lock().unwrap().len(), 1);
}

#[gpui::test]
fn external_paste_immediate_status_tracks_pty_acceptance(cx: &mut TestAppContext) {
    let (window, handle) = open_terminal(cx, |_| {});
    handle.mode.lock().unwrap().bracketed_paste = true;
    window
        .update(cx, |terminal, _, cx| {
            assert_eq!(
                terminal.insert_external_text("review\nbody", Uuid::new_v4(), cx),
                TerminalInsertStatus::Accepted
            );
            assert!(terminal.pending_confirmations.is_empty());
        })
        .unwrap();
    assert_eq!(handle.inputs.lock().unwrap().len(), 1);

    *handle.reject_input.lock().unwrap() = true;
    window
        .update(cx, |terminal, _, cx| {
            assert_eq!(
                terminal.insert_external_text("review\nbody", Uuid::new_v4(), cx),
                TerminalInsertStatus::Rejected
            );
            assert!(terminal.input_error.is_some());
            assert!(terminal.pending_confirmations.is_empty());
        })
        .unwrap();
    assert_eq!(handle.inputs.lock().unwrap().len(), 1);
}

#[gpui::test]
fn terminal_failure_survives_exit_and_rejects_input_and_pending_pastes(cx: &mut TestAppContext) {
    let (port, handle) = mock_port();
    let session_id = Uuid::new_v4();
    let (view, cx) = cx.add_window_view(|_, cx| spawn_terminal_with_id(session_id, port, cx));
    let resolved = Rc::new(RefCell::new(Vec::new()));
    let sink = resolved.clone();
    cx.update(|_, cx| {
        cx.subscribe(&view, move |_, event: &TerminalViewEvent, _| {
            if let TerminalViewEvent::ExternalPasteResolved {
                token, accepted, ..
            } = event
            {
                sink.borrow_mut().push((*token, *accepted));
            }
        })
        .detach();
    });
    let token = Uuid::new_v4();
    view.update(cx, |terminal, cx| {
        assert_eq!(
            terminal.insert_external_text("review\nbody", token, cx),
            TerminalInsertStatus::Pending
        );
        terminal.handle_terminal_event(
            TerminalEvent::Failed("Terminal engine lock poisoned".into()),
            cx,
        );
        assert!(terminal.failed);
        assert!(!terminal.exited);
        assert!(terminal.pending_confirmations.is_empty());
        let error = terminal.error.clone();
        assert!(
            error
                .as_deref()
                .is_some_and(|error| error.contains("Terminal engine lock poisoned"))
        );

        assert!(!terminal.send(b"input".to_vec(), cx));
        assert!(!terminal.send_protocol(b"protocol".to_vec(), cx));
        assert!(!terminal.send_key(
            &key("a", Modifiers::none()),
            TerminalKeyEventType::Press,
            cx
        ));
        assert_eq!(
            terminal.insert_external_text("more\ntext", Uuid::new_v4(), cx),
            TerminalInsertStatus::Rejected
        );
        terminal.request_paste("manual\npaste".into(), cx);
        assert!(terminal.pending_confirmations.is_empty());

        terminal.handle_terminal_event(TerminalEvent::Exit(Some(1)), cx);
        assert!(terminal.failed && terminal.exited);
        assert_eq!(terminal.error, error);
        assert!(terminal.input_error.is_none());
    });
    cx.run_until_parked();
    assert_eq!(resolved.borrow().as_slice(), [(token, false)]);
    assert!(handle.inputs.lock().unwrap().is_empty());
}

#[test]
fn application_cursor_uses_ss3_sequences() {
    let bytes = key_bytes(
        &key("up", Modifiers::default()),
        TerminalInputMode {
            application_cursor: true,
            ..TerminalInputMode::default()
        },
    );
    assert_eq!(bytes.as_deref(), Some(b"\x1bOA".as_slice()));
}

#[test]
fn control_letters_map_to_ascii_control_codes() {
    let bytes = key_bytes(
        &key(
            "c",
            Modifiers {
                control: true,
                ..Modifiers::default()
            },
        ),
        TerminalInputMode::default(),
    );
    assert_eq!(bytes, Some(vec![3]));
}

#[test]
fn background_runs_preserve_tui_colors_and_selection_during_resize() {
    let black = TerminalRgb::new(0, 0, 0);
    let blue = TerminalRgb::new(20, 40, 80);
    let cell = |row, column, background| {
        TerminalCell::with_text(
            row,
            column,
            " ",
            TerminalRgb::new(255, 255, 255),
            background,
        )
    };
    let mut selected = cell(0, 2, blue);
    selected.selected = true;
    let snapshot = TerminalSnapshot {
        columns: 3,
        rows: 2,
        // A shorter row may arrive while the terminal is resizing.
        lines: vec![
            Arc::from([cell(0, 0, black), cell(0, 1, blue), selected]),
            Arc::from([cell(1, 0, black)]),
        ],
        cursor: None,
        display_offset: 0,
        history_size: 0,
        images: Vec::new(),
    };
    let mut coverage = [0; 6];
    let mut backgrounds = [to_hsla(black); 6];
    for run in collect_background_runs(&snapshot) {
        assert!(run.row < 2 && run.columns.end <= 3);
        for column in run.columns {
            let index = run.row * 3 + column;
            coverage[index] += 1;
            backgrounds[index] = run.color;
        }
    }
    assert_eq!(coverage, [1; 6], "background tints must never overlap");
    assert_eq!(
        backgrounds,
        [
            to_hsla(black),
            to_hsla(blue),
            colors().selection.into(),
            to_hsla(black),
            to_hsla(black),
            to_hsla(black),
        ]
    );
}

#[test]
fn screen_fallback_detects_supported_agents_and_waiting_state() {
    let snapshot = TerminalSnapshot {
        columns: 80,
        rows: 1,
        lines: vec![Arc::from([TerminalCell::with_text(
            0,
            0,
            "Claude Code — allow? [y/n]",
            TerminalRgb::new(255, 255, 255),
            TerminalRgb::new(0, 0, 0),
        )])],
        cursor: None,
        display_offset: 0,
        history_size: 0,
        images: Vec::new(),
    };

    let presence = detect_agent_presence("Terminal", &snapshot, None, None, None, None).unwrap();

    assert_eq!(presence.kind, "Claude");
    assert_eq!(presence.state, AgentRuntimeState::Waiting);

    let title_presence =
        detect_agent_presence("OpenAI Codex", &snapshot, None, None, None, None).unwrap();
    assert_eq!(title_presence.kind, "Codex");
    assert_eq!(title_presence.state, AgentRuntimeState::Waiting);
}

#[test]
fn grok_permission_mode_badge_is_not_a_waiting_prompt() {
    let snapshot = blank_agent_snapshot();
    let working = detect_agent_presence(
        ".. - Preparing read_file... - Add Sidebar",
        &snapshot,
        Some("❯\nalways-approve   42%"),
        Some("grok"),
        Some(7),
        None,
    )
    .unwrap();
    assert_eq!(working.kind, "Grok");
    assert_eq!(working.state, AgentRuntimeState::Working);

    let responding = detect_agent_presence(
        "Responding - vibra",
        &snapshot,
        Some("always-approve"),
        Some("grok"),
        Some(7),
        None,
    )
    .unwrap();
    assert_eq!(responding.state, AgentRuntimeState::Working);

    let idle = detect_agent_presence(
        "vibra",
        &snapshot,
        Some("❯\nalways-approve   12%"),
        Some("grok"),
        Some(7),
        None,
    )
    .unwrap();
    assert_eq!(idle.state, AgentRuntimeState::Idle);
    assert_eq!(
        detect_agent_presence(
            "vibra",
            &snapshot,
            Some("corresponding change\nalways-approve"),
            Some("grok"),
            Some(7),
            None,
        )
        .unwrap()
        .state,
        AgentRuntimeState::Idle
    );

    let permission = detect_agent_presence(
        "Action Required - vibra",
        &snapshot,
        Some("Yes, allow once\nNo, reject\nalways-approve"),
        Some("grok"),
        Some(7),
        None,
    )
    .unwrap();
    assert_eq!(permission.state, AgentRuntimeState::Waiting);
    assert_eq!(
        detect_agent_presence(
            "Terminal",
            &snapshot,
            Some("approve this command?"),
            Some("grok"),
            Some(7),
            None,
        )
        .unwrap()
        .state,
        AgentRuntimeState::Waiting
    );
}

#[test]
fn pinned_identity_ignores_other_agent_names_on_screen() {
    let snapshot = blank_agent_snapshot();
    let first = detect_agent_presence(
        "Terminal",
        &snapshot,
        Some("Gemini CLI\n> "),
        Some("node"),
        Some(9),
        None,
    )
    .unwrap();
    assert_eq!(first.kind, "Gemini");
    assert_eq!(first.kind_source, TerminalAgentKindSource::Screen);

    let quoted = detect_agent_presence(
        "Terminal",
        &snapshot,
        Some("Compared with Claude Code and Codex...\n> "),
        Some("node"),
        Some(9),
        Some(&first),
    )
    .unwrap();
    assert_eq!(quoted.kind, "Gemini", "screen text must not re-identify");

    let scrolled = detect_agent_presence(
        "Terminal",
        &snapshot,
        Some("plain output\n> "),
        Some("node"),
        Some(9),
        Some(&first),
    )
    .unwrap();
    assert_eq!(
        scrolled.kind, "Gemini",
        "a banner scrolling away is not an exit"
    );

    let process = detect_agent_presence(
        "Terminal",
        &snapshot,
        Some("Gemini CLI"),
        Some("codex"),
        Some(9),
        Some(&first),
    )
    .unwrap();
    assert_eq!(process.kind, "Codex", "process evidence always wins");
}

#[test]
fn state_markers_in_conversation_text_are_ignored() {
    let snapshot = blank_agent_snapshot();
    let conversation = "The hook reports permission required when\n\
        a tool runs. Press Enter to confirm is shown by Codex.\n\
        I was thinking about it.\n\
        line 4\nline 5\nline 6\nline 7\nline 8\nline 9\n> \n? for shortcuts";
    let idle = detect_agent_presence(
        "Terminal",
        &snapshot,
        Some(conversation),
        Some("codex"),
        Some(3),
        None,
    )
    .unwrap();
    assert_eq!(idle.state, AgentRuntimeState::Idle);

    let busy = detect_agent_presence(
        "Terminal",
        &snapshot,
        Some("• Working (3s • esc to interrupt)\n1\n2\n3\n4\n5\n6\n7\n8\n> "),
        Some("codex"),
        Some(3),
        None,
    )
    .unwrap();
    assert_eq!(busy.state, AgentRuntimeState::Working);
}

#[test]
fn program_status_decides_activity_and_names_unidentified_agents() {
    use crate::domain::agents::AgentAttention;
    use crate::ports::terminal::{
        ProgramBlock, ProgramState, TerminalAgentStateSource, TerminalProgramStatus,
    };
    let program = |app: Option<&str>, state, block| TerminalProgramStatus {
        process_group: Some(9),
        started_at: Instant::now(),
        app: app.map(str::to_owned),
        state,
        block,
    };
    // `caffeinate -i claude`: the process does not name the agent; its report does.
    let wrapped = apply_program_status(
        None,
        Some(&program(
            Some("claude-code"),
            ProgramState::Blocked,
            Some(ProgramBlock::Permission),
        )),
        Some(9),
        false,
    )
    .unwrap();
    assert_eq!(wrapped.kind, "Claude");
    assert_eq!(wrapped.kind_source, TerminalAgentKindSource::Program);
    assert_eq!(wrapped.state, AgentRuntimeState::Waiting);
    assert_eq!(wrapped.state_source, TerminalAgentStateSource::Program);
    assert_eq!(wrapped.attention, Some(AgentAttention::Permission));
    assert_eq!(wrapped.process_id, Some(9));

    let snapshot = blank_agent_snapshot();
    let detected = detect_agent_presence(
        "Terminal",
        &snapshot,
        Some("• Working (3s • esc to interrupt)"),
        Some("codex"),
        Some(9),
        None,
    )
    .unwrap();
    assert_eq!(detected.state, AgentRuntimeState::Working);
    assert_eq!(detected.state_source, TerminalAgentStateSource::Heuristic);
    // The program said it is at rest, whatever the footer still shows.
    let reported = apply_program_status(
        Some(detected.clone()),
        Some(&program(Some("codex"), ProgramState::Idle, None)),
        Some(9),
        false,
    )
    .unwrap();
    assert_eq!(reported.kind_source, TerminalAgentKindSource::Process);
    assert_eq!(reported.state, AgentRuntimeState::Idle);
    assert_eq!(reported.state_source, TerminalAgentStateSource::Program);
    let booting = apply_program_status(
        Some(detected.clone()),
        Some(&program(Some("codex"), ProgramState::Working, None)),
        Some(9),
        true,
    )
    .unwrap();
    assert_eq!(
        booting.state,
        AgentRuntimeState::Idle,
        "boot work is not a turn"
    );
    let unnamed = apply_program_status(
        Some(detected.clone()),
        Some(&program(None, ProgramState::Working, None)),
        Some(9),
        false,
    )
    .unwrap();
    assert_eq!(unnamed.state_source, TerminalAgentStateSource::Program);
    assert_eq!(
        apply_program_status(
            Some(detected.clone()),
            Some(&program(Some("claude-code"), ProgramState::Idle, None)),
            Some(9),
            false,
        ),
        Some(detected),
        "a report naming another agent is not this agent's"
    );
    for app in [None, Some("rsync")] {
        assert!(
            apply_program_status(
                None,
                Some(&program(app, ProgramState::Working, None)),
                Some(9),
                false,
            )
            .is_none(),
            "a non-agent program's report is not agent activity"
        );
    }
}

#[test]
fn title_glyphs_report_claude_and_gemini_states() {
    let snapshot = blank_agent_snapshot();
    let state = |title: &str, screen: &str| {
        detect_agent_presence(
            title,
            &snapshot,
            Some(screen),
            Some("gemini"),
            Some(3),
            None,
        )
        .unwrap()
        .state
    };
    assert_eq!(state("◇  Ready (vibra)", "> "), AgentRuntimeState::Idle);
    assert_eq!(
        state("✦  Working… (vibra)", "> "),
        AgentRuntimeState::Working
    );
    assert_eq!(
        state("⏲  Working… (vibra)", "> "),
        AgentRuntimeState::Working
    );
    assert_eq!(
        state("✋  Action Required (vibra)", "> "),
        AgentRuntimeState::Waiting
    );
    assert_eq!(state("⠂ Fix the login", "> "), AgentRuntimeState::Working);
    assert_eq!(state("◐ Fix the login", "> "), AgentRuntimeState::Working);
    assert_eq!(
        state("✳ Fix the login", "esc to interrupt"),
        AgentRuntimeState::Idle,
        "the title's rest glyph outranks a stale footer"
    );
    assert_eq!(
        state("✳ Fix the login", "Allow once\nDon't ask again"),
        AgentRuntimeState::Waiting,
        "a prompt on screen still needs the user"
    );
}

fn blank_agent_snapshot() -> TerminalSnapshot {
    TerminalSnapshot {
        columns: 80,
        rows: 1,
        lines: vec![Arc::from([TerminalCell::with_text(
            0,
            0,
            " ",
            TerminalRgb::new(255, 255, 255),
            TerminalRgb::new(0, 0, 0),
        )])],
        cursor: None,
        display_offset: 0,
        history_size: 0,
        images: Vec::new(),
    }
}

#[test]
fn process_name_detects_codex_before_screen_banner() {
    let snapshot = TerminalSnapshot {
        columns: 80,
        rows: 1,
        lines: vec![Arc::from([TerminalCell::with_text(
            0,
            0,
            "ready",
            TerminalRgb::new(255, 255, 255),
            TerminalRgb::new(0, 0, 0),
        )])],
        cursor: None,
        display_offset: 0,
        history_size: 0,
        images: Vec::new(),
    };

    let presence = detect_agent_presence(
        "Claude Code",
        &snapshot,
        None,
        Some("codex-code-mode-host"),
        Some(42),
        None,
    )
    .unwrap();
    assert_eq!(presence.kind, "Codex");
    assert_eq!(presence.kind_source, TerminalAgentKindSource::Process);
    assert_eq!(presence.state, AgentRuntimeState::Idle);
    assert_eq!(presence.process_id, Some(42));

    let bare = detect_agent_presence(
        "Terminal",
        &snapshot,
        None,
        Some("/usr/local/bin/codex"),
        Some(43),
        None,
    )
    .unwrap();
    assert_eq!(bare.kind, "Codex");
    assert_eq!(bare.kind_source, TerminalAgentKindSource::Process);
    assert_eq!(
        detect_agent_presence("Terminal", &snapshot, None, Some("goose"), Some(46), None)
            .unwrap()
            .kind,
        "Goose"
    );
    assert_eq!(
        detect_agent_presence(
            "Terminal",
            &snapshot,
            None,
            Some("/usr/local/bin/cursor-agent"),
            Some(47),
            None,
        )
        .unwrap()
        .kind,
        "Cursor"
    );

    let process_with_state_word = detect_agent_presence(
        "Terminal",
        &snapshot,
        None,
        Some("codex-working"),
        Some(44),
        None,
    )
    .unwrap();
    assert_eq!(process_with_state_word.state, AgentRuntimeState::Idle);
    assert!(AgentKind::from_process_name("codexical").is_none());
    assert!(
        detect_agent_presence(
            "Claude Code",
            &snapshot,
            Some("old Claude Code output"),
            Some("/bin/zsh"),
            Some(45),
            None,
        )
        .is_none(),
        "a shell must win over stale title and scrollback evidence"
    );
}

#[test]
fn bracketed_paste_is_wrapped_and_cannot_close_early() {
    assert_eq!(
        paste_bytes("uno\x1b[201~dos", true),
        b"\x1b[200~unodos\x1b[201~"
    );
    assert_eq!(
        paste_bytes("uno\x03dos\x1b[31m", true),
        b"\x1b[200~unodos[31m\x1b[201~"
    );
}

#[test]
fn plain_paste_normalizes_line_endings_to_enter() {
    assert_eq!(paste_bytes("uno\r\ndos\ntres", false), b"uno\rdos\rtres");
}

#[test]
fn paste_filters_non_text_control_characters() {
    assert_eq!(
        paste_bytes("uno\0\x04\x07\tdos", true),
        b"\x1b[200~uno\tdos\x1b[201~"
    );
}

#[test]
fn multiline_and_control_pastes_require_confirmation() {
    assert!(!paste_requires_confirmation("cargo test"));
    assert!(!paste_requires_confirmation("uno\tdos"));
    assert!(paste_requires_confirmation("cargo test\nrm -rf build"));
    assert!(paste_requires_confirmation("echo\x1b[31m"));
}

#[test]
fn clipboard_image_detection_ignores_text_only_items() {
    let text = ClipboardItem::new_string("hola".into());
    assert!(!clipboard_has_image(&text));
    for (text, image) in [
        ("https://example.com/diagram.png", true),
        ("", true),
        ("some rich text", false),
        ("https://example.com/ change this", false),
        ("https://example.com/\nrm file", false),
        ("table\tdata", false),
        ("file:///tmp/not-an-image", false),
    ] {
        assert_eq!(
            input::clipboard_may_pair_with_image(&ClipboardItem::new_string(text.into())),
            image
        );
    }
}

#[test]
fn modified_arrows_use_xterm_modifier_parameters() {
    let bytes = key_event_bytes(
        &key(
            "up",
            Modifiers {
                shift: true,
                control: true,
                ..Modifiers::default()
            },
        ),
        TerminalInputMode::default(),
        TerminalKeyEventType::Press,
    );
    assert_eq!(bytes.as_deref(), Some(b"\x1b[1;6A".as_slice()));
}

#[test]
fn kitty_keyboard_reports_press_repeat_and_release() {
    let mode = TerminalInputMode {
        disambiguate_escape_codes: true,
        report_event_types: true,
        ..TerminalInputMode::default()
    };
    let keystroke = key(
        "c",
        Modifiers {
            control: true,
            ..Modifiers::default()
        },
    );
    assert_eq!(
        key_event_bytes(&keystroke, mode, TerminalKeyEventType::Press).as_deref(),
        Some(b"\x1b[99;5u".as_slice())
    );
    assert_eq!(
        key_event_bytes(&keystroke, mode, TerminalKeyEventType::Repeat).as_deref(),
        Some(b"\x1b[99;5:2u".as_slice())
    );
    assert_eq!(
        key_event_bytes(&keystroke, mode, TerminalKeyEventType::Release).as_deref(),
        Some(b"\x1b[99;5:3u".as_slice())
    );
}

#[test]
fn sgr_mouse_reports_coordinates_modifiers_and_release() {
    let mode = TerminalInputMode {
        sgr_mouse: true,
        mouse_report_click: true,
        ..TerminalInputMode::default()
    };
    let modifiers = Modifiers {
        control: true,
        ..Modifiers::default()
    };
    let point = TerminalPoint { row: 4, column: 9 };
    assert_eq!(
        mouse_report_bytes(point, 0, MouseReportState::Pressed, modifiers, mode).as_deref(),
        Some(b"\x1b[<16;10;5M".as_slice())
    );
    assert_eq!(
        mouse_report_bytes(point, 0, MouseReportState::Released, modifiers, mode).as_deref(),
        Some(b"\x1b[<16;10;5m".as_slice())
    );
}

#[test]
fn legacy_mouse_uses_x10_packet_encoding() {
    let point = TerminalPoint { row: 1, column: 2 };
    assert_eq!(
        mouse_report_bytes(
            point,
            0,
            MouseReportState::Pressed,
            Modifiers::default(),
            TerminalInputMode {
                mouse_report_click: true,
                ..TerminalInputMode::default()
            },
        ),
        Some(vec![0x1b, b'[', b'M', 32, 35, 34])
    );
}

#[test]
fn hyperlink_opening_is_limited_to_expected_schemes() {
    assert!(is_safe_hyperlink("https://example.com"));
    assert!(is_safe_hyperlink("mailto:hello@example.com"));
    assert!(!is_safe_hyperlink("javascript:alert(1)"));
}

#[test]
fn selections_round_only_their_outer_corners() {
    let run = |row: usize, columns: std::ops::Range<usize>, selected: bool| TerminalBackgroundRun {
        row,
        columns,
        color: colors().selection.into(),
        selected,
    };
    // A selection from the middle of one line to the start of the third,
    // between cells that are not selected.
    let runs = [
        run(0, 0..4, false),
        run(0, 4..10, true),
        run(1, 0..10, true),
        run(2, 0..3, true),
        run(2, 3..10, false),
    ];
    // Top left, top right, bottom right, bottom left.
    assert_eq!(
        selection_corners(&runs[1], &runs),
        [true, true, false, false]
    );
    assert_eq!(
        selection_corners(&runs[2], &runs),
        [true, false, true, false]
    );
    assert_eq!(
        selection_corners(&runs[3], &runs),
        [false, false, true, true]
    );
}

fn clipboard_picture() -> gpui::Image {
    let mut data = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(16, 12, image::Rgba([4, 5, 6, 200]))
        .write_to(&mut data, image::ImageFormat::Png)
        .unwrap();
    gpui::Image::from_bytes(gpui::ImageFormat::Png, data.into_inner())
}

fn settle_thumbnails(cx: &mut gpui::VisualTestContext) {
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_millis(210));
    cx.run_until_parked();
}

#[gpui::test]
fn clipboard_images_preview_once_per_paste_without_sending_extra_input(cx: &mut TestAppContext) {
    let (port, handle) = mock_port();
    *handle.program.lock().unwrap() = Some("codex".into());
    let (terminal, cx) = cx.add_window_view(|_, cx| spawn_terminal(port, cx));
    cx.update(|window, cx| terminal.read(cx).focus_handle.focus(window));
    cx.write_to_clipboard(ClipboardItem::from(clipboard_picture()));
    assert!(cx.update(|_, cx| cx.read_image_from_clipboard(1)).is_none());
    assert!(
        cx.update(|_, cx| cx.read_image_from_clipboard(1024))
            .is_some()
    );
    cx.simulate_keystrokes("cmd-v");
    settle_thumbnails(cx);
    assert_eq!(handle.inputs.lock().unwrap().as_slice(), [vec![0x16]]);
    terminal.update(cx, |terminal, _| assert_eq!(terminal.previews.loaded(), 1));
    let bounds = cx.debug_bounds("terminal-image-previews").unwrap();
    cx.simulate_click(
        bounds.center() - gpui::point(px(10.), px(0.)),
        Modifiers::none(),
    );
    cx.run_until_parked();
    assert!(cx.debug_bounds("terminal-image-expanded").is_some());
    cx.simulate_keystrokes("escape");
    assert!(cx.debug_bounds("terminal-image-expanded").is_none());
    assert_eq!(handle.inputs.lock().unwrap().as_slice(), [vec![0x16]]);
    cx.simulate_keystrokes("ctrl-v");
    settle_thumbnails(cx);
    terminal.update(cx, |terminal, _| assert_eq!(terminal.previews.loaded(), 2));
    assert_eq!(
        handle.inputs.lock().unwrap().as_slice(),
        [vec![0x16], vec![0x16]]
    );
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    terminal.update(cx, |terminal, _| assert!(terminal.previews.is_empty()));
    assert_eq!(
        handle.inputs.lock().unwrap().as_slice(),
        [vec![0x16], vec![0x16], vec![b'\r']]
    );
    assert_eq!(handle.resizes.lock().unwrap().len(), 1);
}

#[gpui::test]
fn no_image_is_shown_for_plain_shell_rejected_input_or_a_cancelled_paste(cx: &mut TestAppContext) {
    let (port, handle) = mock_port();
    let (terminal, cx) = cx.add_window_view(|_, cx| spawn_terminal(port, cx));
    cx.update(|window, cx| terminal.read(cx).focus_handle.focus(window));
    cx.write_to_clipboard(ClipboardItem::from(clipboard_picture()));
    *handle.program.lock().unwrap() = Some("zsh".into());
    cx.simulate_keystrokes("cmd-v");
    *handle.program.lock().unwrap() = Some("claude".into());
    *handle.reject_input.lock().unwrap() = true;
    cx.simulate_keystrokes("cmd-v");
    settle_thumbnails(cx);
    assert!(handle.inputs.lock().unwrap().is_empty());
    terminal.update(cx, |terminal, _| assert!(terminal.previews.is_empty()));
    *handle.reject_input.lock().unwrap() = false;
    cx.simulate_keystrokes("cmd-v ctrl-u");
    settle_thumbnails(cx);
    terminal.update(cx, |terminal, _| assert!(terminal.previews.is_empty()));
    assert!(cx.debug_bounds("terminal-image-previews").is_none());
    cx.write_to_clipboard(ClipboardItem::new_string("ordinary text".into()));
    cx.simulate_keystrokes("cmd-v");
    assert_eq!(
        handle.inputs.lock().unwrap().last().unwrap(),
        b"ordinary text"
    );
}

#[gpui::test]
fn dropping_images_leaves_the_bracketed_payload_unchanged_and_cli_images_take_priority(
    cx: &mut TestAppContext,
) {
    let (port, handle) = mock_port();
    *handle.program.lock().unwrap() = Some("claude".into());
    handle.mode.lock().unwrap().bracketed_paste = true;
    let (terminal, cx) = cx.add_window_view(|_, cx| spawn_terminal(port, cx));
    let root = std::env::temp_dir().join(format!("vibra-test-images-{}", Uuid::new_v4()));
    std::fs::create_dir(&root).unwrap();
    let file = root.join("my 'photo'.png");
    std::fs::write(&file, clipboard_picture().bytes).unwrap();
    let copy = root.join("second.png");
    std::fs::copy(&file, &copy).unwrap();
    let text = format!(
        "{} {} ",
        crate::domain::work_items::shell_argument(file.to_str().unwrap()),
        crate::domain::work_items::shell_argument(copy.to_str().unwrap())
    );
    terminal.update(cx, |view, cx| {
        view.paste_drop(text.clone(), &[file, copy], cx)
    });
    settle_thumbnails(cx);
    assert_eq!(
        handle.inputs.lock().unwrap().as_slice(),
        [paste_bytes(&text, true)]
    );
    terminal.update(cx, |view, _| assert_eq!(view.previews.loaded(), 2));
    let mut frame = handle.snapshot().as_ref().clone();
    frame.images.push(crate::ports::terminal::TerminalImage {
        bitmap: Arc::new(crate::ports::terminal::TerminalBitmap {
            generation: 4,
            width: 1,
            height: 1,
            pixels: vec![1, 2, 3, 255],
        }),
        layer: 1,
        z: 0,
        column: 1,
        row: 1,
        cell: [8, 18],
        offset: [0, 0],
        size: [32, 32],
        source: [0, 0, 1, 1],
    });
    *handle.frame.lock().unwrap() = Some(Arc::new(frame));
    cx.update(|window, cx| window.draw(cx).clear());
    cx.run_until_parked();
    terminal.update(cx, |view, _| assert!(view.previews.is_empty()));
    assert!(cx.debug_bounds("terminal-image-previews").is_none());
    let at = terminal.update(cx, |view, _| view.last_terminal_bounds.unwrap().origin)
        + gpui::point(px(15.), px(26.));
    handle.mode.lock().unwrap().mouse_report_click = true;
    cx.simulate_click(
        at,
        Modifiers {
            platform: true,
            ..Modifiers::none()
        },
    );
    cx.run_until_parked();
    assert!(cx.debug_bounds("terminal-image-expanded").is_some());
    cx.simulate_keystrokes("left right enter escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("terminal-image-expanded").is_none());
    assert_eq!(
        handle.inputs.lock().unwrap().as_slice(),
        [paste_bytes(&text, true)]
    );
    std::fs::remove_dir_all(root).unwrap();
}

fn artifact_terminal(
    cx: &mut TestAppContext,
    handle: &Arc<MockTerminalHandle>,
) -> (PathBuf, gpui::Entity<TerminalView>, gpui::VisualTestContext) {
    let (root, terminal, mut cx) = crate::ui::workspace_view::artifact_workspace(cx);
    terminal.update(&mut cx, |view, cx| {
        view.handle = Some(handle.clone());
        view.refresh_agent_presence(cx);
        cx.notify();
    });
    cx.update(|window, cx| terminal.read(cx).focus_handle.focus(window));
    (root, terminal, cx)
}

fn close_artifact_workspace(root: PathBuf, cx: &mut gpui::VisualTestContext) {
    cx.update(|window, _| window.remove_window());
    cx.run_until_parked();
    assert!(cx.windows().is_empty());
    std::fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn codex_links_require_a_click_and_do_not_intercept_terminal_input(cx: &mut TestAppContext) {
    cx.update(|cx| cx.bind_keys([crate::artifact_binding()]));
    let (_, handle) = mock_port();
    let mut frame = handle.snapshot().as_ref().clone();
    let home = crate::infrastructure::chat::visualize::home().unwrap();
    let uuid = "019b5750-7c72-7777-8050-07645fda4e5b";
    let uri = format!(
        "file://{}/visualization-viewers/{uuid}/{uuid}/.codex-viewers/test-vibra-absent.html",
        home.display()
    );
    Arc::make_mut(&mut frame.lines[0])[0].set_hyperlink(Some(&uri));
    *handle.frame.lock().unwrap() = Some(Arc::new(frame));
    *handle.program.lock().unwrap() = Some("claude".into());
    *handle.foreground.lock().unwrap() = Some(40);
    let (root, terminal, mut workspace) = artifact_terminal(cx, &handle);
    let cx = &mut workspace;
    let id = terminal.update(cx, |view, cx| {
        view.refresh_agent_presence(cx);
        assert!(!view.open_visual_link(&uri, cx));
        view.session_id
    });
    cx.run_until_parked();
    let open: &'static str = Box::leak(format!("open-terminal-visual-{id}").into_boxed_str());
    assert!(cx.debug_bounds(open).is_none());
    *handle.program.lock().unwrap() = Some("codex".into());
    *handle.foreground.lock().unwrap() = Some(41);
    terminal.update(cx, |view, cx| view.refresh_agent_presence(cx));
    cx.run_until_parked();
    let trigger = cx.debug_bounds(open).unwrap();
    cx.simulate_click(trigger.center(), Modifiers::none());
    cx.run_until_parked();
    terminal.update(cx, |view, _| assert!(view.viewer.open()));
    assert_eq!(cx.windows().len(), 1);
    assert!(cx.debug_bounds("artifact-canvas").is_some());
    assert!(handle.inputs.lock().unwrap().is_empty());
    // Return to the agent tab before typing in the original terminal.
    cx.simulate_keystrokes("shift-cmd-a");
    cx.simulate_input("x");
    cx.run_until_parked();
    assert_eq!(handle.inputs.lock().unwrap().as_slice(), [b"x"]);
    terminal.update(cx, |view, cx| {
        assert!(view.viewer.open());
        view.start_search(cx);
        assert!(view.viewer.open());
        view.close_search(true, cx);
    });
    assert!(cx.debug_bounds("artifact-canvas").is_none());
    cx.simulate_keystrokes("shift-cmd-a");
    cx.dispatch_action(crate::CloseTerminal);
    cx.run_until_parked();
    assert_eq!(cx.windows().len(), 1);
    assert!(cx.debug_bounds(open).is_some());
    cx.simulate_keystrokes("shift-cmd-a");
    cx.run_until_parked();
    terminal.update(cx, |view, _| assert!(view.viewer.open()));
    assert!(cx.debug_bounds("artifact-canvas").is_some());
    cx.simulate_keystrokes("shift-cmd-a");
    cx.simulate_keystrokes("shift-cmd-a");
    cx.run_until_parked();
    assert_eq!(cx.windows().len(), 1, "reveal should reuse the same tab");
    cx.dispatch_action(crate::CloseTerminal);
    cx.run_until_parked();
    terminal.update(cx, |view, cx| {
        assert!(!view.viewer.open());
        assert!(!view.open_visual_link("file:///tmp/other.html", cx));
        assert!(view.open_visual_link(&uri, cx));
        assert!(view.viewer.open());
        *handle.program.lock().unwrap() = Some("zsh".into());
        view.refresh_agent_presence(cx);
        assert!(!view.viewer.open());
    });
    assert_eq!(handle.inputs.lock().unwrap().as_slice(), [b"x"]);
    assert!(handle.resizes.lock().unwrap().len() > 1);
    close_artifact_workspace(root, cx);
}

#[gpui::test]
fn authenticated_canvas_survives_prompts_and_respects_collapse_until_session_end(
    cx: &mut TestAppContext,
) {
    use crate::infrastructure::chat::visualize::CodexArtifact;

    let (_, handle) = mock_port();
    *handle.foreground.lock().unwrap() = Some(41);
    *handle.program.lock().unwrap() = Some("codex".into());
    let (root, terminal, mut workspace) = artifact_terminal(cx, &handle);
    let cx = &mut workspace;
    let thread = Uuid::parse_str("019b5750-7c72-7777-8050-07645fda4e5b").unwrap();
    let target = || {
        CodexArtifact::from_reply(thread, "::codex-inline-vis{file=\"demo.html\"}", None)
            .unwrap()
            .in_pane(thread, Path::new("/"))
    };
    let id = terminal.update(cx, |view, cx| {
        view.refresh_agent_presence(cx);
        view.session_id
    });
    let open: &'static str = Box::leak(format!("open-terminal-visual-{id}").into_boxed_str());
    cx.run_until_parked();
    assert!(cx.debug_bounds(open).is_none());
    let resizes = handle.resizes.lock().unwrap().len();
    terminal.update(cx, |view, cx| {
        view.set_codex_result(Some(thread), target(), cx)
    });
    cx.run_until_parked();
    assert_eq!(cx.windows().len(), 1);
    assert!(cx.debug_bounds("artifact-canvas").is_some());
    assert_eq!(handle.resizes.lock().unwrap().len(), resizes);
    assert!(cx.debug_bounds(open).is_none());
    terminal.update(cx, |view, cx| {
        assert!(view.viewer.open());
        view.set_codex_result(Some(thread), None, cx);
        assert!(view.viewer.open());
        view.viewer.close(cx);
        view.set_codex_result(Some(thread), target(), cx);
        assert!(!view.viewer.open());
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds(open).is_some());
    terminal.update(cx, |view, cx| {
        view.set_codex_result(Some(Uuid::new_v4()), None, cx);
        assert!(!view.viewer.open());
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds(open).is_none());
    terminal.update(cx, |view, cx| {
        view.set_codex_result(Some(thread), target(), cx);
        *handle.program.lock().unwrap() = Some("zsh".into());
        *handle.foreground.lock().unwrap() = Some(42);
        view.refresh_agent_presence(cx);
        view.set_codex_result(Some(thread), target(), cx);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds(open).is_none());
    *handle.program.lock().unwrap() = Some("codex".into());
    *handle.foreground.lock().unwrap() = Some(43);
    terminal.update(cx, |view, cx| view.refresh_agent_presence(cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds(open).is_none());
    assert!(handle.inputs.lock().unwrap().is_empty());
    assert!(handle.resizes.lock().unwrap().len() > 1);
    close_artifact_workspace(root, cx);
}

#[gpui::test]
fn artifact_follow_ups_require_explicit_copy_and_never_send_input(cx: &mut TestAppContext) {
    let (_, handle) = mock_port();
    *handle.foreground.lock().unwrap() = Some(41);
    *handle.program.lock().unwrap() = Some("codex".into());
    let (root, terminal, mut workspace) = artifact_terminal(cx, &handle);
    let cx = &mut workspace;
    let temp = std::env::temp_dir().join(format!("vibra-artifact-{}.html", Uuid::new_v4()));
    std::fs::write(&temp, "<p>January</p>").unwrap();
    terminal.update(cx, |view, cx| {
        view.refresh_agent_presence(cx);
        view.open_visual(
            crate::infrastructure::chat::visualize::ArtifactTarget::selected(temp.clone()),
            cx,
        );
    });
    cx.run_until_parked();
    std::fs::remove_file(&temp).unwrap();
    cx.write_to_clipboard(ClipboardItem::new_string("unchanged".into()));
    let question = "Explain the January figure.";
    let review_id = terminal.update(cx, |view, cx| {
        view.viewer
            .artifacts
            .memory
            .simulate_follow_up(question, cx)
    });
    cx.run_until_parked();
    assert_eq!(
        cx.update(|_, cx| cx.read_from_clipboard().unwrap().text().unwrap()),
        "unchanged"
    );
    let use_id = Box::leak(format!("{review_id}-use").into_boxed_str());
    assert_eq!(cx.windows().len(), 1);
    let use_button = cx.debug_bounds(use_id).unwrap().center();
    cx.simulate_click(use_button, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        cx.update(|_, cx| cx.read_from_clipboard().unwrap().text().unwrap()),
        question
    );
    assert!(handle.inputs.lock().unwrap().is_empty());
    close_artifact_workspace(root, cx);
}

#[gpui::test]
fn withheld_codex_link_recovers_before_file_selection_and_accepts_a_late_completion(
    cx: &mut TestAppContext,
) {
    use crate::infrastructure::chat::visualize::CodexArtifact;
    let (port, handle) = mock_port();
    let mut frame = handle.snapshot().as_ref().clone();
    for (col, ch) in "• Visualization unavailable on this device."
        .chars()
        .enumerate()
    {
        Arc::make_mut(&mut frame.lines[1])[col] = TerminalCell::with_text(
            1,
            col,
            &ch.to_string(),
            TerminalRgb::new(230, 230, 230),
            TerminalRgb::new(24, 24, 24),
        );
    }
    *handle.frame.lock().unwrap() = Some(Arc::new(frame));
    *handle.program.lock().unwrap() = Some("codex".into());
    *handle.foreground.lock().unwrap() = Some(254321);
    let (terminal, cx) = cx.add_window_view(|_, cx| spawn_terminal(port, cx));
    cx.update(|window, cx| terminal.read(cx).focus_handle.focus(window));
    let id = terminal.update(cx, |view, cx| {
        view.working_directory = "/tmp/fixture".into();
        view.refresh_agent_presence(cx);
        view.session_id
    });
    cx.run_until_parked();
    let open: &'static str = Box::leak(format!("open-terminal-visual-{id}").into_boxed_str());
    let trigger = cx.debug_bounds(open).unwrap();
    cx.simulate_click(trigger.center(), Modifiers::none());
    cx.run_until_parked();
    terminal.update(cx, |view, cx| {
        assert!(!view.viewer.open());
        assert!(view.viewer.lookup_failed());
        let thread = Uuid::parse_str("019b5750-7c72-7777-8050-07645fda4e5b").unwrap();
        let path = view.current_working_directory();
        let reply = "\u{e200}visualize\u{e202}{\"path\":\"/tmp/fixture/.build/visualize/day-night.html\"}\u{e201}";
        let target = CodexArtifact::from_reply(thread, reply, Some(&path)).unwrap().in_pane(thread,&path).unwrap();
        view.set_codex_result(Some(thread), Some(target), cx);
        assert!(!view.viewer.lookup_failed());
    });
    cx.run_until_parked();
    let trigger = cx.debug_bounds(open).unwrap();
    cx.simulate_click(trigger.center(), Modifiers::none());
    cx.run_until_parked();
    terminal.update(cx, |view, _| assert!(view.viewer.open()));
    assert!(handle.inputs.lock().unwrap().is_empty());
}

#[gpui::test]
fn program_tiles_follow_the_foreground_job_without_creating_agents(cx: &mut TestAppContext) {
    let (port, handle) = mock_port();
    let view = cx.new(|cx| spawn_terminal(port, cx));
    let changes = Rc::new(RefCell::new(Vec::new()));
    let _subscription = cx.update(|cx| {
        let changes = changes.clone();
        cx.subscribe(&view, move |view, event, cx| {
            if matches!(event, TerminalViewEvent::ProgramTileChanged) {
                changes.borrow_mut().push(view.read(cx).program_tile());
            }
        })
    });
    for (pid, program, expected) in [
        (None, "zsh", Tile::TERMINAL),
        (Some(100), "/bin/zsh", Tile::TERMINAL),
        (Some(101), "ssh", Tile::program("ssh")),
        (Some(101), "ssh", Tile::program("ssh")),
        (Some(102), "nvim", Tile::program("nvim")),
        (Some(103), "git", Tile::program("git")),
        (Some(104), "zsh", Tile::program("zsh")),
        (Some(100), "zsh", Tile::TERMINAL),
    ] {
        *handle.foreground.lock().unwrap() = pid;
        *handle.program.lock().unwrap() = Some(program.to_owned());
        view.update(cx, |view, cx| {
            view.refresh_agent_presence(cx);
            assert!(view.agent_presence.is_none());
            assert_eq!(view.program_tile(), expected);
        });
    }
    assert_eq!(
        *changes.borrow(),
        [
            Tile::program("ssh"),
            Tile::program("nvim"),
            Tile::program("git"),
            Tile::program("zsh"),
            Tile::TERMINAL,
        ]
    );
}

#[gpui::test]
fn only_live_visible_panes_keep_a_clock_and_hidden_panes_receive_wakeups(cx: &mut TestAppContext) {
    let (port, _) = mock_port();
    let view = cx.new(|cx| spawn_terminal(port, cx));
    view.update(cx, |view, cx| {
        assert!(view.idle_task.is_none());
        view.set_surface_visible(true, true, cx);
        assert!(view.idle_task.is_some());
        view.cursor_visible = false;
        view.set_surface_visible(true, false, cx);
        assert!(view.is_surface_visible() && view.idle_task.is_none());
        view.set_surface_visible(false, true, cx);
        assert!(view.idle_task.is_none());
        assert!(view.cursor_visible);
        view.handle_terminal_event(TerminalEvent::Wakeup, cx);
        assert!(view.last_process_probe.is_some());
        view.set_surface_visible(true, true, cx);
        view.handle_terminal_event(TerminalEvent::Exit(Some(0)), cx);
        assert!(view.idle_task.is_none());
        view.set_surface_visible(true, true, cx);
        assert!(view.idle_task.is_none());
    });
}

impl TerminalView {
    /// Exercise the workspace/tab lifecycle with the same foreground detection
    /// and artifact entry point used by the terminal's manual file picker.
    pub(in crate::ui) fn mock_codex_artifact(
        &mut self,
        path: PathBuf,
        cx: &mut Context<Self>,
    ) -> crate::ui::visualization::Memory {
        let (_, handle) = mock_port();
        *handle.foreground.lock().unwrap() = Some(41);
        *handle.program.lock().unwrap() = Some("codex".into());
        self.handle = Some(handle);
        self.refresh_agent_presence(cx);
        self.open_visual(
            crate::infrastructure::chat::visualize::ArtifactTarget::selected(path),
            cx,
        );
        self.viewer.artifacts.memory.clone()
    }
}
