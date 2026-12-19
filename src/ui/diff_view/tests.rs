use super::*;
use crate::ui::diff_rows::CommentSide;
use gpui::{ListOffset, ScrollWheelEvent, point};

impl DiffView {
    pub(crate) fn draft_for_test(&mut self, body: &str) {
        self.notes.draft = Some(CommentDraft {
            anchor: CommentAnchor {
                path: "file.rs".into(),
                side: CommentSide::New,
                line: 1,
            },
            excerpt: "line".into(),
            body: body.into(),
            restore: None,
        });
    }
}

#[gpui::test]
fn review_word_deletion_preserves_unicode_character_boundaries(cx: &mut gpui::TestAppContext) {
    use crate::infrastructure::git::GitCliPort;
    let (view, cx) = cx.add_window_view(|_, cx| {
        DiffView::new(
            PathBuf::from("/tmp/vibra-unicode-review"),
            Arc::new(GitCliPort::default()),
            cx,
        )
    });
    view.update_in(cx, |view, window, cx| {
        view.open_draft(
            CommentAnchor {
                path: "main.rs".into(),
                side: CommentSide::New,
                line: 1,
            },
            "fn main() {}".into(),
            window,
            cx,
        );
        view.notes.draft.as_mut().unwrap().body = "first\u{2003}último".into();
        view.on_key_down(
            &gpui::KeyDownEvent {
                keystroke: gpui::Keystroke::parse("alt-backspace").unwrap(),
                is_held: false,
            },
            window,
            cx,
        );
        assert_eq!(view.notes.draft.as_ref().unwrap().body, "first\u{2003}");
    });
}

#[gpui::test]
fn file_preview_loads_without_git_and_late_files_cannot_replace_the_latest_choice(
    cx: &mut gpui::TestAppContext,
) {
    use crate::infrastructure::files::LocalFileSystemPort;
    use crate::infrastructure::git::GitCliPort;
    let root = std::env::temp_dir().join(format!("vibra-preview-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&root).unwrap();
    let first = root.join("first.md");
    let second = root.join("second.rs");
    std::fs::write(&first, "# Primero\n").unwrap();
    std::fs::write(&second, "fn main() {}\n").unwrap();
    let (view, cx) = cx
        .add_window_view(|_, cx| DiffView::new(root.clone(), Arc::new(GitCliPort::default()), cx));
    view.update(cx, |view, cx| {
        view.open_file_preview(first, Arc::new(LocalFileSystemPort), cx);
        view.open_file_preview(second.clone(), Arc::new(LocalFileSystemPort), cx);
        assert!(view.review_expanded());
        assert_eq!(view.review_title(), "second.rs");
        assert_eq!(view.review_icon(), "file-icons/file.svg");
    });
    cx.run_until_parked();
    view.update(cx, |view, cx| {
        assert_eq!(view.preview_path(), Some(second.as_path()));
        assert_eq!(
            view.file_preview.as_ref().unwrap().1.read(cx).text(),
            Some("fn main() {}\n")
        );
        assert!(
            view.snapshot.is_none(),
            "the viewer does not require a repository"
        );
        view.snapshot = Some(GitRepositorySnapshot {
            root: root.clone(),
            summary: None,
            changes: vec![GitFileChange {
                index_version: None,
                path: "second.rs".into(),
                old_path: None,
                status: GitFileStatus::Modified,
                staged: false,
                unstaged: true,
                untracked: false,
                additions: Some(1),
                deletions: Some(0),
            }],
            additions: 1,
            deletions: 0,
        });
        assert!(view.select_path_if_changed("second.rs", cx));
        assert!(
            view.preview_path().is_none(),
            "opening Changes restores the diff view"
        );
        view.open_file_preview(second.clone(), Arc::new(LocalFileSystemPort), cx);
        view.set_root(root.join("another-project"), cx);
    });
    cx.run_until_parked();
    view.update(cx, |view, _| {
        assert!(view.preview_path().is_none());
        assert!(!view.review_expanded());
    });
    std::fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn late_review_delivery_does_not_unlock_another_projects_pending_review(
    cx: &mut gpui::TestAppContext,
) {
    use crate::infrastructure::git::GitCliPort;
    let (view, cx) = cx.add_window_view(|_, cx| {
        DiffView::new(
            PathBuf::from("/tmp/vibra-review-a"),
            Arc::new(GitCliPort::default()),
            cx,
        )
    });
    let comment = |id| ReviewComment {
        id,
        anchor: CommentAnchor {
            path: "main.rs".into(),
            side: CommentSide::New,
            line: 1,
        },
        excerpt: "fn main() {}".into(),
        body: "Please review this.".into(),
    };
    view.update(cx, |view, cx| {
        view.notes.comments.push(comment(1));
        view.send_review(cx);
        let previous_delivery = view.review_delivery.as_ref().unwrap().id;
        view.set_root(PathBuf::from("/tmp/vibra-review-b"), cx);
        view.notes.comments.push(comment(2));
        view.send_review(cx);
        view.resolve_review_delivery(previous_delivery, true, cx);
        view.resolve_review_delivery(previous_delivery, false, cx);
        assert!(
            view.review_delivery.is_some(),
            "a late result must not permit sending the new review twice"
        );
        assert_eq!(view.notes.comments.len(), 1);
        let rejected_delivery = view.review_delivery.as_ref().unwrap().id;
        view.resolve_review_delivery(rejected_delivery, false, cx);
        assert!(view.review_delivery.is_none());
        assert_eq!(
            view.notes.comments.len(),
            1,
            "rejected sends retain their comments"
        );
        view.send_review(cx);
        let retried_delivery = view.review_delivery.as_ref().unwrap().id;
        view.resolve_review_delivery(rejected_delivery, true, cx);
        assert!(
            view.review_delivery.is_some(),
            "a retry of the same comments gets a new identity"
        );
        view.notes.comments.push(comment(3));
        view.resolve_review_delivery(retried_delivery, true, cx);
        assert!(view.review_delivery.is_none());
        assert_eq!(
            view.notes
                .comments
                .iter()
                .map(|comment| comment.id)
                .collect::<Vec<_>>(),
            [3]
        );
    });
}

#[gpui::test]
fn changing_repository_clears_old_snapshot_before_refresh(cx: &mut gpui::TestAppContext) {
    use crate::infrastructure::git::GitCliPort;

    let old_root = PathBuf::from("/tmp/vibra-old-project");
    let new_root = PathBuf::from("/tmp/vibra-new-project");
    let change = GitFileChange {
        index_version: None,
        path: "src/main.rs".into(),
        old_path: None,
        status: GitFileStatus::Modified,
        staged: false,
        unstaged: true,
        untracked: false,
        additions: Some(1),
        deletions: Some(0),
    };
    let (view, cx) = cx.add_window_view(|_, cx| {
        let mut view = DiffView::new(old_root.clone(), Arc::new(GitCliPort::default()), cx);
        view.snapshot = Some(GitRepositorySnapshot {
            root: old_root.clone(),
            summary: None,
            changes: vec![change],
            additions: 1,
            deletions: 0,
        });
        let (root, index) = view.status_index();
        assert_eq!(root, Some(old_root));
        assert_eq!(index.get("src", true), Some(GitFileStatus::Modified));
        assert!(Arc::ptr_eq(&index, &view.status_index().1));
        view
    });

    view.update(cx, |view, cx| {
        view.set_root(new_root.clone(), cx);
        assert_eq!(view.context_root, new_root);
        assert!(view.snapshot.is_none());
        let (root, index) = view.status_index();
        assert!(root.is_none());
        assert!(index.get("src/main.rs", false).is_none());
        assert!(!view.select_path_if_changed("src/main.rs", cx));
    });
}

#[gpui::test]
fn reconcile_keeps_cached_and_pending_sources_only_while_current(cx: &mut gpui::TestAppContext) {
    use crate::infrastructure::git::GitCliPort;
    let root = committed_repository();
    std::fs::write(root.join("notes.txt"), "changed\n").unwrap();
    std::fs::write(root.join("new.txt"), "pending\n").unwrap();
    let port = Arc::new(GitCliPort::default());
    let mut snapshot = port.snapshot(&root).unwrap().unwrap();
    let view = cx.new(|cx| DiffView::new(root.clone(), port.clone(), cx));
    view.update(cx, |view, cx| {
        view.apply_snapshot(snapshot.clone(), cx);
        for change in &snapshot.changes {
            let source = DiffSource::new(&snapshot, change, None, None);
            if change.untracked {
                view.pending_loads.insert(
                    change.path.clone(),
                    PendingDiffLoad {
                        request_id: 1,
                        source,
                    },
                );
            } else {
                let diff = port.diff(&root, change).unwrap();
                let document = Arc::new(DiffDocument::prepare(diff));
                view.documents
                    .insert(change.path.clone(), CachedDiffDocument { source, document });
            }
        }
        // A collapsed file may still have a valid prepared document.
        view.apply_snapshot(snapshot.clone(), cx);
        assert!(view.documents.contains_key("notes.txt"));
        assert!(view.pending_loads.contains_key("new.txt"));

        // An identical summary does not guarantee identical worktree bytes.
        std::fs::write(root.join("notes.txt"), "other content\n").unwrap();
        view.apply_snapshot(snapshot.clone(), cx);
        assert!(view.documents.is_empty());
        assert!(view.pending_loads.contains_key("new.txt"));

        snapshot.changes.clear();
        view.apply_snapshot(snapshot, cx);
        assert!(view.pending_loads.is_empty());
    });
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn diff_source_tracks_worktree_file_changes() {
    let root = std::env::temp_dir().join(format!(
        "vibra-diff-source-{}",
        uuid::Uuid::new_v4().simple()
    ));
    std::fs::create_dir(&root).expect("create test repository directory");
    std::fs::write(root.join("main.rs"), "fn main() {}\n").expect("write first contents");

    let change = GitFileChange {
        index_version: None,
        path: "main.rs".into(),
        old_path: None,
        status: GitFileStatus::Modified,
        staged: false,
        unstaged: true,
        untracked: false,
        additions: Some(1),
        deletions: Some(1),
    };
    let snapshot = GitRepositorySnapshot {
        root: root.clone(),
        summary: None,
        changes: vec![change.clone()],
        additions: 1,
        deletions: 1,
    };
    let before = DiffSource::new(&snapshot, &change, None, None);
    let committed_before = DiffSource::new(&snapshot, &change, Some("parent"), Some("commit"));

    let path = root.join("main.rs");
    let modified = std::fs::metadata(&path).unwrap().modified().unwrap();
    std::thread::sleep(Duration::from_millis(20));
    std::fs::write(&path, "fn test() {}\n").unwrap();
    std::fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_times(std::fs::FileTimes::new().set_modified(modified))
        .unwrap();
    let same_size_and_mtime = DiffSource::new(&snapshot, &change, None, None);
    assert_eq!(before.worktree_version.as_ref().unwrap().length, 13);
    assert_eq!(
        before.worktree_version.as_ref().unwrap().modified,
        same_size_and_mtime
            .worktree_version
            .as_ref()
            .unwrap()
            .modified
    );
    assert_ne!(before, same_size_and_mtime);

    std::fs::write(
        root.join("main.rs"),
        "fn main() { println!(\"changed\"); }\n",
    )
    .expect("write changed contents");
    let after = DiffSource::new(&snapshot, &change, None, None);

    assert_ne!(before, after);
    assert_eq!(
        committed_before,
        DiffSource::new(&snapshot, &change, Some("parent"), Some("commit"))
    );
    assert_ne!(
        committed_before,
        DiffSource::new(&snapshot, &change, Some("parent"), Some("other-commit"))
    );
    std::fs::remove_dir_all(root).expect("remove test repository directory");
}

fn git(root: &std::path::Path, arguments: &[&str]) {
    let output = std::process::Command::new("git")
        .arg("-C")
        .arg(root)
        .args(arguments)
        .output()
        .unwrap();
    assert!(output.status.success(), "git {arguments:?}");
}

#[gpui::test]
fn loading_more_than_twelve_diffs_does_not_strand_older_files(cx: &mut gpui::TestAppContext) {
    use crate::infrastructure::git::GitCliPort;

    let root = std::env::temp_dir().join(format!(
        "vibra-many-diffs-{}",
        uuid::Uuid::new_v4().simple()
    ));
    std::fs::create_dir_all(&root).unwrap();
    git(&root, &["init", "-q"]);
    git(&root, &["config", "user.name", "Vibra Test"]);
    git(&root, &["config", "user.email", "vibra@example.invalid"]);
    for index in 0..13 {
        std::fs::write(root.join(format!("file_{index}.rs")), "let value = 0;\n").unwrap();
    }
    git(&root, &["add", "."]);
    git(&root, &["commit", "-qm", "initial"]);
    for index in 0..13 {
        std::fs::write(root.join(format!("file_{index}.rs")), "let value = 1;\n").unwrap();
    }

    let port = Arc::new(GitCliPort::default());
    let snapshot = port.snapshot(&root).unwrap().unwrap();
    let paths: Vec<_> = snapshot
        .changes
        .iter()
        .map(|change| change.path.clone())
        .collect();
    assert_eq!(paths.len(), 13);
    let (view, cx) = cx.add_window_view(|_, cx| {
        let mut view = DiffView::new(root.clone(), port, cx);
        view.snapshot = Some(snapshot);
        view
    });
    view.update(cx, |view, cx| {
        for path in paths {
            view.load_diff(path, cx);
        }
        assert_eq!(view.pending_loads.len(), 13);
    });
    cx.run_until_parked();
    view.update(cx, |view, _| {
        assert!(view.pending_loads.is_empty());
        assert_eq!(view.documents.len(), 13);
    });
    std::fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn review_list_is_one_flat_list_with_pinned_headers_and_comments(cx: &mut gpui::TestAppContext) {
    use crate::infrastructure::git::GitCliPort;
    use std::cell::RefCell;
    use std::rc::Rc;

    let root = std::env::temp_dir().join(format!(
        "vibra-review-list-{}",
        uuid::Uuid::new_v4().simple()
    ));
    std::fs::create_dir_all(&root).unwrap();
    git(&root, &["init", "-q"]);
    git(&root, &["config", "user.name", "Vibra Test"]);
    git(&root, &["config", "user.email", "vibra@example.invalid"]);
    let original: String = (1..=120)
        .map(|line| format!("let line_{line} = {line};\n"))
        .collect();
    std::fs::write(root.join("a.rs"), &original).unwrap();
    git(&root, &["add", "a.rs"]);
    git(&root, &["commit", "-qm", "initial"]);
    let changed: String = (1..=120)
        .map(|line| {
            if line % 3 == 0 {
                format!(
                    "let line_{line} = {}; // {}\n",
                    line * 2,
                    "wide ".repeat(120)
                )
            } else {
                format!("let line_{line} = {line};\n")
            }
        })
        .collect();
    std::fs::write(root.join("a.rs"), changed).unwrap();
    std::fs::write(root.join("b.rs"), "fn added() {}\n").unwrap();

    let (view, cx) = cx.add_window_view(|_, cx| {
        let mut view = DiffView::new(root.clone(), Arc::new(GitCliPort::default()), cx);
        view.set_review_expanded(true, cx);
        view.set_panel_visible(true, cx);
        view
    });
    let sent = Rc::new(RefCell::new(Vec::<String>::new()));
    let sink = sent.clone();
    cx.update(|_, cx| {
        cx.subscribe(&view, move |_, event: &DiffViewEvent, _| {
            if let DiffViewEvent::SendReview { prompt, .. } = event {
                sink.borrow_mut().push(prompt.clone());
            }
        })
        .detach();
    });
    cx.run_until_parked();
    let draw = |cx: &mut gpui::VisualTestContext| {
        cx.update(|window, cx| window.draw(cx).clear());
        cx.run_until_parked();
    };

    view.update(cx, |view, cx| {
        view.toggle_path("a.rs".into(), cx);
        view.toggle_path("b.rs".into(), cx);
    });
    cx.run_until_parked();
    draw(cx);
    draw(cx);

    view.update(cx, |view, _| {
        assert!(view.folds.is_empty(), "fold tweens settle");
        let headers = view
            .rows
            .iter()
            .filter(|row| matches!(row, ReviewRow::FileHeader { .. }))
            .count();
        assert_eq!(headers, 2);
        let bodies = view
            .rows
            .iter()
            .filter(|row| matches!(row, ReviewRow::Body { .. }))
            .count();
        assert!(bodies > 80, "every diff line is its own row: {bodies}");
        assert!(view.h_max > 0.0, "the widest line overflows the code plane");
    });

    // Draw while a cached diff is folding, before its timer can settle. GPUI
    // holds the list state mutably while invoking the row renderer.
    for layout in [DiffLayout::Unified, DiffLayout::Split] {
        view.update(cx, |view, cx| view.set_layout(layout, cx));
        draw(cx);
        for expanding in [false, true] {
            view.update(cx, |view, cx| {
                view.toggle_path("a.rs".into(), cx);
                assert_eq!(view.folds["a.rs"].expanding, expanding);
            });
            cx.update(|window, cx| window.draw(cx).clear());
            view.update(cx, |view, _| {
                assert!(
                    view.rows
                        .iter()
                        .any(|row| matches!(row, ReviewRow::Folding { .. })),
                    "the animation row must actually be rendered"
                );
            });
            cx.executor().advance_clock(FOLD_DURATION);
            cx.run_until_parked();
            draw(cx);
            view.update(cx, |view, _| assert!(view.folds.is_empty()));
        }
    }
    view.update(cx, |view, cx| view.set_layout(DiffLayout::Unified, cx));
    draw(cx);

    // Sideways gestures move only the code plane, never the file list.
    let top_before = view.read_with(cx, |view, _| view.list_state.logical_scroll_top().item_ix);
    cx.simulate_event(ScrollWheelEvent {
        position: point(px(300.0), px(400.0)),
        delta: gpui::ScrollDelta::Pixels(point(px(-80.0), px(-3.0))),
        ..Default::default()
    });
    view.update(cx, |view, _| {
        assert_eq!(view.h_offset, 80.0);
        assert_eq!(view.list_state.logical_scroll_top().item_ix, top_before);
    });

    // Scrolling into a file pins its header over the list.
    view.update(cx, |view, _| {
        view.list_state.scroll_to(ListOffset {
            item_ix: 30,
            offset_in_item: px(0.0),
        })
    });
    draw(cx);
    view.update(cx, |view, _| {
        let (file, offset) = view.sticky_header().expect("header pinned");
        assert_eq!(view.row_files[file].path, "a.rs");
        assert_eq!(offset, 0.0);
    });

    // Split pairs rows without losing the scroll position's file.
    view.update(cx, |view, cx| view.set_layout(DiffLayout::Split, cx));
    draw(cx);
    view.update(cx, |view, _| {
        assert!(view.rows.iter().any(|row| matches!(
            row,
            ReviewRow::Body {
                row: BodyRow::Split { .. },
                ..
            }
        )));
        let top = view.list_state.logical_scroll_top().item_ix;
        assert_eq!(
            view.rows[top]
                .file()
                .map(|file| view.row_files[file].path.as_str()),
            Some("a.rs")
        );
    });

    // A comment is drafted on a line, kept, and pasted as one prompt.
    view.update_in(cx, |view, window, cx| {
        view.open_draft(
            CommentAnchor {
                path: "a.rs".into(),
                side: CommentSide::New,
                line: 3,
            },
            "let line_3 = 6;".into(),
            window,
            cx,
        );
        view.notes.draft.as_mut().unwrap().body = "Keep the original value.".into();
        view.commit_draft();
    });
    draw(cx);
    view.update(cx, |view, cx| {
        assert!(
            view.rows
                .iter()
                .any(|row| matches!(row, ReviewRow::Comment { .. }))
        );
        view.send_review(cx);
        view.send_review(cx);
        assert!(view.review_delivery.is_some());
        assert_eq!(
            view.notes.comments.len(),
            1,
            "comments remain until delivery succeeds"
        );
        let delivery = view.review_delivery.as_ref().unwrap().id;
        view.resolve_review_delivery(delivery, true, cx);
        assert!(view.notes.comments.is_empty());
    });
    let sent = sent.borrow();
    assert_eq!(sent.len(), 1, "a repeated click must not paste twice");
    let prompt = &sent[0];
    assert!(prompt.contains("a.rs:3"));
    assert!(prompt.contains("Keep the original value."));

    std::fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn opening_a_review_file_preserves_comments_and_cached_diff_when_reopened(
    cx: &mut gpui::TestAppContext,
) {
    use crate::infrastructure::git::GitCliPort;
    use crate::ports::git::GitDiff;

    let path = "src/main.rs";
    let change = GitFileChange {
        index_version: None,
        path: path.into(),
        old_path: None,
        status: GitFileStatus::Modified,
        staged: false,
        unstaged: true,
        untracked: false,
        additions: Some(1),
        deletions: Some(0),
    };
    let snapshot = GitRepositorySnapshot {
        root: std::env::temp_dir().join(format!("vibra-review-reopen-{}", uuid::Uuid::new_v4())),
        summary: None,
        changes: vec![change.clone()],
        additions: 1,
        deletions: 0,
    };
    let document = Arc::new(DiffDocument::prepare(GitDiff {
        path: path.into(),
        rows: vec![GitDiffRow {
            old_line: None,
            new_line: Some(1),
            kind: GitDiffRowKind::Addition,
            text: "fn main() {}".into(),
        }],
        additions: 1,
        deletions: 0,
        binary: false,
        truncated: false,
    }));
    let (view, cx) = cx.add_window_view(|_, cx| {
        let mut view = DiffView::new(snapshot.root.clone(), Arc::new(GitCliPort::default()), cx);
        view.documents.insert(
            path.into(),
            CachedDiffDocument {
                source: DiffSource::new(&snapshot, &change, None, None),
                document: document.clone(),
            },
        );
        view.snapshot = Some(snapshot.clone());
        view
    });

    let returned_to_terminal = std::rc::Rc::new(std::cell::Cell::new(false));
    let returned = returned_to_terminal.clone();
    cx.update(|_, cx| {
        cx.subscribe(&view, move |_, event: &DiffViewEvent, _| {
            if matches!(event, DiffViewEvent::ReturnToTerminal) {
                returned.set(true);
            }
        })
        .detach();
    });
    view.update_in(cx, |view, window, cx| {
        assert!(!view.review_expanded());
        assert!(view.expanded.is_empty());
        view.open_review_path(path.into(), window, cx);
        assert!(view.review_expanded());
        assert_eq!(view.selected_review_path.as_deref(), Some(path));
        assert_eq!(view.pending_reveal.as_deref(), Some(path));
        assert!(view.expanded.contains(path));
        assert!(view.focus_handle.is_focused(window));

        view.open_draft(
            CommentAnchor {
                path: path.into(),
                side: CommentSide::New,
                line: 1,
            },
            "fn main() {}".into(),
            window,
            cx,
        );
        view.notes.draft.as_mut().unwrap().body = "Keep this entry point.".into();
        view.commit_draft();
        let comments = view.notes.comments.clone();

        view.on_key_down(
            &gpui::KeyDownEvent {
                keystroke: gpui::Keystroke::parse("escape").unwrap(),
                is_held: false,
            },
            window,
            cx,
        );
        assert!(!view.review_expanded());
        view.open_review_path(path.into(), window, cx);
        assert!(view.review_expanded());
        assert_eq!(view.notes.comments, comments);
        assert_eq!(view.snapshot, Some(snapshot));
        assert!(Arc::ptr_eq(view.document(path).unwrap(), &document));
        assert!(
            view.pending_loads.is_empty(),
            "reopening reuses the prepared diff"
        );
        view.sync_rows();
        assert!(
            view.rows
                .iter()
                .any(|row| matches!(row, ReviewRow::Comment { .. }))
        );
    });
    assert!(
        returned_to_terminal.get(),
        "Escape must request terminal focus"
    );
}

#[gpui::test]
fn changing_review_scope_keeps_central_review_open(cx: &mut gpui::TestAppContext) {
    use crate::infrastructure::git::GitCliPort;

    let root = std::env::temp_dir().join(format!("vibra-review-scope-{}", uuid::Uuid::new_v4()));
    let (view, cx) =
        cx.add_window_view(|_, cx| DiffView::new(root, Arc::new(GitCliPort::default()), cx));
    view.update(cx, |view, cx| view.set_review_expanded(true, cx));

    let changed = std::rc::Rc::new(std::cell::Cell::new(false));
    let observed = changed.clone();
    cx.update(|_, cx| {
        cx.subscribe(&view, move |_, event: &DiffViewEvent, _| {
            if matches!(event, DiffViewEvent::Changed) {
                observed.set(true);
            }
        })
        .detach();
    });

    for mode in [
        GitPanelMode::Branch,
        GitPanelMode::LatestTurn,
        GitPanelMode::History,
        GitPanelMode::Worktree,
    ] {
        changed.set(false);
        view.update(cx, |view, cx| {
            view.set_mode(mode, cx);
            assert!(
                view.review_expanded(),
                "switching scope must keep the review open"
            );
            assert_eq!(view.review_title(), mode.label());
        });
        assert!(changed.get(), "scope changes must update the workspace tab");
    }
}

#[test]
fn gutters_grow_with_line_numbers_and_font() {
    let metrics = RowMetrics {
        font_size: 12.0,
        line_height: 22.0,
        hunk_height: 28.0,
        fold_height: 38.0,
        char_width: 7.0,
        wrap: false,
        h_offset: 0.0,
    };
    assert_eq!(metrics.gutter_width(9), metrics.gutter_width(999));
    assert!(metrics.gutter_width(10_000) > metrics.gutter_width(999));
    let larger = RowMetrics {
        char_width: 9.0,
        ..metrics
    };
    assert!(larger.gutter_width(999) > metrics.gutter_width(999));
}

#[test]
fn elapsed_labels_stay_short() {
    assert_eq!(elapsed_label(Duration::from_secs(20)), "started just now");
    assert_eq!(
        elapsed_label(Duration::from_secs(5 * 60)),
        "started 5 min ago"
    );
    assert_eq!(
        elapsed_label(Duration::from_secs(3 * 3600)),
        "started 3 h ago"
    );
}

fn committed_repository() -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "vibra-changes-panel-{}",
        uuid::Uuid::new_v4().simple()
    ));
    std::fs::create_dir_all(&root).unwrap();
    for arguments in [
        &["init", "-q"][..],
        &["config", "user.name", "Vibra Test"],
        &["config", "user.email", "vibra@example.invalid"],
    ] {
        assert!(
            std::process::Command::new("git")
                .arg("-C")
                .arg(&root)
                .args(arguments)
                .status()
                .unwrap()
                .success()
        );
    }
    std::fs::write(root.join("notes.txt"), "one\n").unwrap();
    for arguments in [&["add", "."][..], &["commit", "-qm", "initial"]] {
        assert!(
            std::process::Command::new("git")
                .arg("-C")
                .arg(&root)
                .args(arguments)
                .status()
                .unwrap()
                .success()
        );
    }
    root
}

fn review_view(root: &std::path::Path, cx: &mut Context<DiffView>) -> DiffView {
    use crate::infrastructure::git::GitCliPort;
    let mut view = DiffView::new(root.to_path_buf(), Arc::new(GitCliPort::default()), cx);
    view.set_panel_visible(true, cx);
    view
}

fn read_git(root: &std::path::Path, args: &[&str]) -> Vec<u8> {
    let result = std::process::Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .unwrap();
    assert!(result.status.success());
    result.stdout
}

#[test]
fn restaging_without_touching_the_file_invalidates_the_cached_diff() {
    use crate::infrastructure::git::GitCliPort;
    let root = committed_repository();
    let path = root.join("notes.txt");
    let blob = |contents| {
        std::fs::write(&path, contents).unwrap();
        String::from_utf8(read_git(&root, &["hash-object", "-w", "notes.txt"])).unwrap()
    };
    let first = blob("two\n");
    let second = blob("six\n");
    std::fs::write(&path, "local\n").unwrap();
    let port = GitCliPort::default();
    let inspect = |oid: &str| {
        read_git(
            &root,
            &[
                "update-index",
                "--cacheinfo",
                "100644",
                oid.trim(),
                "notes.txt",
            ],
        );
        let snapshot = port.snapshot(&root).unwrap().unwrap();
        let change = &snapshot.changes[0];
        assert!(change.staged && change.unstaged);
        (
            DiffSource::new(&snapshot, change, None, None),
            port.diff(&root, change).unwrap(),
        )
    };
    let (before, old_patch) = inspect(&first);
    let (after, new_patch) = inspect(&second);
    std::fs::remove_dir_all(root).unwrap();
    assert_eq!(before.worktree_version, after.worktree_version);
    assert_eq!(before.change.additions, after.change.additions);
    assert_eq!(before.change.deletions, after.change.deletions);
    assert_ne!(old_patch, new_patch);
    assert_ne!(before, after);
}

#[gpui::test]
fn graph_reviews_do_not_modify_the_index_head_or_files(cx: &mut gpui::TestAppContext) {
    let root = committed_repository();
    std::fs::write(root.join("notes.txt"), "one\ntwo\n").unwrap();
    read_git(&root, &["add", "notes.txt"]);
    std::fs::write(root.join("notes.txt"), "one\ntwo\nthree\n").unwrap();
    let head = read_git(&root, &["rev-parse", "HEAD"]);
    let index = read_git(&root, &["ls-files", "--stage"]);
    let (view, cx) = cx.add_window_view(|_, cx| review_view(&root, cx));
    cx.run_until_parked();
    view.update(cx, |view, cx| {
        assert_eq!(view.snapshot.as_ref().unwrap().changes.len(), 1);
        let first = view.history.as_ref().unwrap().commits[0].clone();
        view.open_commit_from_graph(first, cx);
        assert_eq!(view.mode, GitPanelMode::History);
        assert!(view.review_expanded() && view.review_focused());
        assert_eq!(view.review_title(), "initial");
    });
    cx.run_until_parked();
    view.update(cx, |view, cx| {
        assert_eq!(
            view.commit_changes.as_ref().unwrap().snapshot.changes.len(),
            1
        );
        view.set_review_expanded(false, cx);
        assert_eq!(view.mode, GitPanelMode::Worktree);
        assert!(view.selected_commit.is_none());
        let file = &view.snapshot.as_ref().unwrap().changes[0];
        assert!(file.staged && file.unstaged);
    });
    assert_eq!(head, read_git(&root, &["rev-parse", "HEAD"]));
    assert_eq!(index, read_git(&root, &["ls-files", "--stage"]));
    assert_eq!(
        std::fs::read_to_string(root.join("notes.txt")).unwrap(),
        "one\ntwo\nthree\n"
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn last_turn_excludes_earlier_and_later_edits_and_survives_graph_review(
    cx: &mut gpui::TestAppContext,
) {
    let root = committed_repository();
    let pane = Uuid::new_v4();
    std::fs::write(root.join("notes.txt"), "before\n").unwrap();
    std::fs::write(root.join("already.txt"), "before\n").unwrap();
    let head = read_git(&root, &["rev-parse", "HEAD"]);
    let index = read_git(&root, &["ls-files", "--stage"]);
    let (view, cx) = cx.add_window_view(|_, cx| review_view(&root, cx));
    let (signal, ready) = async_channel::bounded(1);
    let summary = view.update(cx, |view, cx| {
        view.set_mode(GitPanelMode::LatestTurn, cx);
        view.mark_turn_started(pane, root.clone(), "Codex".into(), Some(signal), cx)
    });
    cx.run_until_parked();
    ready.try_recv().unwrap();
    std::fs::write(root.join("notes.txt"), "before\nagent\n").unwrap();
    std::fs::write(root.join("agent.txt"), "added\n").unwrap();
    view.update(cx, |view, cx| {
        view.refresh_now(cx);
        view.mark_turn_finished(pane);
    });
    cx.run_until_parked();
    let summary = summary.try_recv().unwrap();
    assert_eq!(summary.files, 2);
    assert_eq!(summary.additions, 2);
    assert_eq!(summary.preview.len(), 2);
    std::fs::write(root.join("notes.txt"), "after\n").unwrap();
    std::fs::write(root.join("after.txt"), "later\n").unwrap();
    view.update(cx, |view, cx| {
        assert_eq!(view.change_summary(), (2, 2, 0));
        view.refresh_now(cx);
        let first = view.history.as_ref().unwrap().commits[0].clone();
        view.open_commit_from_graph(first, cx);
    });
    cx.run_until_parked();
    view.update(cx, |view, cx| view.set_review_expanded(false, cx));
    cx.run_until_parked();
    view.update(cx, |view, _| {
        assert_eq!(view.mode, GitPanelMode::LatestTurn);
        assert_eq!(view.change_summary(), (2, 2, 0));
        let changes = view.turn_changes.as_ref().unwrap();
        let names = changes
            .snapshot
            .changes
            .iter()
            .map(|c| c.path.as_str())
            .collect::<Vec<_>>();
        assert!(names.contains(&"notes.txt") && names.contains(&"agent.txt"));
        assert_eq!(
            read_git(&root, &["show", &format!("{}:notes.txt", changes.revision)]),
            b"before\nagent\n"
        );
    });

    // The next turn must stay in Last turn while the chat can independently
    // revisit an old comparison, even if the worktree no longer matches.
    let (signal, ready) = async_channel::bounded(1);
    let next = view.update(cx, |view, cx| {
        view.mark_turn_started(pane, root.clone(), "Codex".into(), Some(signal), cx)
    });
    cx.run_until_parked();
    ready.try_recv().unwrap();
    std::fs::write(root.join("after.txt"), "later\nanother turn\n").unwrap();
    view.update(cx, |view, _| view.mark_turn_finished(pane));
    cx.run_until_parked();
    let next = next.try_recv().unwrap();
    assert_eq!(next.files, 1);
    assert_eq!(next.preview[0].path, "after.txt");
    view.update_in(cx, |view, window, cx| {
        view.open_chat_diff(&summary, Some("notes.txt".into()), window, cx);
    });
    cx.run_until_parked();
    view.update(cx, |view, cx| {
        assert_eq!(view.mode, GitPanelMode::ChatTurn);
        assert!(view.review_expanded);
        assert_eq!(view.change_summary(), (2, 2, 0));
        assert!(view.expanded.contains("notes.txt"));
        assert_eq!(view.turn_changes.as_ref().unwrap().revision, summary.head);
        view.set_review_expanded(false, cx);
    });
    cx.run_until_parked();
    view.update(cx, |view, _| {
        assert_eq!(view.mode, GitPanelMode::LatestTurn);
        assert_eq!(view.change_summary(), (1, 1, 0));
        assert_eq!(view.turn_changes.as_ref().unwrap().revision, next.head);
    });
    assert_eq!(head, read_git(&root, &["rev-parse", "HEAD"]));
    assert_eq!(index, read_git(&root, &["ls-files", "--stage"]));
    std::fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn latest_turn_is_scoped_to_the_repository_even_when_switched_mid_capture(
    cx: &mut gpui::TestAppContext,
) {
    let root = committed_repository();
    let second = committed_repository();
    let pane = Uuid::new_v4();
    let (view, cx) = cx.add_window_view(|_, cx| review_view(&root, cx));
    view.update(cx, |view, cx| {
        view.mark_turn_started(pane, root.clone(), "Claude".into(), None, cx);
        view.set_mode(GitPanelMode::LatestTurn, cx);
        view.set_root(second.clone(), cx);
    });
    cx.run_until_parked();
    std::fs::write(root.join("agent.txt"), "agent\n").unwrap();
    view.update(cx, |view, _| view.mark_turn_finished(pane));
    cx.run_until_parked();
    view.update(cx, |view, cx| {
        assert!(view.turn_baseline.is_none());
        assert!(view.turn_changes.is_none());
        assert_eq!(
            view.snapshot.as_ref().unwrap().root,
            second.canonicalize().unwrap()
        );
        view.set_root(root.clone(), cx);
    });
    cx.run_until_parked();
    view.update(cx, |view, _| {
        assert_eq!(view.change_summary(), (1, 1, 0));
        assert_eq!(view.turn_baseline.as_ref().unwrap().agent, "Claude");
    });
    std::fs::remove_dir_all(root).unwrap();
    std::fs::remove_dir_all(second).unwrap();
}

#[gpui::test]
fn aborted_chat_does_not_replace_last_turn(cx: &mut gpui::TestAppContext) {
    let root = committed_repository();
    let (view, cx) = cx.add_window_view(|_, cx| review_view(&root, cx));
    let (signal, ready) = async_channel::bounded(1);
    let summary = view.update(cx, |view, cx| {
        let pane = Uuid::new_v4();
        let summary = view.mark_turn_started(pane, root.clone(), "Codex".into(), Some(signal), cx);
        ready.close();
        view.mark_turn_finished(pane);
        summary
    });
    cx.run_until_parked();
    assert!(summary.is_closed());
    view.update(cx, |view, _| assert!(view.turn_baselines.is_empty()));
    std::fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn files_and_footer_share_one_refresh_and_only_changes_requests_the_graph(
    cx: &mut gpui::TestAppContext,
) {
    use crate::infrastructure::git::GitCliPort;
    let root = committed_repository();
    let view = cx.new(|cx| DiffView::new(root.clone(), Arc::new(GitCliPort::default()), cx));
    let first = view.update(cx, |view, cx| {
        view.poll(cx);
        let first = view.snapshot_request_id;
        view.poll(cx);
        assert!(!view.refresh_pending);
        for _ in 0..3 {
            view.refresh_from_fs_event(false, cx);
        }
        assert!(view.refresh_pending);
        assert_eq!(view.snapshot_request_id, first);
        assert!(!view.history_refreshing);
        first
    });
    cx.run_until_parked();
    view.update(cx, |view, cx| {
        assert_eq!(view.snapshot_request_id, first + 1);
        assert!(!view.refreshing && !view.refresh_pending);
        assert!(view.worktree().1.unwrap().summary.is_some());
        let (_, index) = view.status_index();
        assert!(Arc::ptr_eq(&index, &view.status_index().1));
        assert!(view.history.is_none());
        view.set_panel_visible(true, cx);
    });
    cx.run_until_parked();
    view.update(cx, |view, _| {
        assert!(!view.history.as_ref().unwrap().commits.is_empty())
    });
    std::fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn status_recovers_after_a_git_error_even_when_the_files_did_not_change(
    cx: &mut gpui::TestAppContext,
) {
    use crate::infrastructure::git::GitCliPort;
    let root = committed_repository();
    let view = cx.new(|cx| DiffView::new(root.clone(), Arc::new(GitCliPort::default()), cx));
    view.update(cx, |view, cx| view.poll(cx));
    cx.run_until_parked();
    let before = view.update(cx, |view, _| view.worktree().1.unwrap().clone());
    let index = root.join(".git/index");
    let original = std::fs::read(&index).unwrap();
    std::fs::write(&index, "invalid index").unwrap();
    view.update(cx, |view, cx| view.poll(cx));
    cx.run_until_parked();
    view.update(cx, |view, _| {
        assert!(view.visible_error().is_some());
        assert!(view.worktree().1.is_none());
        assert!(view.status_index().0.is_none());
    });
    std::fs::write(index, original).unwrap();
    view.update(cx, |view, cx| view.refresh_now(cx));
    cx.run_until_parked();
    view.update(cx, |view, _| {
        assert!(view.visible_error().is_none());
        assert_eq!(view.worktree().1, Some(&before));
    });
    std::fs::remove_dir_all(root).unwrap();
}
