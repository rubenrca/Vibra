//! A single titlebar. Balance the two wings around the mode switch until
//! the document title or window controls need the space in a narrow split.
use super::{menu::Command, *};
use crate::ui::{
    theme::{content_on, frame, lift, mix},
    tiles::Tile,
};
use gpui::{FontWeight, MouseButton};
use std::cell::Cell;

#[derive(Clone, Copy)]
pub(super) struct Layout {
    pub width: f32,
    pub detached: bool,
}

impl Layout {
    pub fn new(window: &Window, pane_width: f32) -> Self {
        let detached = detached::is_artifact_window(window);
        Self {
            width: if detached {
                window.viewport_size().width.into()
            } else {
                pane_width
            },
            detached,
        }
    }

    pub fn side_by_side(self) -> bool {
        // Leave space for the 210 pt inspector and a phone-width document.
        self.width >= 210. + self.inset() * 3. + 392.
    }

    pub fn inset(self) -> f32 {
        if self.detached {
            10.
        } else if self.width >= 600. {
            12.
        } else if self.width >= 360. {
            8.
        } else if self.width >= 200. {
            6.
        } else {
            3.
        }
    }

    pub fn surface(self) -> gpui::Rgba {
        if self.detached {
            frame()
        } else {
            mix(frame(), colors().terminal, 0.42)
        }
    }

    pub fn modes(self) -> bool {
        self.width >= 244.
    }

    fn labels(self) -> bool {
        self.width >= if self.detached { 700. } else { 525. }
    }

    fn history(self) -> bool {
        self.detached || self.width >= 276.
    }

    fn quick(self) -> bool {
        self.detached || self.width >= 310.
    }

    fn peer(self) -> bool {
        self.width >= if self.detached { 460. } else { 205. }
    }

    fn dock_label(self) -> bool {
        self.width >= if self.detached { 540. } else { 620. }
    }

    fn leading_width(self, gutter: f32) -> f32 {
        if self.detached {
            gutter + if self.width >= 450. { 109. } else { 74. }
        } else if self.width >= 455. {
            122.
        } else if self.history() {
            62.
        } else {
            6.
        }
    }

    fn trailing_width(self) -> f32 {
        let actions =
            30. + if self.quick() { 32. } else { 0. } + if self.peer() { 32. } else { 0. };
        actions
            + if !self.detached && self.dock_label() {
                152.
            } else if self.dock_label() {
                132.
            } else if self.detached {
                52.
            } else {
                40.
            }
    }
}

fn control(id: &'static str, tooltip: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .debug_selector(move || id.to_owned())
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .size(px(30.))
        .rounded(px(7.))
        .cursor_pointer()
        .text_color(colors().muted)
        .tooltip(move |_, cx| sidebar_tooltip(tooltip, cx))
}

fn button(id: &'static str, tooltip: &'static str) -> Stateful<Div> {
    control(id, tooltip).hover(|d| d.bg(frame_hover()).text_color(colors().foreground))
}

fn icon(path: &'static str, size: f32) -> gpui::Svg {
    svg()
        .path(path)
        .size(px(size))
        .flex_none()
        .text_color(colors().muted)
}

impl ArtifactCanvas {
    pub(super) fn header(
        &self,
        layout: Layout,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut bar = div()
            .flex()
            .flex_none()
            .items_center()
            .w_full()
            .overflow_hidden()
            .h(px(if layout.detached {
                54.
            } else if layout.width >= 600. {
                48.
            } else {
                42.
            }))
            .when(layout.detached, |d| {
                d.window_control_area(gpui::WindowControlArea::Drag)
                    .on_mouse_down(MouseButton::Left, |event, window, cx| {
                        cx.stop_propagation();
                        if event.click_count == 2 {
                            window.titlebar_double_click();
                        } else {
                            crate::infrastructure::window::start_drag();
                        }
                    })
            });
        let gutter = if window.is_fullscreen() { 14. } else { 84. };
        let mut leading = div()
            .flex_1()
            .h_full()
            .flex()
            .items_center()
            .min_w(px(layout.leading_width(gutter)))
            .overflow_hidden();
        if layout.detached {
            let title = self
                .alias
                .clone()
                .unwrap_or_else(|| self.selected_title().to_owned());
            window.set_window_title(&format!("{title} — Vibra Artifacts"));
            let show_tile = layout.width >= 450.;
            leading = leading
                .pl(px(gutter))
                .pr(px(8.))
                .gap(px(9.))
                .when(show_tile, |d| d.child(Tile::ARTIFACT.render(23.)))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .flex()
                        .flex_col()
                        .items_start()
                        .child(
                            div()
                                .id("artifact-title")
                                .w_full()
                                .truncate()
                                .text_size(px(13.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(colors().foreground)
                                .child(title.clone())
                                .tooltip(move |_, cx| sidebar_tooltip(title.clone(), cx)),
                        )
                        .child(self.version_button(layout, cx)),
                );
        } else if layout.history() {
            leading = leading
                .pl(px(layout.inset()))
                .child(self.version_button(layout, cx));
        }
        bar = bar.child(leading);
        if layout.modes() && self.history.selected().is_some() {
            bar = bar.child(self.mode_switch(layout, cx));
        }
        bar.child(self.trailing(layout, cx))
    }

    fn version_button(&self, layout: Layout, cx: &mut Context<Self>) -> Div {
        let Some(r) = self.history.selected() else {
            return div().text_size(px(11.)).child(if self.failed.is_some() {
                "Unavailable"
            } else {
                "Opening…"
            });
        };
        let note = self
            .notice
            .filter(|n| n.in_title(layout))
            .map(Notice::label)
            .or(self.reading.is_some().then_some("Updating…"));
        let label = if let Some(note) = note {
            note.to_owned()
        } else if layout.detached || layout.width >= 380. {
            format!("Version {}", r.number)
        } else {
            format!("v{}", r.number)
        };
        let hint = note.unwrap_or("Version history");
        div()
            .max_w_full()
            .when(layout.detached, |d| {
                d.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            })
            .child(
                div()
                    .id("artifact-history")
                    .debug_selector(|| "artifact-history".into())
                    .flex()
                    .items_center()
                    .gap(px(3.))
                    .h(px(if layout.detached { 17. } else { 28. }))
                    .when(!layout.detached, |d| d.px(px(5.)).rounded(px(6.)))
                    .cursor_pointer()
                    .text_size(px(if layout.detached { 11. } else { 12. }))
                    .when(self.history_open || self.history.is_pinned(), |d| {
                        d.text_color(colors().accent)
                    })
                    .hover(move |d| {
                        let d = d.text_color(colors().foreground);
                        if layout.detached {
                            d
                        } else {
                            d.bg(frame_hover())
                        }
                    })
                    .when(!layout.detached && layout.width >= 455., |d| {
                        d.gap(px(5.)).child(icon("chrome-icons/history.svg", 15.))
                    })
                    .child(div().min_w(px(0.)).truncate().child(label))
                    .child(icon(
                        if self.history_open {
                            "chrome-icons/chevron-up.svg"
                        } else {
                            "chrome-icons/chevron-down.svg"
                        },
                        11.,
                    ))
                    .tooltip(move |_, cx| sidebar_tooltip(hint, cx))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.run_command(Command::History, layout, cx)
                    })),
            )
    }

    fn mode_switch(&self, layout: Layout, cx: &mut Context<Self>) -> Div {
        let base = layout.surface();
        let track = mix(
            base,
            colors().foreground,
            if colors().is_dark() { 0.065 } else { 0.075 },
        );
        let mut switch = div()
            .flex_none()
            .flex()
            .items_center()
            .p(px(3.))
            .rounded(px(10.))
            .bg(track)
            .when(layout.detached, |d| {
                d.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            });
        for (mode, command, id, label, hint, path, width) in [
            (
                Mode::Board,
                Command::Board,
                "artifact-board",
                "Board",
                "Design board · Pan, zoom and compare frames",
                "chrome-icons/artifact.svg",
                78.,
            ),
            (
                Mode::Preview,
                Command::Preview,
                "artifact-preview",
                "Preview",
                "Preview · Option-click an element to reference it",
                "chrome-icons/eye.svg",
                86.,
            ),
            (
                Mode::Code,
                Command::Code,
                "artifact-code",
                "Code",
                "View HTML source · Read only",
                "chrome-icons/code.svg",
                74.,
            ),
        ] {
            let active = self.mode == mode && (!self.history_open || layout.side_by_side());
            switch = switch.child(
                control(id, hint)
                    .h(px(26.))
                    .w(px(if layout.labels() { width } else { 34. }))
                    .gap(px(6.))
                    .text_size(px(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .when(active, |d| {
                        let selected = lift(track, 1.);
                        d.bg(selected).text_color(colors().foreground).shadow_sm()
                    })
                    .when(!active, |d| d.hover(|d| d.text_color(colors().foreground)))
                    .child(icon(path, 15.).when(active, |i| i.text_color(colors().foreground)))
                    .when(layout.labels(), |d| d.child(label))
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.run_command(command, layout, cx)),
                    ),
            );
        }
        switch
    }

    fn trailing(&self, layout: Layout, cx: &mut Context<Self>) -> Div {
        let mut tools = div()
            .flex()
            .gap(px(2.))
            .items_center()
            .when(layout.detached, |d| {
                d.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            });
        if layout.quick() && self.mode != Mode::Board && self.history.selected().is_some() {
            let (id, label, path, command) = if self.mode == Mode::Code {
                let copied = self.notice == Some(Notice::Copied);
                (
                    "artifact-copy",
                    "Copy HTML",
                    if copied {
                        "chrome-icons/check.svg"
                    } else {
                        "chrome-icons/copy.svg"
                    },
                    Command::Copy,
                )
            } else if self.phone {
                (
                    "artifact-phone",
                    "Fit to canvas",
                    "chrome-icons/desktop.svg",
                    Command::Phone,
                )
            } else {
                (
                    "artifact-phone",
                    "Preview at phone width (up to 390 px)",
                    "chrome-icons/phone.svg",
                    Command::Phone,
                )
            };
            tools = tools.child(
                button(id, label)
                    .when(self.phone && self.mode == Mode::Preview, |d| {
                        d.bg(frame_hover()).text_color(colors().accent)
                    })
                    .child(
                        icon(path, 16.).when(self.phone && self.mode == Mode::Preview, |i| {
                            i.text_color(colors().accent)
                        }),
                    )
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.run_command(command, layout, cx)),
                    ),
            );
        }
        if layout.peer() {
            let (id, hint, path) = if layout.detached {
                (
                    "artifact-split",
                    "Split beside agent (⌘D) · Shift-click to split below (⇧⌘D)",
                    "chrome-icons/split-view.svg",
                )
            } else {
                (
                    "artifact-agent",
                    "Go to agent (⇧⌘A)",
                    "chrome-icons/prompt.svg",
                )
            };
            tools = tools.child(
                button(id, hint)
                    .child(icon(path, 16.))
                    .on_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
                        cx.stop_propagation();
                        let command = if !layout.detached {
                            Command::Agent
                        } else if event.modifiers().shift {
                            Command::Below
                        } else {
                            Command::Beside
                        };
                        this.run_command(command, layout, cx);
                    })),
            );
        }
        let anchor = Rc::new(Cell::new(Bounds::default()));
        let measure = anchor.clone();
        tools = tools.child(
            button("artifact-more", "More actions")
                .relative()
                .child(icon("chrome-icons/ellipsis.svg", 16.))
                .child(
                    canvas(|_, _, _| (), move |bounds, _, _, _| measure.set(bounds))
                        .absolute()
                        .inset_0(),
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.show_menu(layout, anchor.get(), window, cx);
                })),
        );
        let placement = if layout.detached {
            let fill = colors().foreground;
            let ink = content_on(fill);
            control("artifact-dock", "Move to Vibra as a tab")
                .ml(px(6.))
                .w(px(if layout.dock_label() { 112. } else { 32. }))
                .gap(px(6.))
                .rounded(px(8.))
                .bg(fill)
                .text_color(ink)
                .text_size(px(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .hover(move |d| d.bg(mix(fill, frame(), 0.12)).text_color(ink))
                .child(icon("chrome-icons/move-to-tab.svg", 16.).text_color(ink))
                .when(layout.dock_label(), |d| d.child("Move to tab"))
        } else {
            let (id, hint, label, path) = if self.grouped {
                (
                    "artifact-to-tab",
                    "Move this pane to its own tab",
                    "Move to tab",
                    "chrome-icons/move-to-tab.svg",
                )
            } else {
                (
                    "artifact-split",
                    "Split beside agent · Shift-click to split below",
                    "Split with agent",
                    "chrome-icons/split-view.svg",
                )
            };
            button(id, hint)
                .gap(px(6.))
                .child(icon(path, 16.).text_color(colors().foreground))
                .when(layout.dock_label(), |d| {
                    d.ml(px(6.))
                        .w(px(if self.grouped { 111. } else { 130. }))
                        .bg(mix(layout.surface(), colors().foreground, 0.07))
                        .text_color(colors().foreground)
                        .text_size(px(12.))
                        .font_weight(FontWeight::MEDIUM)
                        .child(label)
                })
        };
        tools = tools.child(placement.on_click(cx.listener(
            move |this, event: &gpui::ClickEvent, _, cx| {
                cx.stop_propagation();
                let command = if layout.detached || this.grouped {
                    Command::Tab
                } else if event.modifiers().shift {
                    Command::Below
                } else {
                    Command::Beside
                };
                this.run_command(command, layout, cx);
            },
        )));
        div()
            .flex_1()
            .min_w(px(layout.trailing_width()))
            .flex()
            .justify_end()
            .pr(px(if layout.detached { 12. } else { layout.inset() }))
            .child(tools)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actions_fit_from_the_smallest_pane_through_all_toolbar_breakpoints() {
        for detached in [true, false] {
            for points in (if detached { 400 } else { 80 })..=1200 {
                let layout = Layout {
                    detached,
                    width: points as f32,
                };
                let modes = if !layout.modes() {
                    0.
                } else if layout.labels() {
                    78. + 86. + 74. + 6.
                } else {
                    34. * 3. + 6.
                };
                let required = layout.leading_width(84.) + modes + layout.trailing_width();
                assert!(
                    required <= layout.width - 2.,
                    "width={points} required={required}"
                );
                if layout.side_by_side() {
                    // Leave a usable document to the left of the inspector.
                    assert!(layout.width - 210. - 3. * layout.inset() >= 392.);
                }
            }
        }
    }
}
