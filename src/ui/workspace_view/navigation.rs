//! Global navigation and the project-scoped workspace rail.

use gpui::{
    AnyElement, Context, Div, DragMoveEvent, MouseButton, MouseDownEvent, Pixels, SharedString,
    Stateful, Window, div, prelude::*, px, svg,
};
use uuid::Uuid;

use crate::infrastructure::settings::{MAX_AGENTS_PANEL_HEIGHT, MIN_AGENTS_PANEL_HEIGHT};
use crate::ui::theme::{colors, frame_hover};

use super::chrome::SIDEBAR_ROW_INSET;

use super::{
    ContextMenuKind, PaletteMode, RightSidebarMode, ToolTab, WorkspaceSection, WorkspaceView,
    sidebar_tooltip,
};

/// Always leave room for folders, even after a window shrinks.
const MIN_SPACES_HEIGHT: f32 = 96.0;

struct AgentsResizeDrag;

#[derive(Default)]
pub(super) struct SidebarLayout {
    projects: gpui::ScrollHandle,
    /// Only a change of space should undo manual scrolling.
    destination: std::cell::Cell<Option<Uuid>>,
    /// Distance from the divider to the original press on the Agents header.
    agents_grab_offset: Pixels,
}

fn reveal_delta(
    viewport: gpui::Bounds<gpui::Pixels>,
    row: gpui::Bounds<gpui::Pixels>,
) -> gpui::Pixels {
    if row.top() < viewport.top() {
        viewport.top() - row.top()
    } else if row.bottom() > viewport.bottom() {
        viewport.bottom() - row.bottom()
    } else {
        px(0.0)
    }
}

/// One navigation row uses a 15 pt glyph on the same baseline as a 14 pt label.
pub(super) fn rail_row(id: impl Into<SharedString>) -> Stateful<Div> {
    div()
        .id(id.into())
        .h(px(32.0))
        .w_full()
        .flex_none()
        .px(px(8.0))
        .rounded(px(super::SIDEBAR_ROW_RADIUS))
        .flex()
        .items_center()
        .gap(px(10.0))
        .cursor_pointer()
        .text_size(px(14.0))
        .font_weight(gpui::FontWeight::NORMAL)
        .text_color(colors().muted)
        .hover(|row| row.bg(frame_hover()).text_color(colors().foreground))
}

/// System-font keycaps keep macOS modifier symbols legible and evenly spaced.
pub(super) fn keycap(label: &'static str) -> Div {
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(3.0))
        .font_family(".SystemUIFont")
        .text_size(px(11.0))
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(colors().muted)
        .children(label.chars().map(|key| {
            div()
                .w(px(16.0))
                .h(px(18.0))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(3.0))
                .border_1()
                .border_color(gpui::Hsla::from(colors().foreground).opacity(0.32))
                .bg(gpui::Hsla::from(colors().foreground).opacity(0.04))
                .child(key.to_string())
        }))
}

/// Sidebar section heading with room for a trailing action.
pub(super) fn section_label(label: &'static str) -> Div {
    div()
        .h(px(30.0))
        .mt(px(3.0))
        .pl(px(10.0))
        .pr(px(4.0))
        .flex()
        .items_center()
        .child(
            div()
                .flex_1()
                .text_size(px(12.0))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(colors().subtle)
                .child(label),
        )
}

pub(super) fn sidebar_action(
    id: &'static str,
    icon: &'static str,
    label: &'static str,
    shortcut: &'static str,
) -> Stateful<Div> {
    rail_row(id)
        .group(id)
        .px(px(10.0))
        .gap(px(10.0))
        .child(
            svg()
                .path(icon)
                .size(px(15.0))
                .flex_none()
                .text_color(colors().subtle)
                .group_hover(id, |icon| icon.text_color(colors().foreground)),
        )
        .child(div().flex_1().min_w(px(0.0)).truncate().child(label))
        .when(!shortcut.is_empty(), |button| {
            button.child(
                div()
                    .flex_none()
                    .text_size(px(11.0))
                    .text_color(colors().subtle)
                    .opacity(0.0)
                    .group_hover(id, |hint| hint.opacity(1.0))
                    .child(shortcut),
            )
        })
}

impl WorkspaceView {
    pub(super) fn reveal_sidebar_selection(
        &self,
        row: Stateful<Div>,
        cx: &gpui::App,
    ) -> Stateful<Div> {
        let Some(project) = self.snapshot.selected_project_id else {
            return row;
        };
        if cx.has_active_drag() {
            return row;
        }
        let destination = Some(project);
        if self.sidebar_layout.destination.replace(destination) == destination {
            return row;
        }
        let scroll = self.sidebar_layout.projects.clone();
        row.child(
            gpui::canvas(
                move |bounds, window, _| {
                    let delta = reveal_delta(scroll.bounds(), bounds);
                    if delta != px(0.0) {
                        let mut offset = scroll.offset();
                        offset.y += delta;
                        scroll.set_offset(offset);
                        window.request_animation_frame();
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0(),
        )
    }

    pub(super) fn select_section(
        &mut self,
        section: WorkspaceSection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.record_navigation(cx);
        let entering_inbox =
            section == WorkspaceSection::Inbox && self.workspace_section != WorkspaceSection::Inbox;
        if section == WorkspaceSection::Settings && self.workspace_section != section {
            self.theme_query.clear();
            crate::ui::theme::refresh_user_themes();
        }
        self.workspace_section = section;
        // A tool's tab belongs to the space it was opened from.
        if let (Some(tool), Some(project_id)) =
            (ToolTab::of(section), self.snapshot.selected_project_id)
        {
            self.tool_tabs.insert((project_id, tool));
        }
        if section == WorkspaceSection::Activity {
            self.start_activity_poll(cx);
        }
        if section == WorkspaceSection::Inbox {
            if entering_inbox {
                self.scope_inbox_to_active_project();
            }
            self.ensure_inbox_loaded(cx);
            self.sync_inbox_selection(cx);
            if self.settings.inbox.tab == crate::domain::work_items::RepositoryTab::History {
                self.open_history(false, cx);
            }
        }
        self.context_menu = None;
        self.ide_menu_open = false;
        self.pending_focus_session = None;
        self.sync_terminal_surface_visibility(cx);
        self.sync_git_panel_visibility(cx);
        self.sync_files_watcher(cx);
        self.focus_selected_terminal(window, cx);
        cx.notify();
    }

    pub(super) fn set_workspace_mode(&mut self, mode: RightSidebarMode, cx: &mut Context<Self>) {
        self.workspace_section = WorkspaceSection::Workspace;
        self.set_right_sidebar_mode(mode, cx);
    }

    /// Opens the right sidebar on `mode` without leaving the tab in front,
    /// so Repository and Activity keep their place.
    pub(super) fn set_right_sidebar_mode(
        &mut self,
        mode: RightSidebarMode,
        cx: &mut Context<Self>,
    ) {
        self.right_sidebar_mode = mode;
        self.set_right_sidebar_visible(true, true, cx);
        self.sync_terminal_surface_visibility(cx);
        self.sync_git_panel_visibility(cx);
        self.sync_files_watcher(cx);
        match mode {
            RightSidebarMode::Files => self.refresh_project_files(cx),
            RightSidebarMode::Diff => {
                self.sync_diff_root(cx);
                self.diff_view.update(cx, |diff, cx| diff.refresh_now(cx));
            }
        }
        cx.notify();
    }

    fn sidebar_tools(&self, cx: &mut Context<Self>) -> Div {
        div()
            .w_full()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(2.0))
            .children(ToolTab::ALL.map(|tool| {
                let label = tool.label();
                let section = tool.section();
                let selected = self.workspace_section == section;
                let id = match tool {
                    ToolTab::Repository => "nav-Repository",
                    ToolTab::Activity => "nav-Activity",
                };
                sidebar_action(id, tool.icon(), label, "")
                    .debug_selector(move || id.into())
                    .when(selected, |row| {
                        row.bg(crate::ui::theme::frame_selected())
                            .text_color(colors().foreground)
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.select_section(section, window, cx);
                    }))
            }))
    }

    /// The line and label share one grab area. Extend it a few points into
    /// the list's bottom padding without moving the visible divider.
    pub(super) fn agents_header(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        div()
            .id("agents-resize-handle")
            .debug_selector(|| "agents-resize-handle".into())
            .group("agents-resize")
            .mt(px(-4.0))
            .pt(px(4.0))
            .flex_none()
            .flex()
            .flex_col()
            .cursor_ns_resize()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, _| {
                    let layout = &mut this.sidebar_layout;
                    layout.agents_grab_offset =
                        event.position.y - layout.projects.bounds().bottom();
                }),
            )
            .on_drag(AgentsResizeDrag, |_, _, _, cx| {
                cx.new(|_| super::SidebarResizeDragView)
            })
            .child(
                div()
                    .debug_selector(|| "agents-divider".into())
                    .h(px(1.0))
                    .mx(px(SIDEBAR_ROW_INSET + 8.0))
                    .flex_none()
                    .bg(colors().border_subtle)
                    .group_hover("agents-resize", |line| line.bg(colors().subtle)),
            )
            .child(
                div()
                    .px(px(SIDEBAR_ROW_INSET))
                    .child(section_label("Agents").debug_selector(|| "agents-heading".into())),
            )
    }

    fn resize_agents_panel(
        &mut self,
        event: &DragMoveEvent<AgentsResizeDrag>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let divider = event.event.position.y - self.sidebar_layout.agents_grab_offset;
        let tallest = (f32::from(event.bounds.size.height) - MIN_SPACES_HEIGHT)
            .clamp(MIN_AGENTS_PANEL_HEIGHT, MAX_AGENTS_PANEL_HEIGHT);
        let height =
            f32::from(event.bounds.bottom() - divider).clamp(MIN_AGENTS_PANEL_HEIGHT, tallest);
        if (self.settings.agents_panel_height - height).abs() >= 0.5 {
            self.settings.agents_panel_height = height;
            self.sidebar_resize_dirty = true;
            cx.notify();
        }
    }

    pub(super) fn global_sidebar_content(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let (pinned, projects): (Vec<_>, Vec<_>) = self
            .snapshot
            .projects
            .iter()
            .map(|project| (project.id, project.name.clone()))
            .partition(|(id, _)| self.settings.pinned_project_ids.contains(id));
        let space_count = self.snapshot.projects.len();
        let has_pinned = !pinned.is_empty();
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .px(px(SIDEBAR_ROW_INSET))
                    .pt(px(4.0))
                    .pb(px(6.0))
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        sidebar_action(
                            "global-search",
                            "chrome-icons/search.svg",
                            "Search…",
                            "⇧⌘P",
                        )
                        .debug_selector(|| "global-search".into())
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.open_palette(PaletteMode::Commands, cx)
                        })),
                    )
                    .child(self.sidebar_tools(cx)),
            )
            // Keep the space controls reachable while the folder list scrolls.
            .child(
                div().flex_none().px(px(SIDEBAR_ROW_INSET)).child(
                    section_label("Spaces")
                        .debug_selector(|| "spaces-heading".into())
                        .child(
                            super::titlebar::titlebar_button("sidebar-open-folder", true)
                                .tooltip(|_, cx| sidebar_tooltip("Open folder · ⇧⌘O", cx))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.open_folder_space(window, cx)
                                }))
                                .child(
                                    super::titlebar::titlebar_icon("chrome-icons/folder-plus.svg")
                                        .size(px(15.0)),
                                ),
                        )
                        .child(
                            super::titlebar::titlebar_button("sidebar-new-space", true)
                                .tooltip(|_, cx| sidebar_tooltip("New space · ⌘N", cx))
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.new_space(window, cx)),
                                )
                                .child(
                                    super::titlebar::titlebar_icon("chrome-icons/plus.svg")
                                        .size(px(16.0)),
                                ),
                        ),
                ),
            )
            .child(
                div()
                    .id("sidebar-body")
                    .flex_1()
                    .min_h(px(0.0))
                    .flex()
                    .flex_col()
                    .on_drag_move(cx.listener(Self::resize_agents_panel))
                    .child(
                        div()
                            .id("global-project-list")
                            .debug_selector(|| "global-project-list".into())
                            .track_scroll(&self.sidebar_layout.projects)
                            .map(|list| self.project_list_drop_area(list, cx))
                            .flex_1()
                            .min_h(px(MIN_SPACES_HEIGHT))
                            .overflow_y_scroll()
                            .px(px(SIDEBAR_ROW_INSET))
                            .pb_2()
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(|this, event: &gpui::MouseDownEvent, _, cx| {
                                    let y = event.position.y.into();
                                    this.open_sidebar_context_menu(
                                        ContextMenuKind::SidebarBackground,
                                        y,
                                        y,
                                        cx,
                                    );
                                    cx.stop_propagation();
                                }),
                            )
                            .when(!pinned.is_empty(), |list| {
                                list.child(section_label("Pinned"))
                                    .children(self.project_rows(pinned, cx))
                            })
                            .when(has_pinned && !projects.is_empty(), |list| {
                                list.child(section_label("Other spaces"))
                            })
                            .children(self.project_rows(projects, cx))
                            .when(space_count > 1, |list| {
                                list.child(self.project_list_end_target(cx))
                            })
                            .when(space_count == 0, |list| {
                                list.child(
                                    div()
                                        .id("global-empty-projects")
                                        .mt_1()
                                        .px_3()
                                        .py_2()
                                        .rounded(px(8.0))
                                        .border_1()
                                        .border_dashed()
                                        .border_color(colors().border_subtle)
                                        .flex()
                                        .flex_col()
                                        .cursor_pointer()
                                        .hover(|card| card.bg(frame_hover()))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.new_space(window, cx)
                                        }))
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .text_size(px(12.5))
                                                        .font_weight(gpui::FontWeight::MEDIUM)
                                                        .text_color(colors().foreground)
                                                        .child("Open a space"),
                                                )
                                                .child(keycap("⌘N")),
                                        ),
                                )
                            }),
                    )
                    .child(self.agents_section(cx)),
            )
            .into_any_element()
    }

    pub(super) fn global_section_content(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match self.workspace_section {
            WorkspaceSection::Inbox => self.inbox_content(cx),
            WorkspaceSection::Activity => self.activity_content(cx),
            WorkspaceSection::Settings => self.settings_content(window, cx),
            WorkspaceSection::Workspace => unreachable!("workspace renders its terminal canvas"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::reveal_delta;
    use gpui::{Bounds, point, px, size};

    #[test]
    fn navigation_scrolls_only_the_part_of_a_row_outside_the_list() {
        let rect = |y, h| Bounds::new(point(px(10.0), px(y)), size(px(200.0), px(h)));
        let viewport = rect(120.0, 180.0);
        for (top, adjustment) in [
            (87.0, 33.0),
            (120.0, 0.0),
            (268.0, 0.0),
            (274.0, -6.0),
            (517.0, -249.0),
        ] {
            assert_eq!(reveal_delta(viewport, rect(top, 32.0)), px(adjustment));
        }
    }
}
