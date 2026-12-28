//! The artifact canvas reads and displays complete snapshots. Preview,
//! source, copy and export all use the same selected revision.
mod board;
mod history;
mod menu;
mod toolbar;
mod versions;

use super::detached::{Destination, Presentation};
use super::*;
use crate::domain::workspace::PaneSplitDirection;
use crate::{
    domain::work_items::relative_time,
    infrastructure::{chat::visualize::ArtifactTarget, clock::unix_now},
    ui::file_view,
};
use gpui::{ClipboardItem, Render, ScrollHandle, UniformListScrollHandle};
use history::History;
use std::time::Duration;
use toolbar::Layout;

#[derive(PartialEq, Eq, Clone, Copy)]
enum Mode {
    Board,
    Preview,
    Code,
}

#[derive(Default)]
struct ReadOptions {
    reload: bool,
    initial_state: Option<String>,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Notice {
    Copied,
    Saved,
    Message(&'static str),
}

impl Notice {
    fn label(self) -> &'static str {
        match self {
            Self::Copied => "HTML copied",
            Self::Saved => "HTML saved",
            Self::Message(message) => message,
        }
    }

    fn in_title(self, layout: Layout) -> bool {
        !matches!(self, Self::Message(_)) && (layout.detached || layout.width >= 365.)
    }
}

pub(crate) struct ArtifactCanvas {
    history: History,
    board: board::Board,
    target: ArtifactTarget,
    pub(in crate::ui) alias: Option<String>,
    memory: Memory,
    presentation: Rc<Presentation>,
    mode: Mode,
    history_open: bool,
    pub(in crate::ui) pane_width: f32,
    pub(in crate::ui) grouped: bool,
    phone: bool,
    insert: Option<InsertDraft>,
    failed: Option<ArtifactTarget>,
    reading: Option<Task<()>>,
    pending: VecDeque<(ArtifactTarget, ReadOptions)>,
    notice: Option<Notice>,
    notice_timer: Option<Task<()>>,
    code: Option<Arc<file_view::Document>>,
    code_task: Option<Task<()>>,
    scroll: UniformListScrollHandle,
    horizontal: ScrollHandle,
}

impl ArtifactCanvas {
    pub(super) fn new(
        target: ArtifactTarget,
        memory: Memory,
        insert: Option<InsertDraft>,
        presentation: Rc<Presentation>,
        delivery: Delivery,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut canvas = Self {
            history: History::default(),
            board: board::Board::default(),
            mode: if target.visual.canvas {
                Mode::Board
            } else {
                Mode::Preview
            },
            target,
            alias: None,
            memory,
            presentation,
            history_open: false,
            pane_width: 0.,
            grouped: false,
            phone: false,
            insert,
            failed: None,
            reading: None,
            pending: VecDeque::new(),
            notice: None,
            notice_timer: None,
            code: None,
            code_task: None,
            scroll: UniformListScrollHandle::new(),
            horizontal: ScrollHandle::new(),
        };
        canvas.queue_read(
            canvas.target.clone(),
            ReadOptions {
                initial_state: delivery.state(),
                ..Default::default()
            },
            cx,
        );
        canvas
    }

    pub(in crate::ui) fn reveal_owner(&self, cx: &mut App) {
        self.presentation.reveal_owner(cx);
    }

    pub(in crate::ui) fn detach(&self, at_pointer: bool, cx: &mut Context<Self>) {
        self.presentation
            .move_to(cx.weak_entity(), Destination::Window { at_pointer }, cx);
    }

    pub(super) fn split_with_agent(&self, direction: PaneSplitDirection, cx: &mut Context<Self>) {
        self.presentation
            .move_to(cx.weak_entity(), Destination::Split(direction), cx);
    }

    pub(in crate::ui) fn pane_closed(&self, id: Uuid, cx: &mut App) {
        self.presentation.pane_closed(id, cx);
    }

    pub(crate) fn target(&self) -> &ArtifactTarget {
        &self.target
    }

    pub(in crate::ui) fn selected_title(&self) -> &str {
        self.history
            .selected()
            .map_or(&self.target, |r| &r.target)
            .visual
            .title
            .as_str()
    }

    pub(crate) fn publish(
        &mut self,
        target: ArtifactTarget,
        delivery: Delivery,
        cx: &mut Context<Self>,
    ) {
        if delivery.manual() {
            self.history_open = false;
            self.notice = None;
            self.change_mode(
                if target.visual.canvas {
                    Mode::Board
                } else {
                    Mode::Preview
                },
                cx,
            );
            // Browsing an older card must not cancel an in-flight update
            // or redirect the watch away from the agent's current file.
            if self.history.open_card(&target) {
                self.board.reload();
                cx.notify();
                return;
            }
        } else if self.mode == Mode::Preview
            && !self.history.is_pinned()
            && self.target.visual.title != target.visual.title
            && !self
                .history
                .iter()
                .any(|r| r.target.visual.title == target.visual.title)
        {
            self.change_mode(Mode::Board, cx);
        }
        self.target = target;
        self.queue_read(
            self.target.clone(),
            ReadOptions {
                initial_state: delivery.state(),
                ..Default::default()
            },
            cx,
        );
    }

    fn queue_read(&mut self, target: ArtifactTarget, options: ReadOptions, cx: &mut Context<Self>) {
        if self.reading.is_some() {
            // Each named frame in a response must survive a burst. Coalesce
            // repeated file events, but keep distinct immutable revisions.
            if !target.visual.source.embedded() {
                self.pending.retain(|(t, _)| !t.same_file(&target));
            }
            if self.pending.len() >= crate::domain::chat::visualize::MAX_BOARD_FRAMES {
                self.pending.pop_front();
            }
            self.pending.push_back((target, options));
            return;
        }
        self.start_read(target, options, cx);
    }

    fn start_read(&mut self, target: ArtifactTarget, options: ReadOptions, cx: &mut Context<Self>) {
        if self
            .failed
            .as_ref()
            .is_some_and(|old| old.visual.title == target.visual.title)
        {
            self.failed = None;
        }
        self.reading = Some(cx.spawn(async move |this, cx| {
            let source = target.visual.source.clone();
            let thread = target.thread;
            let loaded = cx
                .background_spawn(async move { visualize::load(source, thread) })
                .await;
            let _ = this.update(cx, |canvas, cx| {
                canvas.reading = None;
                if let Some(doc) = loaded {
                    let previous = canvas.history.latest().map(|r| r.number);
                    let changed = canvas.history.publish(target, doc);
                    if let Some(state) = options.initial_state
                        && let Some(revision) = canvas.history.latest()
                        && Some(revision.number) != previous
                        && revision.target.visual.source.embedded()
                    {
                        canvas.memory.save(
                            &format!("artifact-{}-{}", cx.entity_id(), revision.number),
                            state,
                        );
                    }
                    if changed {
                        canvas.notice = None;
                        canvas.prepare_code(cx);
                    } else if options.reload && !canvas.history.is_pinned() {
                        canvas.presentation.reload_preview(cx);
                        canvas.board.reload();
                    }
                } else {
                    canvas.failed = Some(target);
                }
                if let Some((target, options)) = canvas.pending.pop_front() {
                    canvas.start_read(target, options, cx);
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    // The lifetime of keyed state is the consecutive frames in which the
    // canvas is drawn. Folding it or switching tabs drops the subscription.
    fn follow_file(&self, target: &ArtifactTarget, window: &mut Window, cx: &mut Context<Self>) {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut hash = DefaultHasher::new();
        (target.thread, &target.visual).hash(&mut hash);
        let id = SharedString::from(format!(
            "artifact-watch-{}-{}",
            cx.entity_id(),
            hash.finish()
        ));
        let weak = cx.weak_entity();
        let target = target.clone();
        window.use_keyed_state(id, cx, |_, cx| {
            let (tx, rx) = async_channel::bounded(1);
            let watch = cx.background_spawn(visualize::watch_thread_file(target.clone(), tx));
            cx.spawn(async move |_, cx| {
                let _watch = watch;
                while rx.recv().await.is_ok() {
                    // A single save can truncate, rename and replace the file.
                    loop {
                        gpui::Timer::after(Duration::from_millis(180)).await;
                        if rx.try_recv().is_err() {
                            break;
                        }
                    }
                    if weak
                        .update(cx, |canvas, cx| {
                            if canvas.history.live_files().any(|t| *t == target)
                                && (canvas.target.visual.title != target.visual.title
                                    || canvas.target.same_file(&target))
                            {
                                canvas.queue_read(target.clone(), ReadOptions::default(), cx);
                            }
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            })
        });
    }

    fn change_mode(&mut self, mode: Mode, cx: &mut Context<Self>) {
        self.mode = mode;
        self.prepare_code(cx);
        cx.notify();
    }

    fn prepare_code(&mut self, cx: &mut Context<Self>) {
        self.code = None;
        self.code_task = None;
        if self.mode != Mode::Code {
            return;
        }
        let Some(revision) = self.history.selected() else {
            return;
        };
        let doc = revision.document.clone();
        self.scroll = UniformListScrollHandle::new();
        self.horizontal = ScrollHandle::new();
        self.code_task = Some(cx.spawn(async move |this, cx| {
            let lines = cx
                .background_spawn(async move {
                    Arc::new(file_view::Document::new(
                        "artifact.html",
                        doc.fragment.to_string(),
                    ))
                })
                .await;
            let _ = this.update(cx, |canvas, cx| {
                canvas.code = Some(lines);
                cx.notify();
            });
        }));
    }

    pub(super) fn announce(&mut self, notice: Notice, cx: &mut Context<Self>) {
        self.notice = Some(notice);
        self.notice_timer = Some(cx.spawn(async move |this, cx| {
            gpui::Timer::after(Duration::from_secs(3)).await;
            let _ = this.update(cx, |canvas, cx| {
                canvas.notice = None;
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn export(&mut self, cx: &mut Context<Self>) {
        let Some(revision) = self.history.selected() else {
            return;
        };
        let doc = revision.document.clone();
        let theme = palette();
        let dir = directories::UserDirs::new()
            .map(|dirs| dirs.download_dir().unwrap_or(dirs.home_dir()).to_path_buf())
            .unwrap_or_default();
        let slug = revision
            .target
            .visual
            .title
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|s| !s.is_empty())
            .take(6)
            .collect::<Vec<_>>()
            .join("-")
            .to_ascii_lowercase();
        let stem = if slug.is_empty() {
            "artifact"
        } else {
            &slug[..slug.len().min(80)]
        };
        let name = format!("{stem}-v{}.html", revision.number);
        let choice = cx.prompt_for_new_path(&dir, Some(&name));
        cx.spawn(async move |this, cx| {
            let message = match choice.await {
                Ok(Ok(Some(path))) => {
                    cx.background_spawn(async move { save_copy(path, &doc, theme) })
                        .await
                }
                Ok(Ok(None)) => return,
                _ => Notice::Message("Could not open the save dialog."),
            };
            let _ = this.update(cx, |canvas, cx| canvas.announce(message, cx));
        })
        .detach();
    }

    fn select_version(&mut self, number: u64, cx: &mut Context<Self>) {
        self.notice = None;
        if self.history.select(number) {
            self.prepare_code(cx);
        }
        cx.notify();
    }
}

fn save_copy(path: std::path::PathBuf, document: &Document, theme: Theme) -> Notice {
    if !path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("html"))
    {
        return Notice::Message("Use an .html file name.");
    }
    if document.save_html(&path, theme).is_ok() {
        Notice::Saved
    } else {
        Notice::Message("Could not save the HTML file.")
    }
}

impl Render for ArtifactCanvas {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        for target in self.history.live_files() {
            self.follow_file(target, window, cx);
        }
        let layout = Layout::new(window, self.pane_width);
        let mut panel = div()
            .id("artifact-canvas")
            .debug_selector(|| "artifact-canvas".into())
            .size_full()
            .min_h(px(0.))
            .min_w(px(0.))
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(layout.surface())
            .font_family(".SystemUIFont")
            .text_size(px(12.))
            .text_color(colors().muted)
            .line_height(px(17.))
            .child(self.header(layout, window, cx));
        if let Some(notice) = self.notice.filter(|n| !n.in_title(layout)) {
            panel = panel.child(
                div()
                    .flex_none()
                    .px(px(9.))
                    .py(px(5.))
                    .text_size(px(11.5))
                    .text_color(if matches!(notice, Notice::Message(_)) {
                        colors().warning
                    } else {
                        colors().foreground
                    })
                    .child(notice.label()),
            );
        }
        if let Some(failed) = self.failed.clone() {
            panel = panel.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(6.))
                    .px(px(10.))
                    .py(px(6.))
                    .text_color(colors().warning)
                    .child(div().flex_1().min_w(px(0.)).child(
                        if self.history.selected().is_some() {
                            "Could not read the update. Keeping the current version."
                        } else {
                            "Could not load this artifact. Use an HTML file under 1 MB."
                        },
                    ))
                    .child(
                        action("artifact-retry".into(), "Retry").on_click(cx.listener(
                            move |this, _, _, cx| {
                                this.queue_read(
                                    failed.clone(),
                                    ReadOptions {
                                        reload: true,
                                        ..Default::default()
                                    },
                                    cx,
                                )
                            },
                        )),
                    ),
            );
        }
        let Some(r) = self.history.selected() else {
            return panel.when(self.failed.is_none(), |d| {
                d.child(div().p(px(16.)).child("Opening artifact…"))
            });
        };
        if self.history.is_pinned()
            && let Some(latest) = self.history.current()
        {
            panel = panel.child(self.latest_banner(layout, r.number, latest.number, cx));
        }
        let inset = layout.inset();
        let mut stage = div()
            .flex_1()
            .min_h(px(0.))
            .min_w(px(0.))
            .flex()
            .overflow_hidden()
            .px(px(inset))
            .pb(px(inset))
            .gap(px(inset));
        if self.history_open && !layout.side_by_side() {
            return panel.child(stage.child(self.versions(layout, cx)));
        }
        let phone = self.phone && self.mode == Mode::Preview;
        let radius = if phone { 15. } else { inset.min(10.) };
        let body = div()
            .size_full()
            .min_h(px(0.))
            .min_w(px(0.))
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(colors().terminal)
            .border_1()
            .border_color(colors().border_subtle)
            .rounded(px(radius + 1.))
            .shadow_sm()
            .when(phone, |d| d.max_w(px(392.)));
        let document = match self.mode {
            Mode::Board => body.child(self.render_board(window, cx)),
            Mode::Code => {
                if let Some(lines) = self.code.clone() {
                    body.child(lines.source(12., &self.scroll, &self.horizontal, cx))
                } else {
                    body.child(div().p(px(16.)).child("Preparing code…"))
                }
            }
            Mode::Preview => body.child(Visualization {
                owner: self.presentation.owner().unwrap_or_default(),
                id: format!("artifact-{}-{}", cx.entity_id(), r.number),
                visual: r.target.visual.clone(),
                thread: r.target.thread,
                memory: self.memory.clone(),
                scroll: None,
                insert: self.insert.clone(),
                open: None,
                presentation: Some(self.presentation.clone()),
                snapshot: Some(r.document.clone()),
                corner_radius: radius,
            }),
        };
        stage = stage.child(
            div()
                .flex_1()
                .min_w(px(0.))
                .min_h(px(0.))
                .flex()
                .justify_center()
                .child(document),
        );
        panel.child(stage.when(self.history_open, |d| d.child(self.versions(layout, cx))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    pub(super) fn target(text: &str) -> ArtifactTarget {
        ArtifactTarget {
            thread: None,
            visual: Visual {
                title: "Demo".into(),
                canvas: false,
                wide: true,
                source: Source::Inline(text.into()),
            },
        }
    }

    #[gpui::test]
    fn updates_keep_the_previous_revision_on_failure_and_export_the_selected_copy(
        cx: &mut gpui::TestAppContext,
    ) {
        let dir = std::env::temp_dir().join(format!("vibra-save-{}", Uuid::new_v4()));
        fs::create_dir(&dir).unwrap();
        let file = dir.join("demo.html");
        let output = dir.join("copy.html");
        let target = ArtifactTarget::selected(file.clone());
        fs::write(&file, "<p>First</p>").unwrap();
        let canvas = cx.new(|cx| {
            ArtifactCanvas::new(
                target.clone(),
                Memory::default(),
                None,
                Default::default(),
                Delivery::Agent,
                cx,
            )
        });
        cx.run_until_parked();
        canvas.update(cx, |v, cx| {
            assert!(v.failed.is_none());
            v.change_mode(Mode::Code, cx);
        });
        cx.run_until_parked();
        fs::write(&file, "").unwrap();
        canvas.update(cx, |v, cx| {
            assert!(v.code.is_some());
            v.publish(target.clone(), Delivery::Agent, cx);
        });
        cx.run_until_parked();
        fs::write(&file, "<p>Second</p>").unwrap();
        canvas.update(cx, |v, cx| {
            assert!(v.failed.is_some());
            assert_eq!(
                v.history.selected().unwrap().document.fragment.as_ref(),
                "<p>First</p>"
            );
            v.publish(target, Delivery::Agent, cx);
        });
        cx.run_until_parked();
        let expected = canvas.update(cx, |v, cx| {
            assert!(v.failed.is_none());
            assert!(v.code.is_some());
            assert_eq!(v.history.selected().unwrap().number, 2);
            v.history.select(1);
            v.export(cx);
            v.history
                .selected()
                .unwrap()
                .document
                .export_html(palette())
        });
        assert!(cx.did_prompt_for_new_path());
        cx.simulate_new_path_selection(|_| Some(output.clone()));
        cx.run_until_parked();
        assert_eq!(fs::read_to_string(&output).unwrap(), expected);
        assert_eq!(fs::read_to_string(&file).unwrap(), "<p>Second</p>");
        fs::remove_dir_all(dir).unwrap();
    }

    #[gpui::test]
    fn reviewing_a_chat_card_during_an_update_preserves_both_versions(
        cx: &mut gpui::TestAppContext,
    ) {
        let canvas = cx.new(|cx| {
            ArtifactCanvas::new(
                target("One"),
                Memory::default(),
                None,
                Default::default(),
                Delivery::Agent,
                cx,
            )
        });
        cx.run_until_parked();
        canvas.update(cx, |canvas, cx| {
            canvas.publish(target("Two"), Delivery::Agent, cx)
        });
        cx.run_until_parked();
        canvas.update(cx, |canvas, cx| {
            canvas.publish(target("Three"), Delivery::Agent, cx);
            canvas.publish(target("One"), Delivery::Open, cx);
        });
        cx.run_until_parked();
        canvas.update(cx, |canvas, cx| {
            assert!(canvas.target.same_file(&target("Three")));
            assert_eq!(canvas.history.selected().unwrap().number, 1);
            canvas.select_version(3, cx);
            assert_eq!(
                canvas
                    .history
                    .selected()
                    .unwrap()
                    .document
                    .fragment
                    .as_ref(),
                "Three"
            );
        });
    }

    #[gpui::test]
    fn selecting_a_previous_chat_card_never_creates_a_duplicate_or_replaces_latest(
        cx: &mut gpui::TestAppContext,
    ) {
        let canvas = cx.new(|cx| {
            ArtifactCanvas::new(
                target("One"),
                Memory::default(),
                None,
                Default::default(),
                Delivery::Agent,
                cx,
            )
        });
        cx.run_until_parked();
        canvas.update(cx, |canvas, cx| {
            canvas.publish(target("Two"), Delivery::Agent, cx)
        });
        cx.run_until_parked();
        canvas.update(cx, |canvas, cx| {
            canvas.publish(target("One"), Delivery::Open, cx)
        });
        cx.run_until_parked();
        canvas.update(cx, |canvas, _| {
            assert_eq!(canvas.history.iter().len(), 2);
            assert_eq!(
                canvas
                    .history
                    .selected()
                    .unwrap()
                    .document
                    .fragment
                    .as_ref(),
                "One"
            );
            assert!(canvas.target.same_file(&target("Two")));
        });
    }
}
