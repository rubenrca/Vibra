//! A terminal is not a trusted HTML transport. A Codex link can offer a
//! preview, but opening it is always an explicit action. Recover a missing
//! link from the matching Codex conversation before offering a file picker.
use super::*;
use crate::{
    infrastructure::chat::visualize::{TerminalTarget, recover_terminal_result},
    ports::terminal::TerminalAgentKindSource,
    ui::{
        theme::{CONTROL_RADIUS, frame_hover},
        visualization::{Memory, Visualization},
        workspace_view::{icon_button, sidebar_tooltip},
    },
};
use gpui::{AnyElement, PathPromptOptions, div, svg};
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    sync::Weak,
};

#[derive(Default)]
pub(super) struct Viewer {
    last: Weak<TerminalSnapshot>,
    candidate: Option<Offer>,
    session: Option<Uuid>,
    recovery: Option<Task<()>>,
    missing: bool,
    completed: Option<TerminalTarget>,
    active: Option<TerminalTarget>,
    dismissed: Option<Offer>,
    pub(super) memory: Memory,
}

impl Viewer {
    #[cfg(test)]
    pub(super) fn lookup_failed(&self) -> bool {
        self.recovery.is_none() && self.missing
    }

    pub(super) fn open(&self) -> bool {
        self.active.is_some()
    }

    pub(super) fn close(&mut self) {
        self.active = None;
    }

    fn detect(&mut self, snapshot: &Arc<TerminalSnapshot>) {
        if self.last.ptr_eq(&Arc::downgrade(snapshot)) {
            return;
        }
        self.last = Arc::downgrade(snapshot);
        // The CLI may replace a valid reference with generic text before
        // drawing it. At the prompt, prefer the current turn's original
        // reference. Scrolling back should still offer older visible links.
        self.candidate = if snapshot.display_offset == 0
            && let Some(target) = &self.completed
        {
            Some(Offer::Preview(target.clone()))
        } else {
            candidate(snapshot)
        };
        if self.candidate != Some(Offer::Unavailable) {
            self.recovery = None;
            self.missing = false;
        }
        if self.candidate != self.dismissed {
            self.dismissed = None;
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Offer {
    Preview(TerminalTarget),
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
                if let Some(target) = TerminalTarget::link(uri) {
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
                    TerminalTarget::from_reference(visual)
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
                    return TerminalTarget::link(&line).map(Offer::Preview);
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
    pub(crate) fn set_codex_result(
        &mut self,
        session: Option<Uuid>,
        result: Option<TerminalTarget>,
        cx: &mut Context<Self>,
    ) {
        if result.is_none()
            && self.viewer.completed.is_none()
            && self.viewer.session == session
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
        self.viewer.session = session;
        self.viewer.recovery = None;
        self.viewer.missing = false;
        self.viewer.completed = result;
        self.viewer.last = Weak::new();
        self.viewer.dismissed = None;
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
            && let Some(target) = TerminalTarget::link(uri)
        {
            self.open_visual(target, cx);
            true
        } else {
            false
        }
    }

    fn open_visual(&mut self, target: TerminalTarget, cx: &mut Context<Self>) {
        self.viewer.active = Some(target);
        self.hovered_hyperlink = None;
        self.marked_text.clear();
        cx.notify();
    }

    fn recover_visual(&mut self, cx: &mut Context<Self>) {
        if self.viewer.recovery.is_some() || !self.codex_foreground() {
            return;
        }
        let Some(pid) = self.agent_presence_process_id else {
            self.viewer.missing = true;
            cx.notify();
            return;
        };
        let session = self.viewer.session;
        let title = self.title.clone();
        let cwd = self.current_working_directory();
        self.viewer.recovery = Some(cx.spawn(async move |this, cx| {
            let (target, dir, owner) = cx
                .background_spawn(async move {
                    let target = recover_terminal_result(session, pid, &title, &cwd);
                    (target, cwd, title)
                })
                .await;
            let _ = this.update(cx, |view, cx| {
                view.viewer.recovery = None;
                cx.notify();
                if view.agent_presence_process_id != Some(pid)
                    || !view.codex_foreground()
                    || view.title != owner
                    || view.current_working_directory() != dir
                    || view.viewer.candidate != Some(Offer::Unavailable)
                    || view.viewer.dismissed.is_some()
                    || view.search_active
                    || view.previewing()
                {
                    return;
                }
                if let Some(target) = target {
                    view.viewer.completed = Some(target.clone());
                    view.viewer.last = Weak::new();
                    view.open_visual(target, cx);
                } else {
                    view.viewer.missing = true;
                }
            });
        }));
        cx.notify();
    }

    fn choose_visual(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let owner = self.agent_presence_process_id;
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
                    && view.codex_foreground()
                    && !view.previewing()
                    && !view.search_active
                {
                    view.open_visual(TerminalTarget::selected(path), cx);
                }
            });
        })
        .detach();
    }

    pub(super) fn visual_overlay(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.codex_foreground() {
            return None;
        }
        if let Some(target) = &self.viewer.active {
            let terminal = cx.weak_entity();
            let mut key = DefaultHasher::new();
            (target.thread, &target.visual.source).hash(&mut key);
            let id = format!("terminal-visual-{}-{:x}", self.session_id, key.finish());
            return Some(
                previews::surface()
                    .inset_0()
                    .bg(colors().terminal)
                    .p(px(8.))
                    .child(Visualization::terminal(
                        id,
                        target.visual.clone(),
                        target.thread,
                        self.viewer.memory.clone(),
                        move |window, cx| {
                            let _ = terminal.update(cx, |terminal, cx| {
                                terminal.viewer.close();
                                terminal.focus_handle.focus(window);
                                cx.notify();
                            });
                        },
                    ))
                    .into_any_element(),
            );
        }
        self.viewer.detect(&self.snapshot());
        let target = self.viewer.candidate.as_ref()?.clone();
        if self.viewer.dismissed.as_ref() == Some(&target) || !self.previews.is_empty() {
            return None;
        }
        let target = if target == Offer::Unavailable && self.viewer.missing {
            Offer::ChooseFile
        } else {
            target
        };
        let (action, hint) = match &target {
            Offer::Preview(target) => (
                "View visualization",
                format!("Preview {} in this terminal", target.visual.title),
            ),
            Offer::Unavailable => (
                if self.viewer.recovery.is_some() { "Finding visualization…" } else { "View visualization" },
                "Find this conversation’s latest visualization and open it here".into(),
            ),
            Offer::ChooseFile => (
                "Choose HTML file…",
                "Could not verify the Codex file. Choose the original HTML fragment to preview it here.".into(),
            ),
        };
        let id = self.session_id;
        Some(
            previews::surface()
                .top(px(10.))
                .right(px(10.))
                .rounded(px(CONTROL_RADIUS))
                .border_1()
                .border_color(colors().border_subtle)
                .bg(colors().elevated)
                .shadow_sm()
                .p(px(3.))
                .max_w(gpui::relative(0.93))
                .child(
                    div()
                        .id("open-terminal-visual")
                        .debug_selector(move || format!("open-terminal-visual-{id}"))
                        .min_w(px(0.))
                        .h(px(25.))
                        .px(px(6.))
                        .rounded(px(5.))
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .text_size(px(12.))
                        .text_color(colors().foreground)
                        .hover(|s| s.bg(frame_hover()))
                        .tooltip(move |_, cx| sidebar_tooltip(hint.clone(), cx))
                        .child(
                            svg()
                                .path("chrome-icons/sparkles.svg")
                                .size(px(14.))
                                .flex_none(),
                        )
                        .child(div().min_w(px(0.)).truncate().child(action))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.focus_handle.focus(window);
                            match &target {
                                Offer::Preview(target) => this.open_visual(target.clone(), cx),
                                Offer::Unavailable => this.recover_visual(cx),
                                Offer::ChooseFile => this.choose_visual(window, cx),
                            }
                            cx.stop_propagation();
                        })),
                )
                .child(
                    icon_button(
                        "dismiss-terminal-visual",
                        "chrome-icons/close.svg",
                        23.,
                        true,
                    )
                    .cursor_pointer()
                    .hover(|s| s.bg(frame_hover()))
                    .tooltip(|_, cx| sidebar_tooltip("Dismiss preview", cx))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.viewer.recovery = None;
                        this.viewer.dismissed.clone_from(&this.viewer.candidate);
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
        let target = Offer::Preview(TerminalTarget::link(&link).unwrap());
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
            Some(Offer::Preview(TerminalTarget::link(&link).unwrap()))
        );
    }
}
