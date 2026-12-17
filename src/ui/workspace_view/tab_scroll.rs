//! Horizontal tab overflow. Only the tabs scroll, leaving the new session
//! button and both sidebar controls anchored outside the clipped region.

use gpui::{Context, Div, MouseButton, ScrollHandle, Stateful, Task, Window, prelude::*, px};
use std::time::Duration;

use super::{
    WorkspaceView,
    panes::{TAB_GAP, TAB_MAX_WIDTH},
    sidebar_tooltip,
    tabs::NavLocation,
    titlebar::{TITLEBAR_BUTTON_SIZE, titlebar_button, titlebar_icon},
};

pub(super) const END_WIDTH: f32 = 40.0;
const MIN_TAB_WIDTH: f32 = 128.0;

#[derive(Default)]
pub(super) struct TabScroll {
    pub(super) width: f32,
    pub(super) visible: f32,
    pub(super) handle: ScrollHandle,
    content: f32,
    edge_scroll: Option<(bool, Task<()>)>,
    last: Option<(Option<NavLocation>, usize, Option<usize>, f32)>,
}

impl TabScroll {
    pub(super) fn layout(
        &mut self,
        available: f32,
        count: usize,
        index: Option<usize>,
        location: Option<NavLocation>,
        dragging: bool,
    ) {
        let mut room = (available - END_WIDTH).max(0.0);
        if count as f32 * (MIN_TAB_WIDTH + TAB_GAP) > room + TAB_GAP {
            room = (room - 2.0 * TITLEBAR_BUTTON_SIZE).max(0.0);
        }
        // Use the largest number of whole tabs that fit between the arrows.
        // An integer pitch keeps the tiles on pixel boundaries even far along the strip.
        let capacity = ((room + TAB_GAP) / (MIN_TAB_WIDTH + TAB_GAP)).floor() as usize;
        let shown = capacity.max(1).min(count);
        let pitch = ((room + TAB_GAP) / shown.max(1) as f32)
            .floor()
            .clamp(MIN_TAB_WIDTH + TAB_GAP, TAB_MAX_WIDTH + TAB_GAP);
        self.width = pitch - TAB_GAP;
        self.content = (count as f32 * pitch - TAB_GAP).max(0.0);
        self.visible = (shown as f32 * pitch - TAB_GAP).clamp(0.0, room);
        if !dragging || !self.overflow() {
            self.edge_scroll = None;
        }

        // Preserve a manual scroll until selection or geometry changes. During
        // a drag the insertion gap follows the pointer, not the selected tab.
        let next = (!dragging).then_some((location, count, index, self.visible));
        let mut x = self.position();
        if self.last != next
            && !dragging
            && let Some(index) = index
        {
            x = (x / pitch).round() * pitch;
            let left = index as f32 * pitch;
            x = x.max(left + self.width - self.visible).min(left);
        }
        self.last = next;
        self.scroll_to(x);
    }

    pub(super) fn overflow(&self) -> bool {
        self.content > self.visible
    }

    fn position(&self) -> f32 {
        -f32::from(self.handle.offset().x)
    }

    fn scroll_to(&self, x: f32) {
        let mut offset = self.handle.offset();
        offset.x = px(-x.clamp(0.0, self.content - self.visible));
        self.handle.set_offset(offset);
    }

    fn can_step(&self, forward: bool) -> bool {
        if forward {
            self.position() < self.content - self.visible - 0.5
        } else {
            self.position() > 0.5
        }
    }

    fn step(&self, forward: bool) {
        let pitch = self.width + TAB_GAP;
        let current = self.position() / pitch;
        let next = if forward {
            current.floor() + 1.0
        } else {
            current.ceil() - 1.0
        };
        self.scroll_to(next * pitch);
    }
}

impl WorkspaceView {
    /// Hold a drag over either arrow to uncover destinations beyond the viewport.
    /// Leaving the button, releasing the mouse or hiding the arrows cancels the timer.
    pub(super) fn scroll_drag_edge(
        &mut self,
        direction: Option<bool>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.tab_scroll.edge_scroll.as_ref().map(|(dir, _)| *dir) == direction {
            return;
        }
        self.tab_scroll.edge_scroll = direction.map(|forward| {
            let task = cx.spawn_in(window, async move |this, cx| {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(280))
                        .await;
                    let more = this.update_in(cx, |this, _, cx| {
                        if !this.dragging_tab_or_pane(cx) || !this.tab_scroll.can_step(forward) {
                            return false;
                        }
                        this.tab_scroll.step(forward);
                        cx.notify();
                        true
                    });
                    if !matches!(more, Ok(true)) {
                        break;
                    }
                }
            });
            (forward, task)
        });
    }

    pub(super) fn tab_scroll_button(&self, forward: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let (id, label, icon) = if forward {
            (
                "tabs-forward",
                "Scroll tabs right",
                "chrome-icons/chevron-right.svg",
            )
        } else {
            (
                "tabs-back",
                "Scroll tabs left",
                "chrome-icons/chevron-left.svg",
            )
        };
        titlebar_button(id, self.tab_scroll.can_step(forward))
            .debug_selector(move || id.into())
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, _, cx| {
                this.tab_scroll.step(forward);
                cx.notify();
            }))
            .tooltip(move |_, cx| sidebar_tooltip(label, cx))
            .child(titlebar_icon(icon).size(px(13.0)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overflow_keeps_the_active_tab_visible_without_fighting_manual_scroll() {
        let mut tabs = TabScroll::default();
        tabs.layout(400.0, 10, Some(9), None, false);
        assert!(tabs.overflow());
        let end = tabs.content - tabs.visible;
        assert_eq!(tabs.position(), end);
        tabs.step(false);
        tabs.layout(400.0, 10, Some(9), None, false);
        assert_eq!(tabs.position(), end - tabs.width - TAB_GAP);
        tabs.layout(400.0, 10, Some(0), None, true);
        assert!(tabs.position() > 0.0);
        tabs.layout(400.0, 10, Some(0), None, false);
        assert_eq!(tabs.position(), 0.0);
        tabs.layout(500.0, 10, Some(9), None, false);
        assert_eq!(tabs.position(), tabs.content - tabs.visible);
        tabs.layout(500.0, 2, Some(1), None, false);
        assert!(!tabs.overflow());
        assert_eq!(tabs.position(), 0.0);
        assert!(tabs.content + END_WIDTH <= 500.0);
    }
}
