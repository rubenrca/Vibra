//! A multiline macOS text client for a chat pane. GPUI lays out the text;
//! Cocoa exchanges UTF-16 ranges, while selections here use UTF-8 boundaries.
mod mentions;
pub use mentions::{Trigger, TriggerKind};

use crate::domain::chat::MAX_PROMPT_BYTES;
use crate::ui::theme::{colors, mix};
use gpui::{
    App, Bounds, ClipboardItem, Context, ElementInputHandler, EntityInputHandler, EventEmitter,
    FocusHandle, Focusable, HighlightStyle, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, Pixels, Point, Render, ScrollHandle, StyledText, TextLayout, UTF16Selection,
    Window, canvas, div, fill, point, prelude::*, px, size,
};
use std::{cell::RefCell, ops::Range, rc::Rc};
use unicode_segmentation::UnicodeSegmentation;

const LINE: f32 = 22.0;

#[derive(Clone, Default)]
struct Draft {
    text: String,
    anchor: usize,
    cursor: usize,
}

impl Draft {
    fn selection(&self) -> Range<usize> {
        self.anchor.min(self.cursor)..self.anchor.max(self.cursor)
    }
    fn move_to(&mut self, index: usize, extend: bool) {
        self.cursor = self.text.floor_char_boundary(index.min(self.text.len()));
        if !extend {
            self.anchor = self.cursor;
        }
    }
    fn utf16(&self, range: Range<usize>) -> Range<usize> {
        let offset = |n| self.text[..n].encode_utf16().count();
        offset(range.start)..offset(range.end)
    }
    fn utf8(&self, range: Range<usize>) -> Range<usize> {
        let offset = |n| {
            let mut count = 0;
            for (index, ch) in self.text.char_indices() {
                count += ch.len_utf16();
                if count > n {
                    return index;
                }
            }
            self.text.len()
        };
        offset(range.start)..offset(range.end.max(range.start))
    }
    fn adjacent(&self, forward: bool, word: bool, line: bool) -> usize {
        if forward {
            let suffix = &self.text[self.cursor..];
            self.cursor
                + if line {
                    suffix.find('\n').unwrap_or(suffix.len())
                } else if word {
                    suffix
                        .unicode_word_indices()
                        .next()
                        .map_or(suffix.len(), |(start, word)| start + word.len())
                } else {
                    suffix.graphemes(true).next().map_or(0, str::len)
                }
        } else {
            let prefix = &self.text[..self.cursor];
            if line {
                prefix.rfind('\n').map_or(0, |n| n + 1)
            } else if word {
                prefix
                    .unicode_word_indices()
                    .next_back()
                    .map_or(0, |(n, _)| n)
            } else {
                prefix
                    .grapheme_indices(true)
                    .next_back()
                    .map_or(0, |(n, _)| n)
            }
        }
    }
    fn replace(&mut self, range: Range<usize>, text: &str) {
        let end = range.start + text.len();
        self.text.replace_range(range, text);
        self.move_to(end, false);
    }
}

pub enum ComposerEvent {
    Submit,
    Cancel,
    Changed,
    CursorMoved,
    TooLong,
}

pub struct Composer {
    focus: FocusHandle,
    draft: Draft,
    marked: Option<Range<usize>>,
    layout: Rc<RefCell<Option<TextLayout>>>,
    scroll: ScrollHandle,
    reveal: bool,
    dragging: bool,
    undo: Vec<Draft>,
    redo: Vec<Draft>,
}

impl EventEmitter<ComposerEvent> for Composer {}

impl Focusable for Composer {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Composer {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            focus: cx.focus_handle(),
            draft: Draft::default(),
            marked: None,
            layout: Default::default(),
            scroll: ScrollHandle::new(),
            reveal: false,
            dragging: false,
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }
    pub fn text(&self) -> &str {
        &self.draft.text
    }

    pub fn trigger(&self) -> Option<Trigger> {
        if self.marked.is_some() || !self.draft.selection().is_empty() {
            return None;
        }
        Trigger::at(&self.draft.text, self.draft.cursor)
    }

    pub fn complete(&mut self, expected: &Trigger, value: &str, cx: &mut Context<Self>) -> bool {
        if self.trigger().as_ref() != Some(expected) {
            return false;
        }
        let rest = &self.draft.text[expected.range.end..];
        let space = if value.is_empty()
            || rest.starts_with(char::is_whitespace)
            || rest.starts_with([',', '.', ')', ']', '!', '?'])
        {
            ""
        } else {
            " "
        };
        self.replace(Some(expected.range.clone()), &format!("{value}{space}"), cx)
    }
    pub fn set_text(&mut self, text: String, cx: &mut Context<Self>) {
        self.draft = Draft {
            cursor: text.len(),
            anchor: text.len(),
            text,
        };
        self.undo.clear();
        self.redo.clear();
        self.marked = None;
        self.changed(cx);
    }
    /// Insert references at the caret as one undoable edit.
    pub fn insert_references(&mut self, references: &str, cx: &mut Context<Self>) {
        let range = self
            .marked
            .clone()
            .unwrap_or_else(|| self.draft.selection());
        let before = &self.draft.text[..range.start];
        let space = if before.is_empty() || before.ends_with(char::is_whitespace) {
            ""
        } else {
            " "
        };
        self.replace(Some(range), &format!("{space}{references} "), cx);
    }

    /// Preserve both the existing draft and its undo history when reusing a
    /// previous message or adding review feedback.
    pub fn append_text(&mut self, text: &str, cx: &mut Context<Self>) -> bool {
        let end = self.draft.text.len();
        let separator = if end == 0 { "" } else { "\n\n" };
        self.replace(Some(end..end), &format!("{separator}{text}"), cx)
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        self.reveal = true;
        cx.emit(ComposerEvent::Changed);
        cx.notify();
    }
    fn replace(&mut self, range: Option<Range<usize>>, text: &str, cx: &mut Context<Self>) -> bool {
        let selection = range
            .or_else(|| self.marked.clone())
            .unwrap_or_else(|| self.draft.selection());
        if self.draft.text.len() - selection.len() + text.len() > MAX_PROMPT_BYTES {
            cx.emit(ComposerEvent::TooLong);
            return false;
        }
        if self.marked.is_none() {
            if self.undo.len() >= 48 {
                self.undo.remove(0);
            }
            self.undo.push(self.draft.clone());
            self.redo.clear();
        }
        self.marked = None;
        self.draft.replace(selection, text);
        self.changed(cx);
        true
    }
    fn copy(&self, cx: &mut Context<Self>) {
        let selection = self.draft.selection();
        if !selection.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.draft.text[selection].to_owned(),
            ));
        }
    }
    fn paste(&mut self, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|clip| clip.text()) {
            self.replace(None, &text.replace("\r\n", "\n").replace('\r', "\n"), cx);
        }
    }
    fn key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let k = &event.keystroke;
        let m = k.modifiers;
        if self.marked.is_some() || (m.platform && m.alt) {
            return;
        }
        let command = m.platform;
        let selection = self.draft.selection();
        match k.key.as_str() {
            "a" if command && !m.shift => {
                self.draft.anchor = 0;
                self.draft.cursor = self.draft.text.len();
                cx.emit(ComposerEvent::CursorMoved);
            }
            "c" if command => self.copy(cx),
            "v" if command => self.paste(cx),
            "x" if command => {
                self.copy(cx);
                if !selection.is_empty() {
                    self.replace(None, "", cx);
                }
            }
            "z" if command => {
                let (from, to) = if m.shift {
                    (&mut self.redo, &mut self.undo)
                } else {
                    (&mut self.undo, &mut self.redo)
                };
                if let Some(previous) = from.pop() {
                    to.push(std::mem::replace(&mut self.draft, previous));
                    self.changed(cx);
                }
            }
            "enter" | "return" if m.shift || m.alt => {
                self.replace(None, "\n", cx);
            }
            "enter" | "return" => cx.emit(ComposerEvent::Submit),
            "escape" | "esc" => cx.emit(ComposerEvent::Cancel),
            "backspace" | "delete" => {
                if selection.is_empty() {
                    let next = self.draft.adjacent(k.key == "delete", m.alt, command);
                    self.draft.move_to(next, true);
                }
                if !self.draft.selection().is_empty() {
                    self.replace(None, "", cx);
                }
            }
            "left" | "right" => {
                let forward = k.key == "right";
                let index = if !m.shift && !selection.is_empty() && !command && !m.alt {
                    if forward {
                        selection.end
                    } else {
                        selection.start
                    }
                } else {
                    self.draft.adjacent(forward, m.alt, command)
                };
                self.draft.move_to(index, m.shift);
                cx.emit(ComposerEvent::CursorMoved);
            }
            "home" | "end" | "up" | "down" => {
                let down = matches!(k.key.as_str(), "end" | "down");
                let edge = if down { self.draft.text.len() } else { 0 };
                let index = if command || matches!(k.key.as_str(), "home" | "end") {
                    edge
                } else {
                    self.layout
                        .borrow()
                        .as_ref()
                        .and_then(|layout| {
                            let mut p = layout.position_for_index(self.draft.cursor)?;
                            p.y += px(if down { 1.5 * LINE } else { -0.5 * LINE });
                            Some(layout.index_for_position(p).unwrap_or_else(|n| n))
                        })
                        .unwrap_or(edge)
                };
                self.draft.move_to(index, m.shift);
                cx.emit(ComposerEvent::CursorMoved);
            }
            // All printable input, including dead keys, goes through Cocoa.
            _ => return,
        }
        self.reveal = true;
        cx.notify();
        cx.stop_propagation();
    }

    fn index(&self, p: Point<Pixels>) -> usize {
        self.layout
            .borrow()
            .as_ref()
            .map_or(0, |layout| {
                layout.index_for_position(p).unwrap_or_else(|n| n)
            })
            .min(self.draft.text.len())
    }
    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window);
        let index = self.index(event.position);
        self.draft.move_to(index, event.modifiers.shift);
        if event.click_count >= 3 {
            self.draft.anchor = 0;
            self.draft.cursor = self.draft.text.len();
        } else if event.click_count == 2
            && let Some((start, word)) = self
                .draft
                .text
                .unicode_word_indices()
                .find(|(n, word)| (*n..=*n + word.len()).contains(&index))
        {
            self.draft.anchor = start;
            self.draft.cursor = start + word.len();
        }
        self.dragging = event.click_count == 1;
        cx.emit(ComposerEvent::CursorMoved);
        cx.notify();
    }
}

impl EntityInputHandler for Composer {
    fn text_for_range(
        &mut self,
        r: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let bytes = self.draft.utf8(r);
        *actual = Some(self.draft.utf16(bytes.clone()));
        Some(self.draft.text[bytes].into())
    }
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.draft.utf16(self.draft.selection()),
            reversed: self.draft.cursor < self.draft.anchor,
        })
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.clone().map(|range| self.draft.utf16(range))
    }
    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.marked = None;
        cx.emit(ComposerEvent::CursorMoved);
        cx.notify();
    }
    fn replace_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.replace(r.map(|r| self.draft.utf8(r)), text, cx);
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = r
            .map(|r| self.draft.utf8(r))
            .or_else(|| self.marked.clone())
            .unwrap_or_else(|| self.draft.selection());
        let start = range.start;
        if !self.replace(Some(range), text, cx) {
            return;
        }
        self.marked = (!text.is_empty()).then_some(start..start + text.len());
        if let Some(selection) = selected {
            let offset = self.draft.text[..start].encode_utf16().count();
            let selected = self
                .draft
                .utf8(offset + selection.start..offset + selection.end);
            self.draft.anchor = selected.start;
            self.draft.cursor = selected.end;
        }
    }
    fn bounds_for_range(
        &mut self,
        r: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let pos = self
            .layout
            .borrow()
            .as_ref()
            .and_then(|l| l.position_for_index(self.draft.utf8(r).start))
            .unwrap_or(bounds.origin);
        Some(Bounds::new(pos, size(px(1.0), px(LINE))))
    }
    fn character_index_for_point(
        &mut self,
        p: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        Some(
            self.draft.text[..self.draft.text.floor_char_boundary(self.index(p))]
                .encode_utf16()
                .count(),
        )
    }
}

impl Render for Composer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let entity = cx.entity();
        let focused = self.focus.is_focused(window);
        let selection = self.draft.selection();
        let cursor = self.draft.cursor;
        let empty = self.draft.text.is_empty();
        let text = if empty {
            let width = self.scroll.bounds().size.width;
            if width > px(0.) && width < px(310.) {
                "Ask anything…".to_string()
            } else {
                "Ask anything. @ files, $ skills, / commands".to_string()
            }
        } else {
            format!("{}\u{200b}", self.draft.text)
        };
        let highlight = self
            .marked
            .clone()
            .or_else(|| (!selection.is_empty()).then_some(selection));
        let highlights = if let Some(range) = highlight {
            vec![(
                range,
                HighlightStyle {
                    background_color: Some(mix(colors().terminal, colors().accent, 0.33).into()),
                    ..Default::default()
                },
            )]
        } else {
            let style = HighlightStyle {
                color: Some(mix(colors().foreground, colors().accent, 0.65).into()),
                background_color: Some(mix(colors().terminal, colors().accent, 0.13).into()),
                ..Default::default()
            };
            mentions::reference_ranges(&self.draft.text)
                .into_iter()
                .map(|range| (range, style))
                .collect()
        };
        let text = StyledText::new(text).with_highlights(highlights);
        let layout = text.layout().clone();
        let last_layout = self.layout.clone();
        let scroll = self.scroll.clone();
        let reveal = std::mem::take(&mut self.reveal);
        div()
            .id("chat-draft")
            .relative()
            .w_full()
            .min_w(px(0.0))
            .flex_none()
            .key_context("ChatComposer")
            .track_focus(&self.focus)
            .cursor_text()
            .on_key_down(cx.listener(Self::key))
            .on_action(cx.listener(|this, _: &crate::CopyTerminal, _, cx| this.copy(cx)))
            .on_action(cx.listener(|this, _: &crate::PasteTerminal, _, cx| this.paste(cx)))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                if this.dragging && event.pressed_button == Some(MouseButton::Left) {
                    let index = this.index(event.position);
                    this.draft.move_to(index, true);
                    cx.emit(ComposerEvent::CursorMoved);
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.dragging = false),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.dragging = false),
            )
            .child(
                div()
                    .id("chat-draft-scroll")
                    .track_scroll(&self.scroll)
                    .overflow_y_scroll()
                    .min_h(px(46.0))
                    .max_h(px(132.0))
                    .w_full()
                    .text_size(px(14.5))
                    .line_height(px(LINE))
                    .when(empty, |field| field.truncate())
                    .text_color(if empty {
                        colors().subtle
                    } else {
                        colors().foreground
                    })
                    .child(text),
            )
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, cx| {
                        last_layout.replace(Some(layout.clone()));
                        window.handle_input(
                            &entity.read(cx).focus,
                            ElementInputHandler::new(bounds, entity.clone()),
                            cx,
                        );
                        if !focused {
                            return;
                        }
                        let Some(pos) = layout.position_for_index(cursor) else {
                            return;
                        };
                        if reveal {
                            let dy = if pos.y < bounds.top() {
                                bounds.top() - pos.y
                            } else if pos.y + px(LINE) > bounds.bottom() {
                                bounds.bottom() - pos.y - px(LINE)
                            } else {
                                px(0.0)
                            };
                            if dy != px(0.0) {
                                let mut offset = scroll.offset();
                                offset.y += dy;
                                scroll.set_offset(offset);
                                window.request_animation_frame();
                            }
                        }
                        if bounds.contains(&point(pos.x, pos.y + px(LINE / 2.0)))
                            && entity.read(cx).draft.selection().is_empty()
                        {
                            window.paint_quad(fill(
                                Bounds::new(
                                    point(pos.x, pos.y + px(2.0)),
                                    size(px(1.3), px(LINE - 4.0)),
                                ),
                                colors().foreground,
                            ));
                        }
                    },
                )
                .absolute()
                .inset_0(),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn composition_utf16_and_grapheme_motion_match_the_visible_text() {
        let mut d = Draft::default();
        d.replace(0..0, "café 🧑🏽‍💻");
        let index = d.adjacent(false, false, false);
        assert_eq!(&d.text[index..], "🧑🏽‍💻");
        let utf16 = d.utf16(index..d.cursor);
        assert_eq!(utf16.start, 5);
        assert_eq!(d.utf8(utf16), index..d.cursor);
        d.move_to(index, true);
        d.replace(d.selection(), "ok");
        assert_eq!(d.text, "café ok");
        assert_eq!(d.adjacent(false, true, false), "café ".len());
    }
}
