//! A verified hook or an explicit capability-checked publication may open
//! a canvas. Text and links printed by a TUI always require a click.
use super::*;
use crate::{
    domain::chat::visualize::MAX_BOARD_FRAMES,
    infrastructure::chat::visualize::{ArtifactTarget, Recovered, SessionBoard, VisualLookup},
    ports::terminal::TerminalAgentKindSource,
    ui::{
        theme::{CONTROL_RADIUS, frame_hover},
        visualization::{ArtifactSession, Delivery},
        workspace_view::{icon_button, sidebar_tooltip},
    },
};
use gpui::{AnyElement, PathPromptOptions, div, svg};
use std::sync::Weak;

#[derive(Default)]
pub(super) struct Viewer {
    last: Weak<TerminalSnapshot>,
    candidate: Option<Offer>,
    session: Option<Uuid>,
    board: Option<SessionBoard>,
    saved: Vec<ArtifactTarget>,
    pending: Vec<ArtifactTarget>,
    discovery: Option<Task<()>>,
    writer: Option<async_channel::Sender<ArtifactTarget>>,
    recovery: Option<(VisualLookup, Task<()>)>,
    missing: bool,
    completed: Option<ArtifactTarget>,
    pub(super) artifacts: ArtifactSession,
    dismissed: Option<Offer>,
    consumed: Option<Offer>,
}

impl Viewer {
    #[cfg(test)]
    pub(super) fn lookup_failed(&self) -> bool {
        self.recovery.is_none() && self.missing
    }

    pub(super) fn open(&self) -> bool {
        self.artifacts.open()
    }

    pub(super) fn close(&mut self, cx: &mut gpui::App) {
        self.dismissed = None;
        self.artifacts.collapse(cx);
    }

    // Without hooks a withheld result has the same text on every turn.
    // Avoid carrying a failed lookup, dismissal or in-flight lookup across
    // submissions. Keep the current canvas and its history intact.
    pub(super) fn submitted(&mut self) {
        self.recovery = None;
        self.missing = false;
        if self.session.is_none() {
            self.candidate = None;
            if matches!(self.dismissed, Some(Offer::Unavailable | Offer::ChooseFile)) {
                self.dismissed = None;
            }
            self.consumed = None;
        }
    }

    fn detect(&mut self, snapshot: &Arc<TerminalSnapshot>) {
        if self.last.ptr_eq(&Arc::downgrade(snapshot)) {
            return;
        }
        self.last = Arc::downgrade(snapshot);
        // The CLI may replace a valid reference with generic text before
        // drawing it. At the prompt, prefer the current turn's original
        // reference. Scrolling back should still offer older visible links.
        let detected = if snapshot.display_offset == 0
            && let Some(target) = &self.completed
        {
            Some(Offer::Preview(target.clone()))
        } else {
            candidate(snapshot)
        };
        // A shelf changes the row count. Do not immediately withdraw a
        // visible offer if that reflow pushed the link out of the viewport.
        if detected.is_some() || snapshot.display_offset != 0 || self.artifacts.open() {
            self.candidate = detected;
        }
        if self.candidate != Some(Offer::Unavailable) {
            if matches!(self.recovery, Some((VisualLookup::Artifact, _))) {
                self.recovery = None;
            }
            self.missing = false;
        }
        if self.candidate != self.consumed {
            self.consumed = None;
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Offer {
    Board,
    Preview(ArtifactTarget),
    Unavailable,
    ChooseFile,
}

fn candidate(snapshot: &TerminalSnapshot) -> Option<Offer> {
    // Screen detection is purely local. A placeholder can request a lookup
    // of this conversation only after the user clicks.
    let mut previous = None;
    let mut attempts = 24;
    for (index, row) in snapshot.lines.iter().enumerate().rev() {
        for (col, cell) in row.iter().enumerate().rev() {
            if cell.hidden || cell.wide_spacer {
                continue;
            }
            if let Some(uri) = cell.hyperlink.as_deref()
                && previous != Some(uri)
            {
                previous = Some(uri);
                if let Some(target) = ArtifactTarget::link(uri) {
                    return Some(Offer::Preview(target));
                }
            }
            // Avoid building a string for every row of a streaming TUI.
            if attempts == 0 {
                continue;
            }
            let prefix = match cell.text() {
                "\u{e200}" => "\u{e200}visualize",
                "f" => "file:///",
                ":" => "::codex-inline-vis",
                "V" => "Visualization",
                _ => continue,
            };
            if row[col..]
                .iter()
                .zip(prefix.chars())
                .all(|(cell, ch)| !cell.hidden && cell.text().starts_with(ch))
            {
                attempts -= 1;
                if let Some(offer) = text_offer(snapshot, index, col, prefix) {
                    return Some(offer);
                }
            }
        }
    }
    None
}

fn text_offer(
    snapshot: &TerminalSnapshot,
    index: usize,
    col: usize,
    prefix: &str,
) -> Option<Offer> {
    // The TUI can wrap a path halfway through a filename. Only accept
    // complete references, with the same root validation as an OSC 8 link.
    let mut line = String::new();
    for (i, row) in snapshot.lines[index..].iter().take(64).enumerate() {
        let start = if i == 0 {
            col
        } else {
            row.iter()
                .take(4)
                .take_while(|cell| cell.text() == " ")
                .count()
        };
        for (offset, cell) in row.iter().enumerate().skip(start) {
            if cell.wide_spacer {
                continue;
            }
            let text = cell.text();
            if cell.hidden || line.len() + text.len() > 8192 {
                return None;
            }
            line.push_str(text);
            if line.len() <= prefix.len() && !prefix.starts_with(&line) {
                return None;
            }
            if text.ends_with('\u{e201}') || line.starts_with(':') && text.ends_with('}') {
                let visual = crate::domain::chat::visualize::reference(&line)?;
                return Some(
                    ArtifactTarget::from_reference(visual)
                        .map_or(Offer::ChooseFile, Offer::Preview),
                );
            }
            if line.starts_with('f') {
                if text == " " {
                    break;
                }
                if line.ends_with(".html") {
                    if row
                        .get(offset + 1)
                        .is_some_and(|cell| !matches!(cell.text(), " " | ")" | "]" | ">" | "\""))
                    {
                        return None;
                    }
                    return ArtifactTarget::link(&line).map(Offer::Preview);
                }
            }
        }
        if line.starts_with('V') {
            const UNAVAILABLE: &str = "Visualization unavailable on this device.";
            line = line.split_whitespace().collect::<Vec<_>>().join(" ");
            if line.starts_with(UNAVAILABLE) {
                return Some(Offer::Unavailable);
            }
            if !UNAVAILABLE.starts_with(&line) {
                return None;
            }
            if UNAVAILABLE[line.len()..].starts_with(' ') {
                line.push(' ');
            }
        } else {
            line.truncate(line.trim_end().len());
        }
    }
    None
}

impl TerminalView {
    /// A direct `codex resume UUID` can precede any hook. Resolve the
    /// foreground process once, never by looking at its screen or title.
    pub(super) fn discover_board(&mut self, cx: &mut Context<Self>) {
        let Some(pid) = self.agent_presence_process_id else {
            return;
        };
        if !self.codex_foreground()
            || self.viewer.board.is_some()
            || self.viewer.discovery.is_some()
        {
            return;
        }
        let cwd = self.current_working_directory();
        self.viewer.discovery = Some(cx.spawn(async move |this, cx| {
            let found = cx
                .background_spawn(async move { SessionBoard::resumed(pid, cwd) })
                .await;
            let _ = this.update(cx, |view, cx| {
                view.viewer.discovery = None;
                if let Some(key) = found
                    && view.codex_foreground()
                    && view.agent_presence_process_id == Some(pid)
                    && view.viewer.session.is_none()
                    && view.viewer.board.is_none()
                    && key.cwd == view.current_working_directory()
                {
                    view.track_board(key, cx);
                }
            });
        }));
    }

    pub(crate) fn track_agent_board(
        &mut self,
        kind: AgentKind,
        thread: Uuid,
        cx: &mut Context<Self>,
    ) {
        if self.viewer.board.as_ref().is_some_and(|key| {
            key.kind == kind && key.thread == thread && key.cwd == self.current_working_directory()
        }) {
            return;
        }
        self.refresh_agent_presence(cx);
        if !self.agent_presence.as_ref().is_some_and(|p| {
            p.kind.eq_ignore_ascii_case(kind.display_name())
                && matches!(
                    p.kind_source,
                    TerminalAgentKindSource::Program | TerminalAgentKindSource::Process
                )
        }) {
            return;
        }
        if self.viewer.board.is_some() {
            self.viewer = Viewer::default();
            cx.notify();
        }
        if let Some(key) = SessionBoard::new(kind, thread, self.current_working_directory()) {
            self.track_board(key, cx);
        }
    }

    fn track_board(&mut self, key: SessionBoard, cx: &mut Context<Self>) {
        self.viewer.board = Some(key.clone());
        let (updates, receiver) = async_channel::bounded(MAX_BOARD_FRAMES);
        let (ready, restored) = async_channel::bounded(1);
        self.viewer.writer = Some(updates);
        let store = key.clone();
        cx.background_spawn(async move {
            let frames = store.load();
            let _ = ready.send(frames).await;
            store.record(receiver).await;
        })
        .detach();
        self.viewer.discovery = Some(cx.spawn(async move |this, cx| {
            let Ok(saved) = restored.recv().await else {
                return;
            };
            let _ = this.update(cx, |view, cx| {
                view.finish_board_load(&key, saved, cx);
            });
        }));
    }

    fn finish_board_load(
        &mut self,
        key: &SessionBoard,
        saved: Vec<ArtifactTarget>,
        cx: &mut Context<Self>,
    ) {
        if self.viewer.board.as_ref() != Some(key) {
            return;
        }
        self.viewer.discovery = None;
        if key.cwd != self.current_working_directory() {
            self.viewer = Viewer::default();
            cx.notify();
            return;
        }
        if !saved.is_empty() && self.viewer.artifacts.target(cx).is_none() {
            self.viewer.saved = saved;
            cx.notify();
        }
        for target in std::mem::take(&mut self.viewer.pending) {
            self.display_artifact(target, false, cx);
        }
    }

    pub(super) fn can_reopen_board(&self) -> bool {
        !self.viewer.saved.is_empty() && self.viewer.board.is_some()
    }

    fn reopen_board(&mut self, cx: &mut Context<Self>) {
        if self
            .viewer
            .board
            .as_ref()
            .is_none_or(|key| key.cwd != self.current_working_directory())
        {
            self.viewer.saved.clear();
            cx.notify();
            return;
        }
        self.viewer
            .artifacts
            .restore(&mut self.viewer.saved, None, None, cx);
        self.artifact_ready(cx);
    }

    pub(crate) fn publish_visual(
        &mut self,
        visual: crate::domain::chat::visualize::Visual,
        cx: &mut Context<Self>,
    ) {
        debug_assert!(visual.source.embedded());
        self.refresh_agent_presence(cx);
        self.viewer.recovery = None;
        self.viewer.completed = None;
        self.viewer.candidate = None;
        self.viewer.dismissed = None;
        self.viewer.missing = false;
        self.present_artifact(
            ArtifactTarget {
                thread: None,
                visual,
            },
            false,
            cx,
        );
    }

    pub(super) fn has_publication(&self, cx: &gpui::App) -> bool {
        self.viewer
            .artifacts
            .target(cx)
            .is_some_and(|t| t.visual.source.embedded())
    }

    pub(in crate::ui) fn mount_artifact(&self, window: &Window, cx: &mut Context<Self>) {
        if self.codex_foreground() || self.has_publication(cx) {
            self.viewer.artifacts.mount(self.session_id, window, cx);
        }
    }

    pub(super) fn toggle_artifact(
        &mut self,
        _: &crate::ToggleArtifact,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.viewer.dismissed = None;
        if self.viewer.artifacts.target(cx).is_none() {
            if self.can_reopen_board() {
                self.reopen_board(cx);
            } else if self.codex_foreground() {
                self.recover_visual(VisualLookup::Board, cx);
            }
            self.focus_handle.focus(window);
            return;
        }
        self.viewer.artifacts.reveal(cx);
        cx.emit(TerminalViewEvent::ArtifactReady {
            session_id: self.session_id,
        });
        self.focus_handle.focus(window);
        cx.notify();
    }

    pub(crate) fn set_codex_result(
        &mut self,
        session: Option<Uuid>,
        result: Option<ArtifactTarget>,
        cx: &mut Context<Self>,
    ) {
        if result.is_none()
            && self.viewer.completed.is_none()
            && self.viewer.session == session
            && session.is_some()
            && self.viewer.recovery.is_none()
            && !self.viewer.missing
        {
            return;
        }
        if result.is_some() || session.is_some() {
            self.refresh_agent_presence(cx);
            if !self.codex_foreground() {
                return;
            }
        }
        if session.is_none() {
            self.viewer = Viewer::default();
            cx.notify();
            return;
        }
        let owner = self
            .viewer
            .session
            .or_else(|| self.viewer.board.as_ref().map(|key| key.thread))
            .or_else(|| self.viewer.artifacts.target(cx).and_then(|t| t.thread));
        if owner.is_some() && owner != session {
            self.viewer = Viewer::default();
        }
        if let Some(thread) = session {
            self.track_agent_board(AgentKind::Codex, thread, cx);
        }
        self.viewer.session = session;
        self.viewer.recovery = None;
        self.viewer.missing = false;
        if let Some(target) = &result
            && target.thread == session
            && target.thread_file()
        {
            self.present_artifact(target.clone(), false, cx);
        }
        if result.is_some() {
            self.viewer.dismissed = None;
        }
        self.viewer.completed = result;
        self.viewer.candidate = None;
        self.viewer.last = Weak::new();
        cx.notify();
    }

    pub(super) fn codex_foreground(&self) -> bool {
        self.agent_presence.as_ref().is_some_and(|presence| {
            presence
                .kind
                .eq_ignore_ascii_case(AgentKind::Codex.display_name())
                && matches!(
                    presence.kind_source,
                    TerminalAgentKindSource::Process | TerminalAgentKindSource::Program
                )
        })
    }

    pub(super) fn open_visual_link(&mut self, uri: &str, cx: &mut Context<Self>) -> bool {
        if self.codex_foreground()
            && let Some(target) = ArtifactTarget::link(uri)
        {
            self.open_visual(target, cx);
            true
        } else {
            false
        }
    }

    pub(super) fn open_visual(&mut self, target: ArtifactTarget, cx: &mut Context<Self>) {
        self.present_artifact(target, true, cx);
    }

    fn present_artifact(&mut self, target: ArtifactTarget, manual: bool, cx: &mut Context<Self>) {
        if !manual
            && let Some(writer) = &self.viewer.writer
            && self
                .viewer
                .board
                .as_ref()
                .is_some_and(|key| key.cwd == self.current_working_directory())
        {
            let _ = writer.force_send(target.clone());
            // A hook can deliver multiple frames with the session ID before
            // the cold read finishes. Keep those updates after the saved set.
            if self.viewer.discovery.is_some() {
                if self.viewer.pending.len() == MAX_BOARD_FRAMES {
                    self.viewer.pending.remove(0);
                }
                self.viewer.pending.push(target);
                return;
            }
        }
        self.display_artifact(target, manual, cx);
    }

    fn display_artifact(&mut self, target: ArtifactTarget, manual: bool, cx: &mut Context<Self>) {
        if self.can_reopen_board()
            && self.viewer.board.as_ref().is_some_and(|key| {
                (!manual || target.thread == Some(key.thread))
                    && key.cwd == self.current_working_directory()
            })
        {
            self.viewer.artifacts.restore(
                &mut self.viewer.saved,
                Some(&target.visual.title),
                None,
                cx,
            );
        }
        self.viewer.artifacts.present(
            target,
            if manual {
                Delivery::Open
            } else {
                Delivery::Agent
            },
            None,
            cx,
        );
        self.artifact_ready(cx);
    }

    fn artifact_ready(&mut self, cx: &mut Context<Self>) {
        self.viewer.consumed.clone_from(&self.viewer.candidate);
        cx.emit(TerminalViewEvent::ArtifactReady {
            session_id: self.session_id,
        });
        self.hovered_hyperlink = None;
        cx.notify();
    }

    fn codex_session(&self) -> Option<Uuid> {
        self.viewer.session.or_else(|| {
            self.viewer
                .board
                .as_ref()
                .filter(|key| key.kind == AgentKind::Codex)
                .map(|key| key.thread)
        })
    }

    fn recover_visual(&mut self, lookup: VisualLookup, cx: &mut Context<Self>) {
        if self.viewer.recovery.is_some() || !self.codex_foreground() {
            return;
        }
        if self.can_reopen_board() && self.viewer.artifacts.target(cx).is_none() {
            self.reopen_board(cx);
            return;
        }
        let pid = self.agent_presence_process_id;
        let session = self.codex_session();
        let title = self.title.clone();
        let cwd = self.current_working_directory();
        self.viewer.missing = false;
        self.viewer.recovery = Some((
            lookup,
            cx.spawn(async move |this, cx| {
                let (result, dir, owner) = cx
                    .background_spawn(async move {
                        (lookup.resolve(session, pid, &title, &cwd), cwd, title)
                    })
                    .await;
                let _ = this.update(cx, |view, cx| {
                    view.viewer.recovery = None;
                    cx.notify();
                    if view.agent_presence_process_id != pid
                        || !view.codex_foreground()
                        || view.codex_session() != session
                        || (session.is_none() && view.title != owner)
                        || view.current_working_directory() != dir
                        || view.search_active
                        || view.previewing()
                    {
                        return;
                    }
                    view.accept_recovery(lookup, result, cx);
                });
            }),
        ));
        cx.notify();
    }

    fn accept_recovery(
        &mut self,
        lookup: VisualLookup,
        result: Option<Recovered>,
        cx: &mut Context<Self>,
    ) {
        match lookup {
            VisualLookup::Artifact
                if self.viewer.candidate != Some(Offer::Unavailable)
                    || self.viewer.dismissed == Some(Offer::Unavailable) =>
            {
                return;
            }
            VisualLookup::Board if self.viewer.artifacts.target(cx).is_some() => return,
            _ => {}
        }
        // A manual lookup is not a hook. It can open these frames, but
        // never changes the identity used for subsequent publications.
        self.viewer.missing = result.is_none() && self.viewer.candidate == Some(Offer::Unavailable);
        match result {
            Some(Recovered::Current(target)) => self.open_visual(target, cx),
            Some(Recovered::Board(mut frames)) => {
                self.viewer.saved.clear();
                self.viewer.artifacts.restore(&mut frames, None, None, cx);
                self.artifact_ready(cx);
            }
            None => {}
        }
    }

    fn choose_visual(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let owner = self.agent_presence_process_id;
        let session = self.viewer.session;
        let choice = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Preview HTML".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(mut paths))) = choice.await else {
                return;
            };
            let Some(path) = paths.pop() else { return };
            let _ = this.update_in(cx, |view, _, cx| {
                if view.agent_presence_process_id == owner
                    && view.viewer.session == session
                    && view.codex_foreground()
                    && !view.previewing()
                    && !view.search_active
                {
                    view.open_visual(ArtifactTarget::selected(path), cx);
                }
            });
        })
        .detach();
    }

    pub(super) fn artifact_layout(
        &mut self,
        terminal: impl IntoElement,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if !self.codex_foreground() && !self.has_publication(cx) && !self.can_reopen_board() {
            return terminal.into_any_element();
        }
        // Keep mouse and keyboard handlers on the actual terminal bounds.
        // No absolute positioning: even a manual offer has its own row.
        let Some(shelf) = self.artifact_shelf(cx) else {
            return terminal.into_any_element();
        };
        div()
            .size_full()
            .min_w(px(0.))
            .min_h(px(0.))
            .flex()
            .flex_col()
            .overflow_hidden()
            .child(div().flex_1().min_h(px(0.)).min_w(px(0.)).child(terminal))
            .child(shelf)
            .into_any_element()
    }

    fn artifact_shelf(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        // An authenticated delivery queued behind the index read is already
        // opening. A transient offer would resize the PTY twice.
        if !self.viewer.pending.is_empty() {
            return None;
        }
        if self.codex_foreground() {
            self.viewer.detect(&self.snapshot());
        }
        let current = self.viewer.artifacts.target(cx);
        let next = self.viewer.candidate.as_ref().filter(|offer| {
            if self.viewer.consumed.as_ref() == Some(*offer) {
                return false;
            }
            match offer {
                Offer::Preview(target) => !current.is_some_and(|c| c.same_file(target)),
                // A withheld URL following a hook delivery represents the
                // same item, not a second artifact waiting to be opened.
                _ => current.is_none() || self.codex_session().is_none(),
            }
        });
        let reopen = next.is_none() && !self.viewer.open();
        let offer = if self.can_reopen_board()
            && current.is_none()
            && !matches!(next, Some(Offer::Preview(target)) if !self.viewer.saved.iter().any(|t| t.same_file(target)))
        {
            Offer::Board
        } else if reopen {
            Offer::Preview(current?.clone())
        } else {
            next?.clone()
        };
        if self.viewer.dismissed.as_ref() == Some(&offer) {
            return None;
        }
        let retry = offer == Offer::Unavailable && self.viewer.missing;
        let target = offer.clone();
        let (action, title) = match &target {
            Offer::Board => ("Open board", self.viewer.saved.last()?.visual.title.clone()),
            Offer::Preview(target) if reopen && target.visual.canvas => {
                ("Open board", target.visual.title.clone())
            }
            Offer::Preview(target) => ("Open artifact", target.visual.title.clone()),
            Offer::Unavailable if retry => ("Try again", "Artifact unavailable".into()),
            Offer::Unavailable => (
                if self.viewer.recovery.is_some() {
                    "Finding artifact…"
                } else {
                    "Open artifact"
                },
                "From this conversation".into(),
            ),
            Offer::ChooseFile => ("Choose HTML file…", "Artifact unavailable".into()),
        };
        let id = self.session_id;
        Some(
            div()
                .flex_none()
                .w_full()
                .flex()
                .items_center()
                .h(px(34.))
                .border_t_1()
                .border_color(colors().border_subtle)
                .bg(colors().panel)
                .gap(px(5.))
                .px(px(6.))
                .text_size(px(12.))
                .text_color(colors().muted)
                .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                    window.prevent_default()
                })
                .child(
                    div()
                        .id("open-terminal-visual")
                        .debug_selector(move || format!("open-terminal-visual-{id}"))
                        .flex_1()
                        .min_w(px(0.))
                        .h(px(26.))
                        .px(px(7.))
                        .rounded(px(CONTROL_RADIUS))
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .gap(px(7.))
                        .hover(|s| s.bg(frame_hover()))
                        .child(
                            svg()
                                .path("chrome-icons/artifact.svg")
                                .size(px(14.))
                                .flex_none()
                                .text_color(colors().accent),
                        )
                        .child(div().flex_1().min_w(px(0.)).truncate().child(title))
                        .child(
                            div()
                                .truncate()
                                .text_color(colors().foreground)
                                .child(action),
                        )
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.focus_handle.focus(window);
                            match &target {
                                Offer::Board => this.reopen_board(cx),
                                Offer::Preview(_) if reopen => {
                                    this.toggle_artifact(&crate::ToggleArtifact, window, cx);
                                }
                                Offer::Preview(target) => this.open_visual(target.clone(), cx),
                                Offer::Unavailable => {
                                    this.recover_visual(VisualLookup::Artifact, cx)
                                }
                                Offer::ChooseFile => this.choose_visual(window, cx),
                            }
                            cx.stop_propagation();
                        })),
                )
                .when(retry, |d| {
                    d.child(
                        div()
                            .id("choose-terminal-visual")
                            .flex_none()
                            .h(px(26.))
                            .px(px(7.))
                            .flex()
                            .items_center()
                            .rounded(px(CONTROL_RADIUS))
                            .cursor_pointer()
                            .hover(|s| s.bg(frame_hover()))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.focus_handle.focus(window);
                                this.choose_visual(window, cx);
                                cx.stop_propagation();
                            }))
                            .child("Choose HTML file…"),
                    )
                })
                .child(
                    icon_button(
                        "dismiss-terminal-visual",
                        "chrome-icons/close.svg",
                        23.,
                        true,
                    )
                    .cursor_pointer()
                    .hover(|s| s.bg(frame_hover()))
                    .tooltip(|_, cx| sidebar_tooltip("Dismiss artifact", cx))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.viewer.recovery = None;
                        this.viewer.dismissed = Some(offer.clone());
                        cx.stop_propagation();
                        cx.notify();
                    })),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infrastructure::chat::visualize::home;

    fn saved_frame(title: &str) -> ArtifactTarget {
        ArtifactTarget {
            thread: None,
            visual: crate::domain::chat::visualize::Visual::embedded(
                "vibra-artifact",
                Some(title),
                "<p>Sample</p>",
            )
            .unwrap(),
        }
    }

    #[gpui::test]
    fn retrying_a_withheld_artifact_opens_the_board_without_reassigning_the_terminal(
        cx: &mut gpui::TestAppContext,
    ) {
        let terminal = cx.new(|cx| super::super::tests::agent_terminal("codex", cx));
        terminal.update(cx, |view, cx| {
            view.refresh_agent_presence(cx);
            view.viewer.detect(&Arc::new(screen(
                "Visualization unavailable on this device.",
                40,
            )));
            let request = VisualLookup::Artifact;
            view.accept_recovery(request, None, cx);
            assert!(view.viewer.lookup_failed());
            assert_eq!(view.viewer.candidate, Some(Offer::Unavailable));
            let previous = || {
                Some(Recovered::Board(vec![
                    saved_frame("First"),
                    saved_frame("Second"),
                ]))
            };
            view.viewer.dismissed = Some(Offer::Unavailable);
            view.accept_recovery(request, previous(), cx);
            assert!(!view.viewer.open(), "discard a dismissed late result");
            view.viewer.dismissed = None;
            view.accept_recovery(request, previous(), cx);
            assert!(!view.viewer.lookup_failed());
            assert_eq!(view.viewer.consumed, Some(Offer::Unavailable));
            assert!(view.viewer.open());
            assert_eq!(
                view.viewer.artifacts.target(cx),
                Some(&saved_frame("Second"))
            );
            assert!(view.codex_session().is_none() && view.viewer.writer.is_none());
        });
        cx.run_until_parked();
    }

    #[gpui::test]
    fn resumed_board_is_available_on_demand_and_never_crosses_threads(
        cx: &mut gpui::TestAppContext,
    ) {
        use super::super::tests::agent_terminal;
        let terminal = cx.new(|cx| agent_terminal("codex", cx));
        let thread = Uuid::parse_str("019b5750-7c72-7777-8050-07645fda4e5b").unwrap();
        let next = Uuid::parse_str("019b5750-7c72-7777-8050-07645fda4e5c").unwrap();
        terminal.update(cx, |view, cx| {
            view.set_codex_result(Some(thread), None, cx);
            let key = view.viewer.board.clone().unwrap();
            view.finish_board_load(&key, vec![saved_frame("A"), saved_frame("B")], cx);
            assert!(view.can_reopen_board());
            assert!(!view.viewer.open());
            assert!(view.viewer.artifacts.target(cx).is_none());
            view.viewer.submitted();
            view.set_codex_result(Some(thread), None, cx);
            assert!(view.can_reopen_board());
            view.reopen_board(cx);
            assert!(view.viewer.open());
            assert_eq!(view.viewer.artifacts.target(cx), Some(&saved_frame("B")));
            view.set_codex_result(Some(next), None, cx);
            view.finish_board_load(&key, vec![saved_frame("Late delivery")], cx);
            assert!(!view.can_reopen_board());
            assert!(view.viewer.artifacts.target(cx).is_none());
            let next_key = view.viewer.board.clone().unwrap();
            view.finish_board_load(&next_key, vec![saved_frame("Other")], cx);
            view.working_directory = "/another/project".into();
            view.reopen_board(cx);
            assert!(!view.viewer.open());
            assert!(!view.can_reopen_board());
        });
        cx.run_until_parked();
    }

    #[gpui::test]
    fn a_live_update_during_restore_stays_newest_and_does_not_open_an_old_session(
        cx: &mut gpui::TestAppContext,
    ) {
        let terminal = cx.new(|cx| super::super::tests::agent_terminal("claude", cx));
        terminal.update(cx, |view, cx| {
            view.track_agent_board(AgentKind::Claude, Uuid::new_v4(), cx);
            let key = view.viewer.board.clone().unwrap();
            view.publish_visual(saved_frame("New").visual, cx);
            assert_eq!(view.viewer.pending.len(), 1);
            view.finish_board_load(&key, vec![saved_frame("Previous")], cx);
            assert!(view.viewer.open());
            assert_eq!(view.viewer.artifacts.target(cx), Some(&saved_frame("New")));
            assert!(view.viewer.pending.is_empty());
            assert!(view.viewer.saved.is_empty());
            view.track_agent_board(AgentKind::Claude, Uuid::new_v4(), cx);
            assert!(view.viewer.artifacts.target(cx).is_none());
        });
        cx.run_until_parked();
    }

    fn screen(text: &str, width: usize) -> TerminalSnapshot {
        let mut lines = Vec::new();
        for line in text.lines() {
            let chars = line.chars().collect::<Vec<_>>();
            for row in chars.chunks(width) {
                let row_number = lines.len();
                let mut cells = (0..width)
                    .map(|col| TerminalCell::blank(row_number, col))
                    .collect::<Vec<_>>();
                for (column, ch) in row.iter().enumerate() {
                    cells[column] = TerminalCell::with_text(
                        row_number,
                        column,
                        &ch.to_string(),
                        TerminalRgb::new(200, 200, 200),
                        TerminalRgb::new(0, 0, 0),
                    );
                }
                lines.push(Arc::from(cells));
            }
        }
        TerminalSnapshot {
            columns: width,
            rows: lines.len(),
            lines,
            ..Default::default()
        }
    }

    #[test]
    fn wrapped_urls_directives_and_unicode_references_resolve_to_the_same_codex_file() {
        let uuid = "019b5750-7c72-7777-8050-07645fda4e5b";
        let path = format!(
            "{}/visualization-viewers/{uuid}/{uuid}/.codex-viewers/demo.html",
            home().unwrap().display()
        );
        let link = format!("file://{path}").replace(' ', "%20");
        let target = Offer::Preview(ArtifactTarget::link(&link).unwrap());
        for width in [18, 35, 63, 80, 182] {
            for text in [
                format!("Open this link {link}"),
                format!("::codex-inline-vis{{file=\"{path}\"}}"),
                format!(
                    "\u{e200}visualize\u{e202}{}\u{e201}",
                    serde_json::json!({"path":path})
                ),
            ] {
                assert_eq!(
                    candidate(&screen(&text, width)).as_ref(),
                    Some(&target),
                    "width {width}, {text}"
                );
            }
        }
        for text in [
            "file:///tmp/demo.html",
            "file://host/name.html",
            &format!("{link}.bak"),
            "Visualization unavailable elsewhere",
        ] {
            assert!(candidate(&screen(text, 180)).is_none());
        }
    }

    #[test]
    fn an_untrusted_reference_can_only_offer_the_manual_picker() {
        for reference in [
            "::codex-inline-vis{file=\"demo.html\"}",
            "\u{e200}visualize\u{e202}{\"path\":\"/tmp/other/demo.html\"}\u{e201}",
        ] {
            assert_eq!(candidate(&screen(reference, 36)), Some(Offer::ChooseFile));
        }
        assert!(candidate(&screen("::codex-inline-vis{file=\"bad.txt\"}", 40)).is_none());
    }

    #[test]
    fn repeated_withheld_results_without_hooks_get_an_independent_lookup() {
        const MESSAGE: &str = "Visualization unavailable on this device.";
        let mut viewer = Viewer::default();
        viewer.detect(&Arc::new(screen(MESSAGE, 80)));
        viewer.missing = true;
        viewer.dismissed = viewer.candidate.clone();
        viewer.consumed = viewer.candidate.clone();
        viewer.submitted();
        assert!(!viewer.lookup_failed());
        assert!(viewer.candidate.is_none());
        viewer.detect(&Arc::new(screen(MESSAGE, 80)));
        assert_eq!(viewer.candidate, Some(Offer::Unavailable));
        assert!(viewer.dismissed.is_none() && viewer.consumed.is_none());
    }

    #[test]
    fn a_withheld_link_offers_session_recovery_for_the_newest_visible_result() {
        const ABSENT: &str = "Visualization unavailable on this device.";
        for width in 10..61 {
            assert_eq!(
                candidate(&screen(ABSENT, width)),
                Some(Offer::Unavailable),
                "width {width}"
            );
        }
        let id = "019b5750-7c72-7777-8050-07645fda4e5b";
        let link = format!(
            "file://{}/visualization-viewers/{id}/{id}/.codex-viewers/demo.html",
            home().unwrap().display()
        );
        let mut frame = screen(&format!("Open an old result\n{ABSENT}"), 60);
        Arc::make_mut(&mut frame.lines[0])[0].set_hyperlink(Some(&link));
        assert_eq!(candidate(&frame), Some(Offer::Unavailable));
        Arc::make_mut(&mut frame.lines[1])[0].hidden = true;
        assert_eq!(
            candidate(&frame),
            Some(Offer::Preview(ArtifactTarget::link(&link).unwrap()))
        );
    }
}
