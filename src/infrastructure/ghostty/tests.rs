use super::engine::*;
use super::*;
use crate::ports::terminal_keyboard::{
    TerminalKeyEventType, TerminalKeyInput, TerminalKeystroke, TerminalModifiers,
};
fn engine() -> Engine {
    let (tx, _) = async_channel::unbounded();
    Engine::new(TerminalSize::default(), tx).unwrap()
}
#[test]
fn fragmented_unicode_styles_modes_and_alternate_screen() {
    let mut e = engine();
    for b in "\x1b[38;2;17;101;221mEspañol 日本語 e\u{301} 🦀\x1b[0m".as_bytes() {
        e.feed(&[*b]);
    }
    let s = e.snapshot().unwrap();
    assert_eq!(s.lines[0][0].foreground, TerminalRgb::new(17, 101, 221));
    assert!(e.text(false).unwrap().contains("日本語 e\u{301} 🦀"));
    assert!(s.lines[0].iter().any(|c| c.wide_spacer));
    e.feed(b"\x1b[?2004h\x1b[?1h\x1b[>31u");
    let m = e.mode();
    assert!(m.bracketed_paste && m.application_cursor && m.report_associated_text);
    e.feed(b"\x1b[?1049hALTERNATE");
    assert!(e.mode().alternate_screen);
    assert!(e.text(false).unwrap().contains("ALTERNATE"));
    e.feed(b"\x1b[?1049l");
    assert!(!e.mode().alternate_screen);
    assert!(e.text(false).unwrap().contains("Español"));
}
#[test]
fn snapshot_cache_selection_search_and_hyperlinks() {
    let mut e = engine();
    e.feed(b"hello world\r\n\x1b]8;;https://example.com\x1b\\link\x1b]8;;\x1b\\");
    let a = e.snapshot().unwrap();
    assert_eq!(
        a.lines[1][0].hyperlink.as_deref(),
        Some("https://example.com")
    );
    assert!(Arc::ptr_eq(&a, &e.snapshot().unwrap()));
    e.select(
        1,
        TerminalSelectionType::Semantic,
        TerminalPoint { row: 0, column: 7 },
        TerminalCellSide::Left,
    );
    assert_eq!(e.text(true).as_deref(), Some("world"));
    assert!(e.snapshot().unwrap().lines[0][7].selected);
    e.select(
        0,
        TerminalSelectionType::Simple,
        TerminalPoint::default(),
        TerminalCellSide::Left,
    );
    assert_eq!(unsafe { vg_search(e.p(), b"hello".as_ptr(), 5, 0) }, 1);
    assert_eq!(e.text(true).as_deref(), Some("hello"));
    assert_eq!(
        unsafe { vg_search(e.p(), b"not present".as_ptr(), 11, 0) },
        0
    );
}
#[test]
fn replies_and_scrollback_resize() {
    let mut e = engine();
    e.feed(b"\x1b[6n");
    assert_eq!(
        e.callbacks.replies.drain(..).collect::<Vec<_>>(),
        b"\x1b[1;1R"
    );
    for i in 0..100 {
        e.feed(format!("line {i}\r\n").as_bytes());
    }
    assert!(e.snapshot().unwrap().history_size > 0);
    unsafe { vg_scroll(e.p(), -10) };
    e.dirty = true;
    assert!(e.snapshot().unwrap().display_offset > 0);
    e.resize(TerminalSize {
        columns: 40,
        rows: 12,
        ..TerminalSize::default()
    })
    .unwrap();
    assert_eq!(e.snapshot().unwrap().columns, 40);
    checked(unsafe { vg_clear_history(e.p()) }).unwrap();
    e.dirty = true;
    assert_eq!(e.snapshot().unwrap().history_size, 0);
}
fn wait_for(t: &GhosttyTerminal, needle: &str) {
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        let text = t.engine.lock().unwrap().text(false).unwrap_or_default();
        if text.contains(needle) {
            return;
        }
        assert!(Instant::now() < until, "missing {needle:?}: {text:?}");
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn poisoned_engine_keeps_its_last_snapshot_reports_failure_and_reaps_the_child() {
    let terminal = GhosttyTerminal::spawn(
        Uuid::new_v4(),
        Path::new("/tmp"),
        &HashMap::new(),
        Some(("/bin/sh", &["-c", "printf READY; exec sleep 30"])),
    )
    .unwrap();
    wait_for(&terminal, "READY");
    let snapshot = terminal.snapshot();
    let engine = terminal.engine.clone();
    assert!(
        thread::spawn(move || {
            let _guard = engine.inner.lock().unwrap();
            panic!("intentional engine poison");
        })
        .join()
        .is_err()
    );

    assert!(Arc::ptr_eq(&snapshot, &terminal.snapshot()));
    assert!(terminal.send_input(b"ignored".to_vec()).is_err());
    assert!(terminal.resize(TerminalSize::default()).is_err());
    assert!(
        terminal
            .search("READY", TerminalSearchDirection::Next)
            .is_err()
    );
    assert_eq!(terminal.input_mode(), TerminalInputMode::default());
    assert!(terminal.recent_text(10).is_none());
    assert!(terminal.selection_text().is_none());
    terminal.scroll(1);
    terminal.clear_scrollback();
    terminal.clear_selection();
    terminal.start_selection(
        TerminalSelectionType::Simple,
        TerminalPoint::default(),
        TerminalCellSide::Left,
    );
    terminal.update_selection(TerminalPoint::default(), TerminalCellSide::Right);

    let deadline = Instant::now() + Duration::from_secs(3);
    let mut failures = 0;
    loop {
        match terminal.events.try_recv() {
            Ok(TerminalEvent::Failed(message)) => {
                failures += 1;
                assert!(message.contains("terminal engine failed"));
            }
            Ok(TerminalEvent::Exit(_)) => break,
            _ => {
                assert!(Instant::now() < deadline, "failed terminal was not reaped");
                thread::sleep(Duration::from_millis(10));
            }
        }
    }
    assert_eq!(failures, 1);
    assert!(!terminal.alive.load(Ordering::Acquire));
}

#[test]
fn native_engine_errors_invalidate_the_terminal_once() {
    let (events, receiver) = async_channel::bounded(2);
    let engine = TerminalEngine {
        inner: Mutex::new(Engine::new(TerminalSize::default(), events.clone()).unwrap()),
        failed: AtomicBool::new(false),
        failure: Mutex::new(None),
        last_snapshot: Mutex::new(Arc::new(TerminalSnapshot::default())),
        events,
        signal: UnixStream::pair().unwrap().0,
        shutdown_requested: AtomicBool::new(false),
    };
    assert!(
        engine
            .update::<()>(|_| bail!("native operation failed"))
            .is_err()
    );
    assert!(
        engine
            .update::<()>(|_| panic!("a failed engine must not be used again"))
            .is_err()
    );
    assert!(matches!(receiver.try_recv(), Ok(TerminalEvent::Failed(_))));
    assert!(receiver.try_recv().is_err());
    assert!(engine.shutdown_requested.load(Ordering::Acquire));
}
#[test]
fn real_pty_input_resize_exit_and_environment() {
    let id = Uuid::new_v4();
    let t = GhosttyTerminal::spawn(
        id,
        Path::new("/tmp"),
        &HashMap::from([("VIBRA_PANE_ID".into(), id.to_string())]),
        Some((
            "/bin/sh",
            &[
                "-c",
                concat!(
                    "[ \"$TERM_PROGRAM\" = Vibra ] && [ \"$VIBRA_PANE_ID\" = \"$VIBRA_SESSION_ID\" ] && ",
                    "[ -z \"$REX_BLOCK$REX_SERVER$REX_BIN_DIR$VIBRA_CHAT\" ] || exit 8; ",
                    "printf 'READY\\n'; read answer; ",
                    "printf 'ANSWER=%s TERM=%s\\n' \"$answer\" \"$TERM\"; ",
                    "stty size; exit 7"
                ),
            ],
        )),
    )
    .unwrap();
    wait_for(&t, "READY");
    assert!(t.foreground_process_id().is_some());
    t.resize(TerminalSize {
        columns: 100,
        rows: 30,
        ..TerminalSize::default()
    })
    .unwrap();
    t.send_input(b"from-vibra\n".to_vec()).unwrap();
    wait_for(&t, "ANSWER=from-vibra TERM=xterm-256color");
    wait_for(&t, "30 100");
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        if let Ok(TerminalEvent::Exit(code)) = t.events.try_recv() {
            assert_eq!(code, Some(7));
            break;
        }
        assert!(Instant::now() < until);
        thread::sleep(Duration::from_millis(10));
    }
    assert!(t.send_input(vec![b'x']).is_err());
}
#[test]
fn zsh_keeps_profiles_and_routes_only_local_interactive_codex_to_the_pane() {
    use std::{fs, os::unix::fs::PermissionsExt};
    let id = Uuid::new_v4();
    let root = std::env::temp_dir().join(format!("vibra zsh {id}"));
    let dot = root.join("user config");
    let hook = root.join(".vibra/agent-hooks/vibra-codex.sh");
    fs::create_dir_all(hook.parent().unwrap()).unwrap();
    fs::create_dir_all(&dot).unwrap();
    fs::write(&hook, "#!/bin/sh\nexit 0\n").unwrap();
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o700)).unwrap();
    let cli = root.join("codex");
    fs::write(
        &cli,
        r#"#!/bin/sh
if [ "$1" = --help ]; then echo "  --no-daemon"; exit 0; fi
printf 'RUN'
for arg do printf '<%s>' "$arg"; done
printf '\n'
"#,
    )
    .unwrap();
    fs::set_permissions(&cli, fs::Permissions::from_mode(0o700)).unwrap();
    for (name, c) in [
        (".zshenv", "E"),
        (".zprofile", "P"),
        (".zshrc", "R"),
        (".zlogin", "L"),
    ] {
        fs::write(dot.join(name), format!("v_test+={c}\n")).unwrap();
    }
    let profile = dot.join(".zlogin");
    fs::write(
        profile,
        r#"v_test+=L
export PATH="$HOME:/usr/bin:/bin"
[[ $ZDOTDIR == "$HOME/user config" ]] || exit 5
[[ -z $VIBRA_ORIGINAL_ZDOTDIR ]] || exit 6
PROMPT='my original prompt '
setopt nounset
printf 'FILES=%s\n' "$v_test"
codex
codex --approve-for-me 'two words'
codex --yolo
codex --no-daemon resume id
codex resume
codex exec 'unmodified'
codex agents
codex doctor
codex --remote unix://
codex < /dev/null
print -r -- 'COMPLETE'
"#,
    )
    .unwrap();
    let env = HashMap::from([
        ("HOME".into(), root.to_string_lossy().into_owned()),
        ("ZDOTDIR".into(), dot.to_string_lossy().into_owned()),
        ("VIBRA_CLI".into(), "/bin/false".into()),
        ("VIBRA_AUTOMATION_SOCKET".into(), "test".into()),
        ("VIBRA_PANE_ID".into(), id.to_string()),
    ]);
    let t = GhosttyTerminal::spawn(id, &root, &env, Some(("/bin/zsh", &["-l"]))).unwrap();
    wait_for(&t, "my original prompt");
    let output = t.engine.lock().unwrap().text(false).unwrap();
    assert!(output.contains("FILES=EPRL"), "{output}");
    let runs: Vec<_> = output
        .lines()
        .map(str::trim)
        .filter(|l| l.starts_with("RUN"))
        .collect();
    assert_eq!(
        runs,
        [
            "RUN<--no-daemon>",
            "RUN<--no-daemon><--approve-for-me><two words>",
            "RUN<--no-daemon><--yolo>",
            "RUN<--no-daemon><resume><id>",
            "RUN<--no-daemon><resume>",
            "RUN<exec><unmodified>",
            "RUN<agents>",
            "RUN<doctor>",
            "RUN<--remote><unix://>",
            "RUN",
        ],
        "{output}"
    );
    // A login shell can write its history asynchronously while shutting
    // down. Wait for it to exit before removing its temporary HOME.
    t.send_input(b"exit 0\n".to_vec()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while t.alive.load(Ordering::Acquire) {
        assert!(Instant::now() < deadline, "zsh did not exit");
        thread::sleep(Duration::from_millis(10));
    }
    drop(t);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn real_pty_ctrl_c_and_query_reply() {
    let t = GhosttyTerminal::spawn(
        Uuid::new_v4(),
        Path::new("/tmp"),
        &HashMap::new(),
        Some((
            "/bin/sh",
            &[
                "-c",
                "trap 'printf INTERRUPTED; exit 0' INT; printf READY; read answer",
            ],
        )),
    )
    .unwrap();
    wait_for(&t, "READY");
    t.send_input(vec![3]).unwrap();
    wait_for(&t, "INTERRUPTED");
    let q = GhosttyTerminal::spawn(
        Uuid::new_v4(),
        Path::new("/tmp"),
        &HashMap::new(),
        Some((
            "/bin/sh",
            &[
                "-c",
                concat!(
                    "stty -echo -icanon min 1 time 0; printf '\\033[6n'; ",
                    "dd bs=1 count=6 2>/dev/null | od -An -tx1"
                ),
            ],
        )),
    )
    .unwrap();
    wait_for(&q, "52");
    let reply = q.engine.lock().unwrap().text(false).unwrap();
    assert_eq!(
        reply.split_whitespace().collect::<Vec<_>>(),
        ["1b", "5b", "31", "3b", "31", "52"]
    );
}

#[test]
fn real_pty_answers_the_program_status_probe_before_da1() {
    let script = format!(
        concat!(
            "stty -echo -icanon min 1 time 0; printf '\\033]7501;?\\033\\\\\\033[c'; ",
            "dd bs=1 count={} 2>/dev/null | od -An -tx1"
        ),
        QUERY_REPLY.len() + 3
    );
    let q = GhosttyTerminal::spawn(
        Uuid::new_v4(),
        Path::new("/tmp"),
        &HashMap::new(),
        Some(("/bin/sh", &["-c", &script])),
    )
    .unwrap();
    let hex = |bytes: &[u8]| {
        bytes
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<Vec<_>>()
    };
    let expected = [hex(QUERY_REPLY), hex(b"\x1b[?")].concat();
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        let text = q.engine.lock().unwrap().text(false).unwrap_or_default();
        let tokens = text.split_whitespace().collect::<Vec<_>>();
        if tokens.len() >= expected.len() {
            assert_eq!(tokens, expected);
            break;
        }
        assert!(Instant::now() < until, "missing reply: {text:?}");
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn real_pty_reads_program_status_progress_and_notifications() {
    let t = GhosttyTerminal::spawn(
        Uuid::new_v4(),
        Path::new("/tmp"),
        &HashMap::new(),
        Some((
            "/bin/sh",
            &[
                "-c",
                concat!(
                    "printf '\\033]9;4;3\\007READY1'; read a; ",
                    "printf '\\033]7501;state=blocked:kind=question:app=codex\\033\\\\READY2'; ",
                    "read b; printf '\\033]777;notify;Done;Turn complete\\007'; read c"
                ),
            ],
        )),
    )
    .unwrap();
    let wait_for_status = |expected: ProgramState| {
        let until = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(status) = t.program_status()
                && status.state == expected
            {
                return status;
            }
            assert!(Instant::now() < until, "missing {expected:?}");
            thread::sleep(Duration::from_millis(10));
        }
    };
    wait_for(&t, "READY1");
    let progress = wait_for_status(ProgramState::Working);
    assert_eq!(progress.app, None);
    assert_eq!(progress.process_group, t.foreground_process_id());
    let generation = t.program_status_generation();
    t.send_input(b"\n".to_vec()).unwrap();
    wait_for(&t, "READY2");
    let reported = wait_for_status(ProgramState::Blocked);
    assert_eq!(reported.app.as_deref(), Some("codex"));
    assert_eq!(reported.block, Some(ProgramBlock::Question));
    assert_ne!(t.program_status_generation(), generation);
    t.send_input(b"\n".to_vec()).unwrap();
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        if let Ok(TerminalEvent::DesktopNotification { title, body }) = t.events.try_recv() {
            assert_eq!((title.as_str(), body.as_str()), ("Done", "Turn complete"));
            break;
        }
        assert!(Instant::now() < until, "missing desktop notification");
        thread::sleep(Duration::from_millis(10));
    }
    t.send_input(b"\n".to_vec()).unwrap();
}

#[test]
fn desktop_notification_events_decode_their_length_prefix() {
    let mut data = 4u32.to_le_bytes().to_vec();
    data.extend_from_slice(b"TitlBody");
    assert_eq!(
        desktop_notification(&data),
        Some(("Titl".to_owned(), "Body".to_owned()))
    );
    assert_eq!(desktop_notification(&[9, 0, 0, 0, b'x']), None);
    assert_eq!(desktop_notification(&[1, 0]), None);
}

#[test]
fn queued_ctrl_c_events_use_restored_shell_mode() {
    let t = GhosttyTerminal::spawn(
        Uuid::new_v4(),
        Path::new("/tmp"),
        &HashMap::new(),
        Some((
            "/bin/sh",
            &[
                "-c",
                concat!(
                    "stty raw -echo; printf '\\033[>3uREADY\\r\\n'; ",
                    "dd bs=1 count=3 2>/dev/null | od -An -tx1; ",
                    "printf '\\r\\nDONE'"
                ),
            ],
        )),
    )
    .unwrap();
    wait_for(&t, "READY");
    let input = |event_type| TerminalKeyInput {
        keystroke: TerminalKeystroke {
            key: "c".into(),
            key_char: Some("c".into()),
            modifiers: TerminalModifiers {
                control: true,
                ..TerminalModifiers::default()
            },
        },
        event_type,
    };
    assert_eq!(
        input(TerminalKeyEventType::Release).bytes(t.input_mode()),
        b"\x1b[99;5:3u"
    );
    {
        // Hold the worker before it can write input. This is the same
        // ordering as a TUI's pending cleanup being read before a queued key.
        let mut e = t.engine.lock().unwrap();
        for event_type in [
            TerminalKeyEventType::Release,
            TerminalKeyEventType::Press,
            TerminalKeyEventType::Repeat,
            TerminalKeyEventType::Release,
        ] {
            t.send_key_input(input(event_type)).unwrap();
        }
        e.feed(b"\x1b[<u");
        assert!(!e.mode().kitty_keyboard());
        t.send_input(b"A".to_vec()).unwrap();
    }
    wait_for(&t, "DONE");
    let text = t.engine.lock().unwrap().text(false).unwrap();
    assert_eq!(
        text.split_whitespace().collect::<Vec<_>>(),
        ["READY", "03", "03", "41", "DONE"],
        "Kitty sequences leaked into shell input: {text:?}"
    );
}

#[test]
fn clipboard_write_and_selection_drag() {
    let (tx, rx) = async_channel::unbounded();
    let mut e = Engine::new(TerminalSize::default(), tx).unwrap();
    e.feed(b"\x1b]52;c;aGVsbG8=\x07");
    assert!(matches!(rx.try_recv(), Ok(TerminalEvent::ClipboardStore(text)) if text == "hello"));
    e.feed(b"hello world");
    e.select(
        1,
        TerminalSelectionType::Simple,
        TerminalPoint { row: 0, column: 0 },
        TerminalCellSide::Left,
    );
    e.select(
        2,
        TerminalSelectionType::Simple,
        TerminalPoint { row: 0, column: 4 },
        TerminalCellSide::Right,
    );
    assert_eq!(e.text(true).as_deref(), Some("hello"));
    e.feed(b"\r\n(https://example.com).");
    let snapshot = e.snapshot().unwrap();
    assert_eq!(
        plain_hyperlink(&snapshot.lines[1], 4).as_deref(),
        Some("https://example.com")
    );
    assert_eq!(plain_hyperlink(&snapshot.lines[1], 0), None);
}

#[test]
fn clipboard_reads_are_owned_and_wait_for_consent() {
    use base64::Engine as _;
    let (tx, rx) = async_channel::unbounded();
    let mut e = Engine::new(TerminalSize::default(), tx).unwrap();
    for byte in b"\x1b]52;c;?\x07\x1b]52;p;?\x1b\\" {
        e.feed(&[*byte]);
    }
    assert!(
        e.callbacks.replies.is_empty(),
        "must not answer before consent"
    );
    let TerminalEvent::ClipboardLoad(first) = rx.try_recv().unwrap() else {
        panic!("missing consent event")
    };
    let TerminalEvent::ClipboardLoad(second) = rx.try_recv().unwrap() else {
        panic!("missing consent event")
    };
    // Call after further parser mutations and terminal destruction: callbacks
    // must contain owned protocol strings, never a borrowed Ghostty request.
    e.feed(b"still responsive");
    drop(e);
    let secret = "Español\n\x1b]52;c;injection";
    let encoded = base64::engine::general_purpose::STANDARD.encode(secret);
    assert_eq!(first(secret), format!("\x1b]52;c;{encoded}\x07"));
    assert_eq!(second("hello"), "\x1b]52;p;aGVsbG8=\x1b\\");
    assert!(clipboard_template(b"\x1b]52;c;payload\x07").is_none());
    assert!(clipboard_template(b"\x1b]52;x;\x07").is_none());
}

#[test]
fn full_event_queue_completes_clipboard_read_with_empty_reply() {
    let (tx, rx) = async_channel::bounded(1);
    let mut e = Engine::new(TerminalSize::default(), tx).unwrap();
    e.feed(b"\x1b]52;c;?\x07\x1b]52;p;?\x07");
    assert!(matches!(rx.try_recv(), Ok(TerminalEvent::ClipboardLoad(_))));
    assert_eq!(
        e.callbacks.replies.drain(..).collect::<Vec<_>>(),
        b"\x1b]52;p;\x07"
    );
}

#[test]
fn full_event_queue_does_not_latch_wakeup() {
    let (tx, rx) = async_channel::bounded(1);
    let pending = AtomicBool::new(false);
    tx.try_send(TerminalEvent::Bell).unwrap();
    assert!(!wake(&tx, &pending));
    assert!(!pending.load(Ordering::Acquire));
    assert!(matches!(rx.try_recv(), Ok(TerminalEvent::Bell)));
    assert!(wake(&tx, &pending));
    assert!(matches!(rx.try_recv(), Ok(TerminalEvent::Wakeup)));
}

#[test]
fn exit_event_survives_a_full_event_queue() {
    let terminal = GhosttyTerminal::spawn(
        Uuid::new_v4(),
        Path::new("/tmp"),
        &HashMap::new(),
        Some((
            "/bin/sh",
            &[
                "-c",
                "i=0; while [ \"$i\" -lt 64 ]; do printf '\\a'; i=$((i+1)); done; exit 7",
            ],
        )),
    )
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        match terminal.events.try_recv() {
            Ok(TerminalEvent::Exit(code)) => {
                assert_eq!(code, Some(7));
                break;
            }
            Ok(_) | Err(async_channel::TryRecvError::Empty) => {}
            Err(async_channel::TryRecvError::Closed) => {
                panic!("event stream closed before Exit")
            }
        }
        assert!(
            Instant::now() < deadline,
            "missing Exit after a full event queue"
        );
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn literal_search_preserves_case_whitespace_and_wraps() {
    let mut e = engine();
    e.feed(b"Hello hello HELLO  src/(main|lib).rs\r\nhello");
    for needle in ["hello", "Hello", "HELLO", "src/(main|lib).rs", "  "] {
        assert_eq!(
            unsafe { vg_search(e.p(), needle.as_ptr(), needle.len(), 0) },
            1,
            "{needle}"
        );
        // Selection formatter trims whitespace for copying; compare that policy.
        assert_eq!(e.text(true).unwrap().trim_end(), needle.trim_end());
    }
    assert_eq!(unsafe { vg_search(e.p(), b"hElLo".as_ptr(), 5, 0) }, 0);
    for direction in [0, 0, 0, 1, 1] {
        assert_eq!(
            unsafe { vg_search(e.p(), b"hello".as_ptr(), 5, direction) },
            1
        );
        assert_eq!(e.text(true).as_deref(), Some("hello"));
    }
}

#[test]
fn literal_search_steps_through_dense_case_mismatches() {
    let mut e = engine();
    let line = format!("{}\r\n", "A".repeat(100));
    for _ in 0..1000 {
        e.feed(line.as_bytes());
    }
    let mut steps = 0;
    let result = loop {
        let result = unsafe { vg_search_step(e.p(), b"a".as_ptr(), 1, 0, (steps > 0).into()) };
        steps += 1;
        if result != 2 {
            break result;
        }
        assert!(steps < 3000, "la búsqueda incremental no termina");
    };
    assert_eq!(result, 0);
    assert!(steps > 1, "la búsqueda densa debe ceder el control");
}

#[test]
fn search_scrolls_to_a_match_in_history() {
    let mut e = engine();
    e.feed(b"TARGET\r\n");
    for _ in 0..100 {
        e.feed(b"unrelated row\r\n");
    }
    let before = e.snapshot().unwrap().display_offset;
    assert!(e.snapshot().unwrap().history_size > 0);
    assert_eq!(unsafe { vg_search(e.p(), b"TARGET".as_ptr(), 6, 0) }, 1);
    e.dirty = true;
    let after = e.snapshot().unwrap().display_offset;
    assert!(
        after > before,
        "la coincidencia del historial debe ser visible: antes={before}, después={after}"
    );
    assert_eq!(e.text(true).as_deref(), Some("TARGET"));
}

#[test]
fn incremental_snapshot_keeps_clean_rows_and_clears_dirty_cells() {
    let mut e = engine();
    e.feed(b"row zero\r\nrow one\r\nrow two");
    let before = e.snapshot().unwrap();
    e.feed(b"\x1b[2;1H\x1b[2Kchanged");
    let _ = e.mode(); // Querying modes must not consume pending cell damage.
    let after = e.snapshot().unwrap();
    assert!(Arc::ptr_eq(&before.lines[0], &after.lines[0]));
    assert!(Arc::ptr_eq(&before.lines[2], &after.lines[2]));
    assert!(!Arc::ptr_eq(&before.lines[1], &after.lines[1]));
    assert!(
        e.last_painted_cells <= 160,
        "clean rows must not cross FFI: {}",
        e.last_painted_cells
    );
    assert_eq!(after.lines[1][0].text(), "c");
    assert_eq!(after.lines[1][7].text(), " ");
    e.feed(b"\x1b[2J");
    assert!(
        e.snapshot()
            .unwrap()
            .lines
            .iter()
            .flat_map(|r| r.iter())
            .all(|c| c.text() == " ")
    );
}

#[test]
fn real_pty_sustained_output_and_recent_text_ignore_viewport() {
    let t = GhosttyTerminal::spawn(
        Uuid::new_v4(),
        Path::new("/tmp"),
        &HashMap::new(),
        Some((
            "/bin/sh",
            &[
                "-c",
                concat!(
                    "i=0; while [ $i -lt 12000 ]; do ",
                    "printf 'line-%s abcdefghijklmnopqrstuvwxyz0123456789\\n' $i; ",
                    "i=$((i+1)); done; printf 'FINAL-TAIL'; read answer"
                ),
            ],
        )),
    )
    .unwrap();
    wait_for(&t, "FINAL-TAIL");
    let before = t.snapshot();
    assert!(before.history_size > 0);
    t.scroll(50);
    let scrolled = t.snapshot();
    assert!(scrolled.display_offset > 0);
    assert_ne!(before.lines[0], scrolled.lines[0]);
    let recent = t.recent_text(3).unwrap();
    assert!(recent.contains("FINAL-TAIL"));
    assert!(!recent.contains("line-0 "));
    t.shutdown();
}

#[test]
fn real_vim_enters_and_leaves_alternate_screen() {
    let t = GhosttyTerminal::spawn(
        Uuid::new_v4(),
        Path::new("/tmp"),
        &HashMap::new(),
        Some(("/usr/bin/vim", &["-Nu", "NONE", "-n", "-i", "NONE"])),
    )
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !t.input_mode().alternate_screen {
        assert!(
            Instant::now() < deadline,
            "vim did not enter alternate screen"
        );
        thread::sleep(Duration::from_millis(5));
    }
    t.send_input(b":q!\r".to_vec()).unwrap();
    while t.alive.load(Ordering::Acquire) {
        assert!(Instant::now() < deadline, "vim did not exit");
        thread::sleep(Duration::from_millis(5));
    }
    assert!(!t.input_mode().alternate_screen);
}

#[test]
#[ignore = "manual performance measurement, not a timing-sensitive CI assertion"]
fn profile_sessions() {
    fn peak_rss() -> i64 {
        let mut usage = std::mem::MaybeUninit::<libc::rusage>::zeroed();
        assert_eq!(
            unsafe { libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr()) },
            0
        );
        unsafe { usage.assume_init().ru_maxrss }
    }
    let baseline = peak_rss();
    let mut engines = Vec::new();
    for _ in 0..8 {
        let mut e = engine();
        e.resize(TerminalSize {
            columns: 120,
            rows: 40,
            ..TerminalSize::default()
        })
        .unwrap();
        e.feed(
            "build: abcdefghijklmnopqrstuvwxyz 0123456789\r\n"
                .repeat(4000)
                .as_bytes(),
        );
        e.snapshot().unwrap();
        engines.push(e);
    }
    let mut elapsed = Vec::new();
    let mut cells = 0u64;
    for i in 0..800 {
        let e = &mut engines[i % 8];
        let start = Instant::now();
        e.feed(format!("\x1b[2;1Htick {i:08}").as_bytes());
        e.snapshot().unwrap();
        elapsed.push(start.elapsed().as_secs_f64() * 1000.);
        cells += u64::from(e.last_painted_cells);
    }
    elapsed.sort_by(f64::total_cmp);
    println!(
        concat!(
            "PROFILE 8 sessions: update median_ms={:.3} p95_ms={:.3}; ",
            "cells={}/{} full-screen baseline; peak_rss_before={} after={} bytes"
        ),
        elapsed[400],
        elapsed[760],
        cells,
        800 * 120 * 40,
        baseline,
        peak_rss()
    );
    let t = GhosttyTerminal::spawn(
        Uuid::new_v4(),
        Path::new("/tmp"),
        &HashMap::new(),
        Some((
            "/bin/sh",
            &[
                "-c",
                "printf 'READY\\n'; while read value; do printf 'ACK-%s\\n' \"$value\"; done",
            ],
        )),
    )
    .unwrap();
    wait_for(&t, "READY");
    let mut latency = Vec::new();
    for i in 0..30 {
        let token = format!("ACK-{i:04}");
        let start = Instant::now();
        t.send_input(format!("{i:04}\n").into_bytes()).unwrap();
        loop {
            if t.recent_text(40).unwrap().contains(&token) {
                break;
            }
            assert!(start.elapsed() < Duration::from_secs(5));
            thread::sleep(Duration::from_micros(100));
        }
        latency.push(start.elapsed().as_secs_f64() * 1000.);
    }
    latency.sort_by(f64::total_cmp);
    println!(
        "PROFILE PTY roundtrip (100us observation polling): median_ms={:.3} p95_ms={:.3}",
        latency[15], latency[28]
    );
}

#[cfg(target_os = "macos")]
#[test]
fn child_exit_wakes_poll_independently_of_pty_output() {
    let mut child = std::process::Command::new("/bin/sh")
        .args(["-c", "read line; exit 7"])
        .stdin(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let watch = child_exit_notification(&child).unwrap();
    let mut event = libc::pollfd {
        fd: watch.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    assert_eq!(unsafe { libc::poll(&mut event, 1, 0) }, 0);
    drop(child.stdin.take());
    let ready = unsafe { libc::poll(&mut event, 1, 2000) };
    assert_eq!(child.wait().unwrap().code(), Some(7));
    assert_eq!(ready, 1);
    assert_ne!(event.revents & libc::POLLIN, 0);
}

#[test]
fn shutdown_reaps_child() {
    let t = GhosttyTerminal::spawn(
        Uuid::new_v4(),
        Path::new("/tmp"),
        &HashMap::new(),
        Some((
            "/bin/sh",
            &[
                "-c",
                "trap '' HUP; printf 'READY\\n'; while :; do sleep 1; done",
            ],
        )),
    )
    .unwrap();
    wait_for(&t, "READY");
    t.shutdown();
    let until = Instant::now() + Duration::from_secs(5);
    while t.alive.load(Ordering::Acquire) {
        assert!(Instant::now() < until, "child not reaped");
        thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        unsafe { libc::waitpid(t.pid as i32, std::ptr::null_mut(), libc::WNOHANG) },
        -1
    );
}

#[test]
fn real_pty_preserves_a_codex_viewer_hyperlink_and_picture_in_one_frame() {
    use crate::infrastructure::chat::visualize::{ArtifactTarget, home};
    let id = "019b5750-7c72-7777-8050-07645fda4e5b";
    let uri = format!(
        "file://{}/visualization-viewers/{id}/{id}/.codex-viewers/demo.html",
        home().unwrap().display()
    )
    .replace(' ', "%20");
    let script = r#"
        printf '\033]8;;%s\033\\Open visualization\033]8;;\033\\\n' "$TEST_LINK"
        printf '\033_Ga=T,C=1,q=2,i=5,c=2,r=1,s=1,v=1,f=24;/wAA\033\\\nREADY\n'
        read -r reply
    "#;
    let t = GhosttyTerminal::spawn(
        Uuid::new_v4(),
        Path::new("/tmp"),
        &HashMap::from([("TEST_LINK".into(), uri.clone())]),
        Some(("/bin/sh", &["-c", script])),
    )
    .unwrap();
    wait_for(&t, "READY");
    let frame = t.snapshot();
    let link = t.hyperlink_at(TerminalPoint::default()).unwrap();
    assert_eq!(link, uri);
    let target = ArtifactTarget::link(&link).expect("Codex link survived VT decoding");
    assert_eq!(target.thread.unwrap().to_string(), id);
    assert_eq!(target.visual.title, "Demo");
    assert_eq!(
        target.visual.source,
        crate::domain::chat::visualize::Source::File("demo.html".into())
    );
    assert_eq!(frame.images.len(), 1);
    assert_eq!(frame.images[0].bitmap.pixels, [0, 0, 255, 255]);
    t.shutdown();
}

#[test]
fn kitty_probe_and_direct_rgb_placement_survive_redraw_then_delete() {
    let mut e = engine();
    e.feed(b"\x1b_Gi=31,s=1,v=1,a=q,t=d,f=24;AAAA\x1b\\");
    let reply = String::from_utf8(e.callbacks.replies.drain(..).collect()).unwrap();
    assert!(reply.contains("i=31;OK"), "Kitty probe response {reply:?}");
    assert!(e.snapshot().unwrap().images.is_empty());
    e.feed(b"\x1b[3;4H\x1b_Ga=T,i=42,C=1,s=2,v=1,c=4,r=2,f=24;/wAAAP8A\x1b\\");
    let view = e.snapshot().unwrap();
    assert_eq!(view.images.len(), 1);
    let image = &view.images[0];
    assert_eq!((image.row, image.column), (2, 3));
    assert_eq!(image.source, [0, 0, 2, 1]);
    assert_eq!(image.size, [32, 36]);
    assert_eq!(image.bitmap.pixels, [0, 0, 255, 255, 0, 255, 0, 255]);
    e.feed(b"test");
    assert!(Arc::ptr_eq(
        &image.bitmap,
        &e.snapshot().unwrap().images[0].bitmap
    ));
    e.feed(b"\x1b_Ga=d,d=I,i=42\x1b\\");
    assert!(e.snapshot().unwrap().images.is_empty());
}

#[test]
fn kitty_direct_png_with_alpha_and_fragmented_input() {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(2, 2, image::Rgba([12, 34, 56, 78]))
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap();
    let mut e = engine();
    let seq = format!(
        "\x1b_Ga=T,i=17,f=100,t=d,c=2,r=2;{}\x1b\\",
        STANDARD.encode(bytes.get_ref())
    );
    for chunk in seq.as_bytes().chunks(5) {
        e.feed(chunk);
    }
    let snapshot = e.snapshot().unwrap();
    assert_eq!(snapshot.images.len(), 1);
    assert_eq!(snapshot.images[0].bitmap.pixels, [56, 34, 12, 78].repeat(4));
    e.feed(b"\x1b[?1049h");
    assert!(e.snapshot().unwrap().images.is_empty());
    e.feed(b"\x1b[?1049l");
    assert_eq!(e.snapshot().unwrap().images.len(), 1);
}

#[test]
fn kitty_virtual_placements_follow_unicode_placeholder_cells() {
    let mut e = engine();
    e.feed(b"\x1b_Ga=t,i=1,t=d,f=24,s=2,v=1;/wAAAP8A\x1b\\");
    e.feed(b"\x1b_Ga=p,U=1,i=1,c=2,r=1\x1b\\");
    assert!(e.snapshot().unwrap().images.is_empty());
    e.feed(
        "\x1b[2;5H\x1b[38;5;1m\u{10eeee}\u{0305}\u{0305}\u{10eeee}\u{0305}\u{030d}\x1b[39m"
            .as_bytes(),
    );
    let s = e.snapshot().unwrap();
    assert_eq!(s.images.len(), 1);
    let image = &s.images[0];
    assert_eq!((image.row, image.column, image.layer), (1, 4, 1));
    assert_eq!(image.bitmap.pixels, [0, 0, 255, 255, 0, 255, 0, 255]);
    e.feed(b"\x1b[2J");
    assert!(e.snapshot().unwrap().images.is_empty());
}

#[test]
fn kitty_direct_images_can_be_replaced_cropped_and_ordered() {
    let mut e = engine();
    e.feed(b"\x1b_Ga=T,C=1,f=24,i=42,s=2,v=1,z=5,x=1,w=1,h=1;/wAAAP8A\x1b\\");
    let previous = e.snapshot().unwrap();
    assert_eq!(previous.images[0].source, [1, 0, 1, 1]);
    e.feed(b"\x1b_Ga=T,C=1,f=24,i=43,s=1,v=1,z=-1;AP8A\x1b\\");
    let layered = e.snapshot().unwrap();
    assert_eq!(layered.images.len(), 2);
    assert_eq!((layered.images[0].layer, layered.images[1].layer), (1, 2));
    e.feed(b"\x1b_Ga=T,C=1,f=24,i=42,s=2,v=1,z=5;AAD/AAD/\x1b\\");
    let replaced = e.snapshot().unwrap();
    let latest = &replaced.images.last().unwrap().bitmap;
    assert_ne!(latest.generation, previous.images[0].bitmap.generation);
    assert_eq!(latest.pixels, [255, 0, 0, 255].repeat(2));
    assert!(Arc::ptr_eq(
        &layered.images[0].bitmap,
        &replaced.images[0].bitmap
    ));
}

#[test]
fn kitty_indirect_transfers_do_not_read_or_delete_local_files() {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    let mut e = engine();
    let path = std::env::temp_dir().join(format!("tty-graphics-protocol-{}", Uuid::new_v4()));
    std::fs::write(&path, [255, 128, 64]).unwrap();
    let name = STANDARD.encode(path.to_str().unwrap());
    for medium in ["f", "t", "s"] {
        e.feed(format!("\x1b_Ga=T,i=8,t={medium},s=1,v=1,f=24;{name}\x1b\\").as_bytes());
        assert!(e.snapshot().unwrap().images.is_empty());
        assert!(path.is_file());
        let replies = String::from_utf8_lossy(e.callbacks.replies.make_contiguous()).into_owned();
        assert!(!replies.contains(";OK"), "{replies}");
    }
    std::fs::remove_file(path).unwrap();
}
