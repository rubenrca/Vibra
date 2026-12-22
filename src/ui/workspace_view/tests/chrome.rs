//! Exercise the actual hit boxes and GPUI drag lifecycle, not only the domain operations.

use super::*;
use gpui::{Bounds, Modifiers, Pixels, Point, VisualTestContext, point, size};

fn bounds(cx: &mut VisualTestContext, selector: &'static str) -> Bounds<Pixels> {
    cx.debug_bounds(selector)
        .unwrap_or_else(|| panic!("missing {selector}"))
}

fn item(kind: &str, id: Uuid) -> &'static str {
    Box::leak(format!("{kind}-{id}").into_boxed_str())
}

fn start_drag(cx: &mut VisualTestContext, from: Point<Pixels>, to: Point<Pixels>) {
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(
        point(from.x + px(7.0), from.y),
        MouseButton::Left,
        Modifiers::none(),
    );
    cx.run_until_parked();
    assert!(
        cx.update(|_, cx| cx.has_active_drag()),
        "drag began at {from:?}"
    );
    cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
}

fn drop_at(cx: &mut VisualTestContext, point: Point<Pixels>) {
    cx.simulate_mouse_up(point, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    assert!(!cx.update(|_, cx| cx.has_active_drag()));
}

#[gpui::test]
fn top_controls_stay_anchored_through_sidebar_motion_and_tab_overflow(
    cx: &mut gpui::TestAppContext,
) {
    let (root, _, _, window) = open_recording_workspace(cx, "tab-anchors");
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    let last = window
        .update(&mut cx, |view, window, cx| {
            for _ in 0..10 {
                view.new_chat(window, cx);
            }
            view.snapshot.selected_tab().unwrap().id
        })
        .unwrap();
    let last = item("top-tab", last);
    for width in [900.0, 1400.0] {
        cx.simulate_resize(size(px(width), px(720.0)));
        let mut anchors = None;
        let mut footer_anchors = None;
        for (left, right) in [
            (1.0, 1.0),
            (0.45, 1.0),
            (0.0, 1.0),
            (0.0, 0.5),
            (0.0, 0.0),
            (1.0, 0.0),
            (1.0, 1.0),
        ] {
            window
                .update(&mut cx, |view, _, cx| {
                    view.settings.left_sidebar_visible = left > 0.0;
                    view.left_sidebar_progress = left;
                    view.settings.right_sidebar_visible = right > 0.0;
                    view.right_sidebar_progress = right;
                    cx.notify();
                })
                .unwrap();
            cx.run_until_parked();
            let footer = bounds(&mut cx, "workspace-footer");
            let folder = bounds(&mut cx, "footer-folder");
            let settings = bounds(&mut cx, "nav-settings");
            let awake = bounds(&mut cx, "status-keep-awake");
            let positions = [footer, folder, settings, awake];
            assert_eq!(*footer_anchors.get_or_insert(positions), positions);
            assert_eq!(footer.bottom(), px(720.0));
            assert_eq!(footer.size.width, px(width));
            for control in [folder, settings, awake] {
                assert_eq!(control.center().y, footer.center().y);
            }
            assert!(settings.right() < folder.left());
            if left == 1.0 {
                assert!(cx.debug_bounds("new-session-picker").is_none());
                let search = bounds(&mut cx, "global-search");
                let repository = bounds(&mut cx, "nav-Repository");
                let activity = bounds(&mut cx, "nav-Activity");
                let spaces = bounds(&mut cx, "spaces-heading");
                assert_eq!(repository.left(), search.left());
                assert_eq!(activity.left(), search.left());
                assert_eq!(search.bottom() + px(2.0), repository.top());
                assert_eq!(repository.bottom() + px(2.0), activity.top());
                assert!(activity.bottom() <= spaces.top());
            }
            assert!(awake.right() <= footer.right());
            let l = bounds(&mut cx, "toggle-left-sidebar");
            let r = bounds(&mut cx, "toggle-right-sidebar");
            let tabs = bounds(&mut cx, "top-tabs");
            let plus = bounds(&mut cx, "tab-bar-new-tab");
            let strip = bounds(&mut cx, "workspace-tab-strip");
            let center = bounds(&mut cx, "workspace-center");
            assert!(
                strip.left() >= center.left() - px(1.0),
                "{strip:?} starts before {center:?}"
            );
            assert!(
                strip.right() <= center.right() + px(1.0),
                "{strip:?} extends past {center:?}"
            );
            assert!(plus.right() <= center.right() + px(1.0));
            let selected = bounds(&mut cx, last);
            let back = bounds(&mut cx, "tabs-back");
            let forward = bounds(&mut cx, "tabs-forward");
            assert_eq!(*anchors.get_or_insert((l, r)), (l, r));
            assert!(l.left() >= px(76.0));
            assert_eq!(r.right(), px(width - 10.0));
            for control in [l, r, plus, back, forward, selected] {
                assert_eq!(control.center().y, px(TITLEBAR_HEIGHT / 2.0));
            }
            assert!(l.right() <= back.left() && back.right() <= tabs.left());
            assert!(tabs.right() <= forward.left() && forward.right() <= plus.left());
            assert!(plus.right() <= r.left());
            assert!(
                tabs.left() <= selected.left() && selected.right() <= tabs.right(),
                "the entire active tab must fit at {width}, {left}, {right}: {selected:?} in {tabs:?}"
            );
            if right == 1.0 {
                let modes = bounds(&mut cx, "inspector-modes");
                assert!(modes.top() >= px(TITLEBAR_HEIGHT));
                let files = bounds(&mut cx, "utility-mode-Files");
                let changes = bounds(&mut cx, "utility-mode-Changes");
                assert!(files.left() >= modes.left() && files.right() < changes.left());
                assert!(changes.right() <= modes.right());
            } else if right == 0.0 {
                let strip = bounds(&mut cx, "workspace-tab-strip");
                assert_eq!(strip.right() + px(8.0), r.left());
            }
        }
    }
    window
        .update(&mut cx, |_, window, _| window.remove_window())
        .unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn dragging_a_pane_to_the_top_bar_and_back_preserves_the_same_live_sessions(
    cx: &mut gpui::TestAppContext,
) {
    let (root, snapshot, _, window) = open_recording_workspace(cx, "pane-grip-to-tab");
    let pane = snapshot.selected_session().unwrap().id;
    let original = snapshot.selected_tab().unwrap().id;
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    cx.simulate_resize(size(px(1400.0), px(800.0)));
    cx.run_until_parked();
    let live = window
        .update(&mut cx, |view, _, _| view.terminals[&pane].entity_id())
        .unwrap();
    let from = bounds(&mut cx, item("pane-grip", pane)).center();
    let to = bounds(&mut cx, "tab-drop-end").center();
    start_drag(&mut cx, from, to);
    drop_at(&mut cx, to);
    let detached = window
        .update(&mut cx, |view, _, cx| {
            assert_eq!(view.visible_tab_order(cx).len(), 2);
            assert_eq!(view.terminals[&pane].entity_id(), live);
            assert!(view.reorder_drag.is_none());
            view.snapshot.selected_tab().unwrap().id
        })
        .unwrap();
    assert_ne!(detached, original);
    let from = bounds(&mut cx, item("top-tab", detached)).center();
    let to = bounds(&mut cx, item("top-tab", original)).center();
    start_drag(&mut cx, from, to);
    drop_at(&mut cx, to);
    window
        .update(&mut cx, |view, window, cx| {
            assert_eq!(view.visible_tab_order(cx).len(), 1);
            assert_eq!(view.snapshot.selected_tab().unwrap().id, original);
            assert_eq!(view.snapshot.selected_tab().unwrap().sessions.len(), 2);
            assert_eq!(view.terminals[&pane].entity_id(), live);
            assert!(view.reorder_drag.is_none());
            window.remove_window();
        })
        .unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn moving_a_tab_past_a_neighbor_and_cancelling_a_second_drag(cx: &mut gpui::TestAppContext) {
    use crate::domain::workspace::WorkspaceTabId::Terminal;
    let (root, snapshot, _, window) = open_recording_workspace(cx, "reorder-tabs");
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    cx.simulate_resize(size(px(1400.0), px(800.0)));
    let first = snapshot.selected_tab().unwrap().id;
    let (second, third) = window
        .update(&mut cx, |view, window, cx| {
            view.new_chat(window, cx);
            let second = view.snapshot.selected_tab().unwrap().id;
            view.open_terminal_tab_in_project(window, cx);
            let third = view.snapshot.selected_tab().unwrap().id;
            (second, third)
        })
        .unwrap();
    cx.run_until_parked();
    let target = bounds(&mut cx, item("top-tab", first));
    let from = bounds(&mut cx, item("top-tab", third)).center();
    let to = point(target.left() + px(8.0), target.center().y);
    start_drag(&mut cx, from, to);
    cx.simulate_keystrokes("escape");
    assert!(!cx.update(|_, cx| cx.has_active_drag()));
    drop_at(&mut cx, to);
    window
        .update(&mut cx, |view, _, cx| {
            assert_eq!(
                view.visible_tab_order(cx),
                [Terminal(first), Terminal(second), Terminal(third)]
            );
            assert!(view.reorder_drag.is_none() && view.tab_strip_drop.is_none());
        })
        .unwrap();
    let from = bounds(&mut cx, item("top-tab", third)).center();
    let to = bounds(&mut cx, "tab-drop-end").center();
    // Drag the first tab to the trailing drop area without affecting the sessions.
    let source = bounds(&mut cx, item("top-tab", first));
    assert!(from.x > source.left());
    start_drag(&mut cx, source.center(), to);
    drop_at(&mut cx, to);
    window
        .update(&mut cx, |view, window, cx| {
            assert_eq!(
                view.visible_tab_order(cx),
                [Terminal(second), Terminal(third), Terminal(first)]
            );
            assert!(view.reorder_drag.is_none() && view.tab_strip_drop.is_none());
            window.remove_window();
        })
        .unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn tabs_scroll_during_a_drag_without_dropping_on_a_clipped_tab(cx: &mut gpui::TestAppContext) {
    let (root, _, _, window) = open_recording_workspace(cx, "scroll-on-drag");
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    cx.simulate_resize(size(px(930.0), px(720.0)));
    let last = window
        .update(&mut cx, |view, window, cx| {
            for _ in 0..8 {
                view.new_chat(window, cx);
            }
            view.snapshot.selected_tab().unwrap().id
        })
        .unwrap();
    cx.run_until_parked();
    let offset = |cx: &mut VisualTestContext| {
        window
            .update(cx, |view, _, _| view.tab_scroll.handle.offset().x)
            .unwrap()
    };
    let end = offset(&mut cx);
    let from = bounds(&mut cx, item("top-tab", last)).center();
    let to = bounds(&mut cx, "tabs-back").center();
    assert!(end < px(0.0));
    start_drag(&mut cx, from, to);
    cx.executor().advance_clock(Duration::from_millis(320));
    cx.run_until_parked();
    assert!(offset(&mut cx) > end);
    drop_at(&mut cx, to);
    window
        .update(&mut cx, |view, window, cx| {
            assert_eq!(view.visible_tab_order(cx).len(), 9);
            assert!(view.tab_strip_drop.is_none());
            assert_eq!(view.snapshot.selected_tab().unwrap().id, last);
            window.remove_window();
        })
        .unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn only_folders_can_be_reordered_in_spaces(cx: &mut gpui::TestAppContext) {
    let (root, snapshot, _, window) = open_recording_workspace(cx, "folder-drag");
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    std::fs::create_dir_all(root.join("other")).unwrap();
    let first = snapshot.selected_project_id.unwrap();
    let second = window
        .update(&mut cx, |view, window, cx| {
            let second = view
                .snapshot
                .add_space(&root.join("other"), "Another folder".into());
            view.new_chat(window, cx);
            view.open_terminal_tab_in_project(window, cx);
            view.new_chat(window, cx);
            assert!(view.sidebar_agents(cx).is_empty());
            second
        })
        .unwrap();
    cx.run_until_parked();
    let a = bounds(&mut cx, item("space-row", first));
    let b = bounds(&mut cx, item("space-row", second));
    assert_eq!(a.bottom() + px(2.0), b.top());
    let to = point(a.center().x, a.top() + px(4.0));
    start_drag(&mut cx, b.center(), to);
    drop_at(&mut cx, to);
    window
        .update(&mut cx, |view, window, cx| {
            assert_eq!(view.visible_project_order(), [second, first]);
            assert_eq!(view.visible_tab_order(cx).len(), 3);
            assert_eq!(view.snapshot.selected_project_id, Some(second));
            assert!(view.reorder_drag.is_none());
            window.remove_window();
        })
        .unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn terminal_and_chat_shortcuts_ignore_the_plus_button_preference(cx: &mut gpui::TestAppContext) {
    let (root, _, _, window) = open_recording_workspace(cx, "session-keys");
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    cx.update(|_, cx| cx.bind_keys(crate::session_keys()));
    for mode in [
        crate::domain::chat::NewSessionMode::Chat,
        crate::domain::chat::NewSessionMode::Terminal,
    ] {
        window
            .update(&mut cx, |view, window, cx| {
                view.settings.new_session_mode = mode;
                view.focus_selected_terminal(window, cx);
            })
            .unwrap();
        for (key, chat) in [("cmd-t", false), ("shift-cmd-t", true), ("cmd-t", false)] {
            let old = window
                .update(&mut cx, |view, _, _| {
                    view.snapshot.selected_tab().unwrap().id
                })
                .unwrap();
            cx.simulate_keystrokes(key);
            cx.run_until_parked();
            window
                .update(&mut cx, |view, _, _| {
                    assert_ne!(old, view.snapshot.selected_tab().unwrap().id);
                    let session = view.snapshot.selected_session().unwrap();
                    assert_eq!(session.chat.is_some(), chat, "{key}, {mode:?}");
                    assert_eq!(view.terminals.contains_key(&session.id), !chat);
                    assert_eq!(view.chats.contains_key(&session.id), chat);
                })
                .unwrap();
        }
    }
    window.update(&mut cx, |_, w, _| w.remove_window()).unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn review_scopes_have_equal_stable_hitboxes_across_selection_and_widths(
    cx: &mut gpui::TestAppContext,
) {
    let (root, _, _, window) = open_recording_workspace(cx, "scope-stability");
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    cx.simulate_resize(size(px(1400.0), px(720.0)));
    let selectors = [
        "git-scope-LatestTurn",
        "git-scope-Worktree",
        "git-scope-Branch",
    ];
    for width in [280.0, 319.0, 416.0] {
        window
            .update(&mut cx, |view, _, cx| {
                view.settings.right_sidebar_visible = true;
                view.settings.right_sidebar_width = width;
                view.right_sidebar_progress = 1.0;
                view.set_right_sidebar_mode(RightSidebarMode::Diff, cx);
                cx.notify();
            })
            .unwrap();
        cx.run_until_parked();
        let targets = selectors.map(|id| bounds(&mut cx, id));
        let track = bounds(&mut cx, "git-scope-track");
        let expected = (track.size.width - px(32.0)) / 3.0;
        for b in targets {
            assert!(
                (b.size.width - expected).abs() <= px(1.0),
                "{b:?} in {track:?} at {width}"
            );
            assert!((b.size.width - targets[0].size.width).abs() <= px(1.0));
            assert_eq!(b.size.height, targets[0].size.height);
        }
        for index in [0, 2, 1, 2, 0, 1] {
            cx.simulate_click(targets[index].center(), Modifiers::none());
            cx.run_until_parked();
            assert_eq!(targets, selectors.map(|id| bounds(&mut cx, id)));
            if index == 2 {
                let base = bounds(&mut cx, "branch-base");
                let head = bounds(&mut cx, "branch-head");
                assert_eq!(base.top(), head.top());
                assert_eq!(base.bottom(), head.bottom());
                assert!(base.right() < head.left());
                assert!((base.size.width - head.size.width).abs() <= px(1.0));
                assert!(base.left() >= track.left() && head.right() <= track.right());
                for _ in 0..2 {
                    cx.simulate_click(head.center(), Modifiers::none());
                    cx.run_until_parked();
                    assert_eq!(base, bounds(&mut cx, "branch-base"));
                    assert_eq!(head, bounds(&mut cx, "branch-head"));
                    assert_eq!(targets, selectors.map(|id| bounds(&mut cx, id)));
                }
            }
            window
                .update(&mut cx, |view, _, cx| {
                    assert_eq!(view.diff_view.read(cx).scope_for_test(), selectors[index]);
                })
                .unwrap();
        }
    }
    window.update(&mut cx, |_, w, _| w.remove_window()).unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn dragging_files_targets_the_right_pane_and_does_not_open_or_send(cx: &mut gpui::TestAppContext) {
    let (root, _, inputs, window) = open_recording_workspace(cx, "drop-files");
    let name = "team's plan $(demo).md";
    let path = root.join(name);
    std::fs::write(&path, "A reference, not a message.").unwrap();
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    cx.simulate_resize(size(px(1580.0), px(810.0)));
    let (chat, terminal) = window
        .update(&mut cx, |view, window, cx| {
            view.new_chat(window, cx);
            let id = view.snapshot.selected_session().unwrap().id;
            assert!(view.append_chat_draft(id, "Explain", cx));
            view.split_pane_for(id, PaneSplitDirection::Right, window, cx);
            view.settings.right_sidebar_visible = true;
            view.right_sidebar_progress = 1.0;
            view.set_right_sidebar_mode(RightSidebarMode::Files, cx);
            (id, view.snapshot.selected_session().unwrap().id)
        })
        .unwrap();
    cx.run_until_parked();
    let explorer_path = window
        .update(&mut cx, |view, _, _| {
            view.explorer
                .rows
                .iter()
                .find(|r| r.entry.name == name)
                .unwrap()
                .entry
                .path
                .clone()
        })
        .unwrap();
    let selector: &'static str =
        Box::leak(format!("file-row-{}", explorer_path.display()).into_boxed_str());
    let from = bounds(&mut cx, selector).center();
    let to = bounds(&mut cx, item("pane", chat)).center();
    let count = inputs.lock().unwrap().len();
    start_drag(&mut cx, from, to);
    drop_at(&mut cx, to);
    window
        .update(&mut cx, |view, _, cx| {
            assert_eq!(view.snapshot.selected_session().unwrap().id, chat);
            let composer = &view.chats[&chat].composer;
            assert_eq!(composer.read(cx).text(), format!("Explain @\"{name}\" "));
            assert!(!view.chats[&chat].running());
            assert!(!view.diff_view.read(cx).review_expanded());
            assert!(view.explorer.selected.is_none());
        })
        .unwrap();
    assert_eq!(inputs.lock().unwrap().len(), count);
    cx.simulate_keystrokes("cmd-z");
    cx.run_until_parked();
    window
        .update(&mut cx, |view, _, cx| {
            assert_eq!(view.chats[&chat].composer.read(cx).text(), "Explain");
        })
        .unwrap();
    let from = bounds(&mut cx, selector).center();
    let to = bounds(&mut cx, item("pane", terminal)).center();
    start_drag(&mut cx, from, to);
    drop_at(&mut cx, to);
    {
        let recorded = inputs.lock().unwrap();
        let (id, bytes) = recorded.last().unwrap();
        assert_eq!(id, &terminal);
        let text = std::str::from_utf8(bytes).unwrap();
        assert!(
            text.starts_with('\'') && text.ends_with("team'\\''s plan $(demo).md' "),
            "{text:?}"
        );
        assert!(!text.contains(['\r', '\n']));
    }
    window
        .update(&mut cx, |view, window, cx| {
            assert_eq!(view.snapshot.selected_session().unwrap().id, terminal);
            view.drop_paths_in_pane(terminal, &[root.join("first\nsecond")], window, cx);
            assert!(view.explorer.error.is_some());
            window.remove_window();
        })
        .unwrap();
    cx.run_until_parked();
    assert_eq!(inputs.lock().unwrap().len(), count + 1);
    assert!(path.is_file());
    std::fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn chat_permissions_stay_readable_when_a_long_model_name_shares_a_split(
    cx: &mut gpui::TestAppContext,
) {
    let (root, _, _, window) = open_recording_workspace(cx, "chat-split-width");
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    cx.simulate_resize(size(px(900.), px(580.)));
    let id = window
        .update(&mut cx, |view, window, cx| {
            view.settings.left_sidebar_visible = true;
            view.settings.left_sidebar_width = 338.;
            view.settings.right_sidebar_visible = true;
            view.settings.right_sidebar_width = 416.;
            view.left_sidebar_progress = 1.;
            view.right_sidebar_progress = 1.;
            view.new_chat(window, cx);
            let id = view.snapshot.selected_session().unwrap().id;
            view.snapshot.chat_mut(id).unwrap().model = Some("model-name-".repeat(8));
            cx.notify();
            id
        })
        .unwrap();
    let pane = item("chat-view", id);
    let access = item("chat-access", id);
    let agent = item("chat-agent", id);
    let send = item("chat-send", id);
    for (width, split) in [(900., false), (900., true), (1640., true), (900., true)] {
        if split {
            window
                .update(&mut cx, |view, window, cx| {
                    if view.snapshot.selected_tab().unwrap().sessions.len() == 1 {
                        view.split_pane_for(id, PaneSplitDirection::Right, window, cx);
                    }
                })
                .unwrap();
        }
        cx.simulate_resize(size(px(width), px(580.)));
        cx.run_until_parked();
        let [pane, permissions, model, submit] =
            [pane, access, agent, send].map(|selector| bounds(&mut cx, selector));
        assert!(permissions.size.width > px(94.), "{permissions:?}");
        assert!(model.right() <= submit.left() && submit.right() < pane.right());
        assert!(model.left() > pane.left() && permissions.left() > pane.left());
        if pane.size.width < px(340.) {
            assert!(permissions.bottom() < model.top());
        } else {
            assert!(permissions.right() <= model.left());
            assert_eq!(permissions.top(), model.top());
        }
    }
    window
        .update(&mut cx, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
    std::fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn empty_space_session_rows_follow_the_picker_and_never_start_the_game(
    cx: &mut gpui::TestAppContext,
) {
    use crate::domain::chat::NewSessionMode;
    use crate::ui::retro::snake::SnakePhase;

    let (root, _, _, window) = open_recording_workspace(cx, "empty-session-rows");
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    for (width, preferred) in [
        (900., NewSessionMode::Terminal),
        (1440., NewSessionMode::Chat),
    ] {
        cx.simulate_resize(size(px(width), px(580.)));
        for open_chat in [false, true] {
            window
                .update(&mut cx, |view, window, cx| {
                    view.settings.new_session_mode = preferred;
                    let tab = view.snapshot.selected_tab().unwrap().id;
                    view.close_tab(tab, window, cx);
                    assert!(view.arcade_shown(cx));
                })
                .unwrap();
            cx.run_until_parked();
            let chat = bounds(&mut cx, "empty-project-new-chat");
            let terminal = bounds(&mut cx, "empty-project-new-tab");
            assert_eq!(chat.left(), terminal.left());
            assert_eq!(chat.size, terminal.size);
            assert!(chat.size.width >= px(186.0));
            let (first, second) = if preferred == NewSessionMode::Chat {
                (chat, terminal)
            } else {
                (terminal, chat)
            };
            assert!(first.bottom() < second.top());
            let target = if open_chat { chat } else { terminal };
            cx.simulate_click(target.center(), Modifiers::none());
            cx.run_until_parked();
            window
                .update(&mut cx, |view, _, cx| {
                    assert_eq!(view.arcade.snake.phase(), SnakePhase::Title);
                    assert!(!view.arcade_shown(cx));
                    assert_eq!(
                        view.snapshot.selected_session().unwrap().chat.is_some(),
                        open_chat
                    );
                })
                .unwrap();
        }
    }
    window.update(&mut cx, |_, w, _| w.remove_window()).unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn empty_agents_can_resize_before_and_after_a_session_and_keep_their_height(
    cx: &mut gpui::TestAppContext,
) {
    let (root, snapshot, _, window) = open_recording_workspace(cx, "empty-agents-resize");
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    cx.simulate_resize(size(px(1230.), px(840.)));
    cx.run_until_parked();
    let session_id = snapshot.selected_session().unwrap().id;
    let handle = bounds(&mut cx, "agents-resize-handle");
    let heading = bounds(&mut cx, "agents-heading");
    let footer = bounds(&mut cx, "workspace-footer");
    let original = window
        .update(&mut cx, |view, _, cx| {
            assert!(view.sidebar_agents(cx).is_empty());
            view.settings.agents_panel_height
        })
        .unwrap();

    // Start near the bottom of the label. The divider should follow the
    // displacement of the mouse, without jumping to the pointer.
    let from = point(heading.center().x, heading.bottom() - px(5.));
    let to = point(from.x, from.y - px(172.));
    start_drag(&mut cx, from, to);
    drop_at(&mut cx, to);
    let raised = bounds(&mut cx, "agents-resize-handle");
    assert_eq!(raised.top(), handle.top() - px(172.));
    for running in [true, false] {
        window
            .update(&mut cx, |view, _, cx| {
                view.handle_terminal_view_event(
                    &TerminalViewEvent::AgentPresenceChanged {
                        session_id,
                        presence: running.then(|| TerminalAgentPresence {
                            kind: "Codex".into(),
                            kind_source: TerminalAgentKindSource::Process,
                            state: AgentRuntimeState::Working,
                            state_source: TerminalAgentStateSource::Heuristic,
                            attention: None,
                            process_id: Some(7),
                        }),
                    },
                    cx,
                );
                assert_eq!(!view.sidebar_agents(cx).is_empty(), running);
                assert_eq!(view.settings.agents_panel_height, original + 172.);
                assert!(!view.sidebar_resize_dirty);
            })
            .unwrap();
        cx.run_until_parked();
        assert_eq!(bounds(&mut cx, "agents-resize-handle"), raised);
        assert_eq!(bounds(&mut cx, "workspace-footer"), footer);
    }

    // After the last agent exits, drag the line itself back down.
    let from = bounds(&mut cx, "agents-divider").center();
    let to = point(from.x, from.y + px(68.));
    start_drag(&mut cx, from, to);
    drop_at(&mut cx, to);
    assert_eq!(
        bounds(&mut cx, "agents-resize-handle").top(),
        raised.top() + px(68.)
    );
    window
        .update(&mut cx, |view, window, _| {
            assert!(view.reorder_drag.is_none());
            assert!(!view.sidebar_resize_dirty);
            window.remove_window();
        })
        .unwrap();
    cx.run_until_parked();
    let saved = SettingsRepository::at(root.join("settings.json"))
        .load()
        .unwrap();
    assert_eq!(saved.agents_panel_height, original + 104.);
    std::fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn a_tall_empty_agents_panel_leaves_space_for_folders_and_recovers_on_expand(
    cx: &mut gpui::TestAppContext,
) {
    use crate::infrastructure::settings::MIN_AGENTS_PANEL_HEIGHT;
    let (root, _, _, window) = open_recording_workspace(cx, "agents-limits");
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    let large = size(px(1200.), px(970.));
    cx.simulate_resize(large);
    cx.run_until_parked();
    let line = bounds(&mut cx, "agents-divider");
    let from = point(line.center().x, line.top() - px(2.));
    let to = point(from.x, from.y - px(410.));
    start_drag(&mut cx, from, to);
    drop_at(&mut cx, to);
    let tall = bounds(&mut cx, "agents-panel");
    assert_eq!(line.top() - px(410.), tall.top());
    cx.simulate_resize(size(px(900.), px(580.)));
    cx.run_until_parked();
    let folders = bounds(&mut cx, "global-project-list");
    let shorter = bounds(&mut cx, "agents-panel");
    assert!(folders.size.height >= px(96.));
    assert!(shorter.size.height < tall.size.height);
    assert_eq!(folders.bottom(), shorter.top());
    assert!(shorter.bottom() <= bounds(&mut cx, "workspace-footer").top());
    cx.simulate_resize(large);
    cx.run_until_parked();
    assert_eq!(bounds(&mut cx, "agents-panel"), tall);

    let from = bounds(&mut cx, "agents-heading").center();
    let to = point(from.x, px(949.));
    start_drag(&mut cx, from, to);
    drop_at(&mut cx, to);
    assert_eq!(
        bounds(&mut cx, "agents-panel").size.height,
        px(MIN_AGENTS_PANEL_HEIGHT)
    );
    let from = bounds(&mut cx, "agents-divider").center();
    let to = point(from.x, px(65.));
    start_drag(&mut cx, from, to);
    drop_at(&mut cx, to);
    assert_eq!(bounds(&mut cx, "global-project-list").size.height, px(96.));
    window.update(&mut cx, |_, w, _| w.remove_window()).unwrap();
    cx.run_until_parked();
    std::fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn artifact_tab_tear_off_merge_and_session_end_preserve_real_terminals(
    cx: &mut gpui::TestAppContext,
) {
    let (root, snapshot, inputs, window) = open_recording_workspace(cx, "artifact-tab");
    let owner = snapshot.selected_session().unwrap().id;
    let original = snapshot.selected_tab().unwrap().id;
    let path = root.join("chart.html");
    std::fs::write(&path, "<p>Q4</p>").unwrap();
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    cx.simulate_resize(size(px(1480.), px(820.)));
    let (term, memory) = window
        .update(&mut cx, |view, _, cx| {
            let term = view.terminals[&owner].clone();
            let memory = term.update(cx, |term, cx| term.mock_codex_artifact(path, cx));
            (term, memory)
        })
        .unwrap();
    cx.run_until_parked();
    let current_tab = |cx: &mut VisualTestContext| {
        assert_eq!(cx.windows().len(), 1);
        window
            .update(cx, |view, _, _| {
                let tab = view.snapshot.selected_tab().unwrap();
                assert_eq!(tab.sessions.len(), 1);
                assert_eq!(tab.sessions[0].artifact_owner, Some(owner));
                assert_eq!(view.terminals.len(), 2);
                assert_eq!(view.terminals[&owner], term);
                (tab.id, tab.sessions[0].id)
            })
            .unwrap()
    };
    let attach = |cx: &mut VisualTestContext| {
        let mut other = crate::ui::visualization::artifact_window(cx);
        let button = bounds(&mut other, "artifact-dock");
        other.simulate_click(button.center(), Modifiers::none());
        cx.run_until_parked();
        current_tab(cx)
    };
    let before = memory.player_id();
    let (tab, first) = current_tab(&mut cx);
    window
        .update(&mut cx, |view, _, cx| {
            view.begin_rename_prompt(RenamePromptKind::Pane { session_id: first }, cx);
            view.rename_prompt.as_mut().unwrap().value = "Quarterly results".into();
            view.confirm_rename_prompt(cx);
        })
        .unwrap();
    cx.run_until_parked();
    assert_eq!(
        memory.player_id(),
        before,
        "renaming the new tab must preserve the live player"
    );
    // Return to Codex and back, then switch to source and back. Generic
    // interactive documents have no obligation to serialize their JS state.
    for selector in [
        item("top-tab", original),
        item("top-tab", tab),
        "artifact-code",
        "artifact-preview",
    ] {
        let position = bounds(&mut cx, selector).center();
        cx.simulate_click(position, Modifiers::none());
        cx.run_until_parked();
        assert_eq!(
            memory.player_id(),
            before,
            "lost live document at {selector}"
        );
    }
    let outside = point(px(1520.), px(230.));
    let from = bounds(&mut cx, item("top-tab", tab)).center();
    start_drag(&mut cx, from, outside);
    drop_at(&mut cx, outside);
    assert_eq!(cx.windows().len(), 2);
    assert_eq!(memory.player_id(), before);
    let (tab, artifact) = attach(&mut cx);
    window
        .update(&mut cx, |view, _, cx| {
            assert_eq!(
                view.pane_identity_by_id(artifact, cx).unwrap().title,
                "Quarterly results"
            );
        })
        .unwrap();
    let from = bounds(&mut cx, item("top-tab", tab)).center();
    let to = bounds(&mut cx, item("top-tab", original)).center();
    start_drag(&mut cx, from, to);
    drop_at(&mut cx, to);
    window
        .update(&mut cx, |view, window, cx| {
            assert_eq!(view.snapshot.selected_tab().unwrap().sessions.len(), 3);
            assert_eq!(view.snapshot.for_storage().as_ref(), &snapshot);
            view.select_terminal(owner, window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    assert_eq!(
        memory.player_id(),
        before,
        "preserve the preview across a merge"
    );
    cx.update(|_, cx| memory.simulate_pointer_down(cx));
    cx.run_until_parked();
    window
        .update(&mut cx, |view, window, _| {
            assert_eq!(view.snapshot.selected_session().unwrap().id, artifact);
            assert!(view.artifact_panes[&artifact].focus.is_focused(window));
        })
        .unwrap();
    // Dragging the entire group outside cannot split it by accident.
    let from = bounds(&mut cx, item("top-tab", original)).center();
    start_drag(&mut cx, from, outside);
    drop_at(&mut cx, outside);
    assert_eq!(cx.windows().len(), 1);
    let grip = bounds(&mut cx, item("pane-grip", artifact)).center();
    start_drag(&mut cx, grip, outside);
    drop_at(&mut cx, outside);
    assert_eq!(cx.windows().len(), 2);
    window
        .update(&mut cx, |view, _, _| {
            assert_eq!(view.snapshot.selected_tab().unwrap().sessions.len(), 2);
            assert!(view.artifact_panes.is_empty());
        })
        .unwrap();
    attach(&mut cx);
    term.update(&mut cx, |terminal, cx| {
        terminal.set_codex_result(None, None, cx)
    });
    cx.run_until_parked();
    window
        .update(&mut cx, |view, window, _| {
            assert_eq!(view.snapshot.selected_session().unwrap().id, owner);
            assert_eq!(view.terminals[&owner], term);
            assert_eq!(view.terminals.len(), 2);
            assert!(view.artifact_panes.is_empty());
            window.remove_window();
        })
        .unwrap();
    assert!(inputs.lock().unwrap().is_empty());
    std::fs::remove_dir_all(root).unwrap();
}
