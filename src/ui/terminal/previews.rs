//! Local fallback for agent CLIs that accept attachments without drawing
//! a thumbnail. These are previews of the user's input, never PTY output.
use super::*;
use crate::{
    infrastructure::images,
    ui::theme::{CONTROL_RADIUS, PANEL_RADIUS, frame_hover},
    ui::workspace_view::sidebar_tooltip,
};
use gpui::{AnyElement, ClipboardEntry, Div, ObjectFit, RenderImage, StyledImage, div, img, svg};

const MAX_PREVIEWS: usize = 6;
const WAIT_FOR_AGENT: Duration = Duration::from_millis(180);

#[derive(Default)]
pub(super) struct Previews {
    items: VecDeque<Item>,
    expanded: Option<Uuid>,
    native: Option<Arc<RenderImage>>,
    previous_graphics: Vec<u64>,
}

struct Item {
    id: Uuid,
    label: String,
    image: Option<Arc<RenderImage>>,
    _decode: Task<()>,
}

enum Input {
    Clipboard(Vec<u8>),
    Dropped(PathBuf),
}

impl Input {
    fn decode(self) -> Option<Arc<RenderImage>> {
        let bytes = match self {
            Self::Clipboard(bytes) => bytes,
            Self::Dropped(path) => images::dropped_bytes(&path)?,
        };
        let pixels = images::preview(&bytes)?;
        Some(Arc::new(RenderImage::new([image::Frame::new(pixels)])))
    }
}

fn release(item: Item, cx: &mut App) {
    if let Some(image) = item.image {
        cx.defer(move |cx| cx.drop_image(image, None));
    }
}

impl Previews {
    pub(super) fn clear(&mut self, cx: &mut App) {
        self.close_expanded(cx);
        self.previous_graphics.clear();
        for item in self.items.drain(..) {
            release(item, cx);
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.items.is_empty() && self.native.is_none()
    }

    #[cfg(test)]
    pub(super) fn loaded(&self) -> usize {
        self.items.iter().filter(|i| i.image.is_some()).count()
    }

    pub(super) fn close_expanded(&mut self, cx: &mut App) {
        self.expanded = None;
        if let Some(image) = self.native.take() {
            cx.defer(move |cx| cx.drop_image(image, None));
        }
    }

    pub(super) fn step(&mut self, forward: bool) {
        let Some(id) = self.expanded else { return };
        let ids: Vec<_> = self
            .items
            .iter()
            .filter(|i| i.image.is_some())
            .map(|i| i.id)
            .collect();
        if let Some(index) = ids.iter().position(|i| *i == id) {
            self.expanded =
                Some(ids[(index + if forward { 1 } else { ids.len() - 1 }) % ids.len()]);
        }
    }
}

impl TerminalView {
    pub(super) fn previewing(&self) -> bool {
        self.viewer.open() || self.previews.expanded.is_some() || self.previews.native.is_some()
    }

    pub(super) fn zoom_terminal_image(
        &mut self,
        at: gpui::Point<Pixels>,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(image) = self
            .render_cache
            .lock()
            .ok()
            .and_then(|cache| cache.textures.at(at))
        else {
            return false;
        };
        self.previews.native = Some(image);
        self.previews.expanded = None;
        cx.notify();
        true
    }

    pub(super) fn preview_clipboard(&mut self, item: ClipboardItem, cx: &mut Context<Self>) {
        if let Some(bytes) = item.into_entries().find_map(|entry| match entry {
            ClipboardEntry::Image(image) if image.bytes.len() <= images::MAX_FILE_BYTES => {
                Some(image.bytes)
            }
            _ => None,
        }) {
            self.enqueue_preview(Input::Clipboard(bytes), cx);
        }
    }

    /// Called only with quoted filenames from a user-initiated drag. The text
    /// sent to the PTY is exactly the same as for non-image drops.
    pub(crate) fn paste_drop(&mut self, text: String, paths: &[PathBuf], cx: &mut Context<Self>) {
        if self.previewing() {
            return;
        }
        if input::paste_requires_confirmation(&text) {
            self.request_paste(text, cx);
            return;
        }
        if !self.paste(&text, cx) {
            return;
        }
        self.reset_cursor_blink();
        if self.has_active_cli_agent() {
            for path in paths
                .iter()
                .filter(|path| images::preview_path(path))
                .take(MAX_PREVIEWS)
            {
                self.enqueue_preview(Input::Dropped(path.clone()), cx);
            }
        }
        cx.notify();
    }

    fn enqueue_preview(&mut self, input: Input, cx: &mut Context<Self>) {
        if self.previews.is_empty() {
            // Use the last painted frame. A fast CLI can already have drawn
            // a new thumbnail by the time we inspect the live PTY after paste.
            self.previews.previous_graphics = self
                .render_cache
                .lock()
                .ok()
                .map(|cache| cache.textures.generations())
                .unwrap_or_default();
        }
        self.previews.expanded = None;
        if self.previews.items.len() >= MAX_PREVIEWS
            && let Some(old) = self.previews.items.pop_front()
        {
            release(old, cx);
        }
        let label = match &input {
            Input::Clipboard(_) => "Clipboard image".to_string(),
            Input::Dropped(path) => path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
        };
        let id = Uuid::new_v4();
        let timer = cx.background_executor().timer(WAIT_FOR_AGENT);
        let decode = cx.spawn(async move |this, cx| {
            // A provider that drew its own image needs no duplicate or
            // additional decode. Neither route writes out a clipboard file.
            timer.await;
            let Ok(true) = this.update(cx, |terminal, cx| terminal.keep_local_previews(cx)) else {
                return;
            };
            let image = cx.background_spawn(async move { input.decode() }).await;
            let _ = this.update(cx, |terminal, cx| {
                let items = &mut terminal.previews.items;
                let Some(index) = items.iter().position(|item| item.id == id) else {
                    return;
                };
                if image.is_some() {
                    items[index].image = image;
                } else {
                    items.remove(index);
                }
                cx.notify();
            });
        });
        self.previews.items.push_back(Item {
            id,
            label,
            image: None,
            _decode: decode,
        });
    }

    fn keep_local_previews(&mut self, cx: &mut Context<Self>) -> bool {
        if self.previews.is_empty() {
            return false;
        }
        if self.snapshot().images.iter().any(|placement| {
            !self
                .previews
                .previous_graphics
                .contains(&placement.bitmap.generation)
        }) {
            self.previews.clear(cx);
            cx.notify();
            return false;
        }
        true
    }

    pub(super) fn preview_overlay(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.previews.native.is_none() && !self.keep_local_previews(cx) {
            return None;
        }
        let loaded = self
            .previews
            .items
            .iter()
            .filter_map(|item| item.image.as_ref().map(|image| (item, image.clone())))
            .collect::<Vec<_>>();
        let selected = self
            .previews
            .native
            .clone()
            .map(|image| ("Terminal image".to_owned(), image))
            .or_else(|| {
                loaded
                    .iter()
                    .enumerate()
                    .find(|(_, (item, _))| self.previews.expanded == Some(item.id))
                    .map(|(i, (item, image))| {
                        let label = if loaded.len() > 1 {
                            format!("{}   ·   {} of {}   ← →", item.label, i + 1, loaded.len())
                        } else {
                            item.label.clone()
                        };
                        (label, image.clone())
                    })
            });
        if let Some((label, image)) = selected {
            return Some(
                surface()
                    .id("terminal-image-expanded")
                    .debug_selector(|| "terminal-image-expanded".to_owned())
                    .inset_0()
                    .flex_col()
                    .gap(px(10.))
                    .p(px(14.))
                    .bg(gpui::rgba(0x08090be8))
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.previews.close_expanded(cx);
                        cx.stop_propagation();
                        cx.notify();
                    }))
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .text_size(px(12.))
                            .text_color(gpui::rgb(0xf4f4f4))
                            .child(div().flex_1().truncate().child(label))
                            .child("Esc")
                            .child(svg().path("chrome-icons/close.svg").size(px(14.))),
                    )
                    .child(
                        img(image)
                            .flex_1()
                            .min_h(px(0.))
                            .w_full()
                            .object_fit(ObjectFit::Contain),
                    )
                    .into_any_element(),
            );
        }
        if loaded.is_empty() {
            return None;
        }
        let width = self
            .last_terminal_bounds
            .map_or(500., |bounds| f32::from(bounds.size.width));
        let count = ((width - 54.) / 59.).floor().clamp(1., MAX_PREVIEWS as f32) as usize;
        let hidden = loaded.len().saturating_sub(count);
        Some(
            surface()
                .id("terminal-image-previews")
                .debug_selector(|| "terminal-image-previews".to_owned())
                .top(px(10.))
                .right(px(10.))
                .max_w(gpui::relative(0.94))
                .gap(px(5.))
                .p(px(5.))
                .rounded(px(PANEL_RADIUS))
                .border_1()
                .border_color(colors().border_subtle)
                .bg(colors().elevated)
                .shadow_md()
                .children(loaded.into_iter().skip(hidden).map(|(item, image)| {
                    let id = item.id;
                    div()
                        .id(SharedString::from(format!("preview-{id}")))
                        .debug_selector(move || format!("preview-{id}"))
                        .w(px(54.))
                        .h(px(44.))
                        .cursor_pointer()
                        .rounded(px(CONTROL_RADIUS))
                        .overflow_hidden()
                        .border_1()
                        .border_color(colors().border_subtle)
                        .bg(colors().terminal)
                        .hover(|s| s.border_color(colors().accent))
                        .tooltip(|_, cx| sidebar_tooltip("Enlarge image", cx))
                        .child(img(image).size_full().object_fit(ObjectFit::Contain))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.focus_handle.focus(window);
                            cx.emit(TerminalViewEvent::Activated {
                                session_id: this.session_id,
                            });
                            this.previews.expanded = Some(id);
                            cx.stop_propagation();
                            cx.notify();
                        }))
                }))
                .child(
                    div()
                        .id("dismiss-terminal-previews")
                        .tooltip(|_, cx| {
                            sidebar_tooltip("Hide previews. Attachments stay in the agent.", cx)
                        })
                        .flex_none()
                        .size(px(21.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .rounded(px(CONTROL_RADIUS))
                        .text_color(colors().muted)
                        .hover(|s| s.bg(frame_hover()).text_color(colors().foreground))
                        .child(svg().path("chrome-icons/close.svg").size(px(12.)))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.previews.clear(cx);
                            cx.stop_propagation();
                            cx.notify();
                        })),
                )
                .into_any_element(),
        )
    }
}

pub(super) fn surface() -> Div {
    div()
        .absolute()
        .occlude()
        .flex()
        .items_center()
        .justify_center()
        .overflow_hidden()
        .cursor_default()
        .font_family(".SystemUIFont")
        .font_weight(gpui::FontWeight::NORMAL)
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
        .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_mouse_move(|_, _, cx| cx.stop_propagation())
        .on_scroll_wheel(|_, _, cx| cx.stop_propagation())
}
