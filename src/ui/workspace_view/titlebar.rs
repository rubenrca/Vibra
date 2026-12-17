//! Stable window controls, workspace tabs and the editor command menu.

use std::sync::Arc;

use gpui::{
    AnyElement, Context, Div, MouseButton, SharedString, Stateful, Window, WindowControlArea, div,
    prelude::*, px, svg,
};

use crate::OpenIde;
use crate::infrastructure::editor::InstalledEditor;
use crate::ui::menu::{menu_heading, menu_hover, menu_panel};
use crate::ui::theme::{colors, frame_hover, frame_surface};

use super::{RightSidebarMode, TITLEBAR_HEIGHT, WorkspaceSection, sidebar_tooltip};

/// Room for the traffic lights: 14 px inset, three 14 px buttons, 20 px pitch.
const TRAFFIC_LIGHTS_INSET: f32 = 76.0;
pub(super) const TITLEBAR_BUTTON_SIZE: f32 = 24.0;
const TITLEBAR_ICON_SIZE: f32 = 16.0;
/// Leave the native traffic lights and a fixed gap on both sides of the strip.
const LEFT_GUTTER: f32 = TRAFFIC_LIGHTS_INSET + 10.0 + TITLEBAR_BUTTON_SIZE + 10.0;
const RIGHT_GUTTER: f32 = TITLEBAR_BUTTON_SIZE + 18.0;

/// Square icon button shared by every titlebar control so they line up.
pub(super) fn titlebar_button(id: &'static str, enabled: bool) -> Stateful<Div> {
    let button = div()
        .id(id)
        .size(px(TITLEBAR_BUTTON_SIZE))
        .flex_none()
        .rounded(px(6.0))
        .flex()
        .items_center()
        .justify_center()
        .text_color(colors().muted);
    if !enabled {
        return button.opacity(0.35);
    }
    button
        .group("titlebar-action")
        .cursor_pointer()
        .hover(|button| button.bg(frame_hover()).text_color(colors().foreground))
        .active(|button| button.opacity(0.8))
}

pub(super) fn titlebar_icon(path: &'static str) -> gpui::Svg {
    // GPUI SVGs require their own color; a parent div's color is not inherited.
    svg()
        .path(path)
        .size(px(TITLEBAR_ICON_SIZE))
        .flex_none()
        .text_color(colors().muted)
        .group_hover("titlebar-action", |icon| {
            icon.text_color(colors().foreground)
        })
}

impl super::WorkspaceView {
    pub(super) fn left_toggle(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        self.sidebar_button("toggle-left-sidebar", true, cx, |this, _, cx| {
            this.set_left_sidebar_visible(!this.settings.left_sidebar_visible, true, cx);
        })
    }

    pub(super) fn right_toggle(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        self.sidebar_button("toggle-right-sidebar", false, cx, |this, window, cx| {
            this.toggle_workspace_panel(window, cx);
        })
    }

    pub(super) fn titlebar(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if self.workspace_section == WorkspaceSection::Settings {
            return self.settings_titlebar();
        }
        // Keep the controls pinned to the window, but reserve the same
        // column widths used by the workspace throughout each animation.
        let (sidebar, inspector) = self.sidebar_widths();
        let left = LEFT_GUTTER.max(sidebar * self.left_sidebar_progress);
        let right = RIGHT_GUTTER.max(inspector * self.right_sidebar_progress);
        let bar = div()
            .h(px(TITLEBAR_HEIGHT))
            .w_full()
            .flex_none()
            .flex()
            .items_center()
            .bg(frame_surface())
            .window_control_area(WindowControlArea::Drag)
            .on_mouse_down(MouseButton::Left, |_, _, _| {
                crate::infrastructure::window::start_drag()
            })
            .child(
                div()
                    .w(px(left))
                    .h_full()
                    .flex_none()
                    .pl(px(TRAFFIC_LIGHTS_INSET + 10.0))
                    .flex()
                    .items_center()
                    .child(self.left_toggle(cx)),
            )
            .child(self.tab_bar(self.viewport_width - left - right, cx))
            .child(
                div()
                    .w(px(right))
                    .h_full()
                    .flex_none()
                    .flex()
                    .items_center()
                    .pl(px(8.0))
                    .pr(px(10.0))
                    .child(div().flex_1().min_w(px(0.0)))
                    .child(self.right_toggle(cx)),
            );
        bar.into_any_element()
    }

    /// Settings has no tabs or panels to toggle: the bar is all frame, and
    /// all of it moves the window. The page names itself on its card.
    fn settings_titlebar(&self) -> AnyElement {
        div()
            .h(px(TITLEBAR_HEIGHT))
            .w_full()
            .flex_none()
            .bg(frame_surface())
            .window_control_area(WindowControlArea::Drag)
            .on_mouse_down(MouseButton::Left, |_, _, _| {
                crate::infrastructure::window::start_drag();
            })
            .into_any_element()
    }

    /// Local navigation belongs to the inspector, below the window bar.
    pub(super) fn inspector_tabs(&self, cx: &mut Context<Self>) -> AnyElement {
        let count = self.diff_view.read(cx).change_summary().0;
        let items = [
            (RightSidebarMode::Files, "Files", "chrome-icons/files.svg"),
            (
                RightSidebarMode::Diff,
                "Changes",
                "chrome-icons/git-branch.svg",
            ),
        ];
        div()
            .debug_selector(|| "inspector-modes".into())
            .w_full()
            .h(px(crate::ui::theme::TOOL_HEADER_HEIGHT))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(8.0))
            .px(px(12.0))
            .border_b_1()
            .border_color(colors().border_subtle)
            .children(items.into_iter().map(|(mode, label, icon)| {
                let selected = self.right_sidebar_mode == mode;
                let id = match mode {
                    RightSidebarMode::Files => "utility-mode-Files",
                    RightSidebarMode::Diff => "utility-mode-Changes",
                };
                super::chrome::navigation_tab(id, label, Some(icon), selected)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.set_right_sidebar_mode(mode, cx);
                        this.focus_selected_terminal(window, cx);
                    }))
                    .when(mode == RightSidebarMode::Diff && count > 0, |tab| {
                        tab.child(
                            div()
                                .h(px(16.0))
                                .px(px(5.0))
                                .flex()
                                .items_center()
                                .rounded(px(crate::ui::theme::SMALL_CONTROL_RADIUS))
                                .text_size(px(10.5))
                                .text_color(colors().muted)
                                .bg(frame_hover())
                                .child(count.to_string()),
                        )
                    })
            }))
            .when(
                self.right_sidebar_mode == RightSidebarMode::Diff && self.has_project_context(),
                |row| {
                    row.child(div().flex_1()).child(
                        titlebar_button("inspector-refresh", true)
                            .debug_selector(|| "inspector-refresh".into())
                            .tooltip(|_, cx| sidebar_tooltip("Refresh changes and history", cx))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.diff_view.update(cx, |view, cx| view.refresh_now(cx));
                            }))
                            .child(titlebar_icon("chrome-icons/refresh.svg").size(px(14.0))),
                    )
                },
            )
            .into_any_element()
    }

    pub(super) fn sidebar_button(
        &self,
        id: &'static str,
        left: bool,
        cx: &mut Context<Self>,
        on_click: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        let open = if left {
            self.settings.left_sidebar_visible
        } else {
            self.right_sidebar_allowed() && self.settings.right_sidebar_visible
        };
        let icon = if left {
            "chrome-icons/panel-left.svg"
        } else {
            "chrome-icons/panel-right.svg"
        };
        let label = match (left, open) {
            (true, true) => "Hide sidebar · ⌘B",
            (true, false) => "Show sidebar · ⌘B",
            (false, true) => "Hide right panel · ⌥⌘B",
            (false, false) => "Show right panel · ⌥⌘B",
        };
        titlebar_button(id, true)
            .debug_selector(move || id.into())
            .text_color(if open {
                colors().muted
            } else {
                colors().subtle
            })
            .tooltip(move |_, cx| sidebar_tooltip(label, cx))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, window, cx| on_click(this, window, cx)))
            .child(titlebar_icon(icon).size(px(16.0)).text_color(if open {
                colors().muted
            } else {
                colors().subtle
            }))
    }

    /// The command menu marks the last chosen editor.
    fn preferred_editor(&self) -> Option<InstalledEditor> {
        self.settings
            .preferred_editor
            .as_deref()
            .and_then(crate::infrastructure::editor::supported_editor)
    }

    /// Load editor icons only when the command menu is opened.
    pub(super) fn load_editor_icon(&mut self, bundle_identifier: &'static str) {
        if self.ide_icons.contains_key(bundle_identifier) {
            return;
        }
        if let Some(png) = crate::infrastructure::editor::editor_icon_png(bundle_identifier) {
            self.ide_icons.insert(
                bundle_identifier,
                Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Png, png)),
            );
        }
    }

    pub(super) fn ide_menu_overlay(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.ide_menu_open.then(|| {
            let preferred = self
                .preferred_editor()
                .map(|editor| editor.bundle_identifier);
            div()
                .absolute()
                .inset_0()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.ide_menu_open = false;
                        cx.notify();
                    }),
                )
                .child(
                    menu_panel()
                        .id("ide-menu")
                        .absolute()
                        .top(px(TITLEBAR_HEIGHT + 2.0))
                        .right(px(10.0))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(menu_heading("Open folder in"))
                        .when(self.ide_discovering, |menu| {
                            menu.child(
                                div()
                                    .h(px(28.0))
                                    .px(px(8.0))
                                    .flex()
                                    .items_center()
                                    .text_color(colors().muted)
                                    .child("Finding editors…"),
                            )
                        })
                        .children(self.installed_editors.clone().into_iter().enumerate().map(
                            |(index, editor)| {
                                let label = editor.name;
                                let remembered = preferred == Some(editor.bundle_identifier);
                                let icon = self.ide_icons.get(editor.bundle_identifier).cloned();
                                let icon = match icon {
                                    Some(icon) => gpui::img(icon).size(px(18.0)).into_any_element(),
                                    None => svg()
                                        .path("chrome-icons/open-external.svg")
                                        .size(px(15.0))
                                        .text_color(colors().muted)
                                        .into_any_element(),
                                };
                                div()
                                    .id(SharedString::from(format!("ide-menu-item-{index}")))
                                    .h(px(30.0))
                                    .px(px(8.0))
                                    .rounded(px(6.0))
                                    .flex()
                                    .items_center()
                                    .gap(px(10.0))
                                    .cursor_pointer()
                                    .text_color(colors().foreground)
                                    .hover(|item| item.bg(menu_hover()))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.remember_editor(&editor, cx);
                                        this.open_with_editor(editor.clone(), cx);
                                    }))
                                    .child(
                                        div()
                                            .size(px(18.0))
                                            .flex_none()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(icon),
                                    )
                                    .child(div().flex_1().min_w(px(0.0)).truncate().child(label))
                                    .when(remembered, |item| {
                                        item.child(
                                            svg()
                                                .path("chrome-icons/check.svg")
                                                .size(px(14.0))
                                                .flex_none()
                                                .text_color(colors().accent),
                                        )
                                    })
                            },
                        )),
                )
                .into_any_element()
        })
    }

    pub(super) fn open_ide(&mut self, _: &OpenIde, _: &mut Window, cx: &mut Context<Self>) {
        if self.ide_menu_open {
            self.ide_menu_open = false;
            cx.notify();
            return;
        }
        self.ide_menu_open = true;
        self.context_menu = None;
        if self.ide_discovering {
            cx.notify();
            return;
        }
        self.installed_editors.clear();
        self.ide_discovering = true;
        let discovery =
            cx.background_spawn(async { crate::infrastructure::editor::installed_editors() });
        self._open_ide_task = Some(cx.spawn(async move |this, cx| {
            let editors = discovery.await;
            let _ = this.update(cx, |this, cx| {
                this.ide_discovering = false;
                if editors.is_empty() && this.ide_menu_open {
                    this.ide_menu_open = false;
                    this.persistence_error = Some(
                        concat!(
                            "No compatible IDE found. Install Cursor, VS Code, Windsurf, ",
                            "Zed, Xcode, Sublime Text, or VSCodium"
                        )
                        .into(),
                    );
                }
                for editor in &editors {
                    this.load_editor_icon(editor.bundle_identifier);
                }
                this.installed_editors = editors;
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Keep the last selection checked in the menu.
    fn remember_editor(&mut self, editor: &InstalledEditor, cx: &mut Context<Self>) {
        if self.settings.preferred_editor.as_deref() == Some(editor.bundle_identifier) {
            return;
        }
        self.settings.preferred_editor = Some(editor.bundle_identifier.to_owned());
        self.persist_settings(cx);
    }

    pub(super) fn open_with_editor(&mut self, editor: InstalledEditor, cx: &mut Context<Self>) {
        self.ide_menu_open = false;
        let path = self.selected_live_cwd(cx);
        let launch = cx.background_spawn(async move {
            crate::infrastructure::editor::open_in_editor(&path, &editor)
        });
        self._open_ide_task = Some(cx.spawn(async move |this, cx| {
            let result = launch.await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(()) => {
                        if this.persistence_error.as_ref().is_some_and(|error| {
                            error.to_string().starts_with("Could not open the IDE:")
                        }) {
                            this.persistence_error = None;
                        }
                    }
                    Err(error) => {
                        this.persistence_error =
                            Some(format!("Could not open the IDE: {error}").into());
                    }
                }
                cx.notify();
            });
        }));
    }
}
