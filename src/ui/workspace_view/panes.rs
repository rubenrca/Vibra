//! Split pane layout, tab strip, and pane keyboard/mouse actions.

use std::time::{Duration, Instant};

use gpui::{
    Animation, AnimationExt, AnyElement, App, Context, Corners, Div, DragMoveEvent, Focusable,
    Hsla, MouseButton, MouseDownEvent, MouseUpEvent, Pixels, SharedString, Stateful, Window, div,
    prelude::*, px, relative, svg,
};
use uuid::Uuid;

use crate::domain::workspace::{
    PaneBranch, PaneFocusDirection, PaneLayoutSnapshot, PaneResizeDirection, PaneSplitDirection,
    WorkspaceSplitAxis, WorkspaceTabId,
};
use crate::ui::agent_marks::{agent_tile_stack, agent_tile_stack_shuffle};
use crate::ui::tab_style::{self, lifted_tab};
use crate::ui::terminal::TerminalDragPreview;
use crate::ui::theme::{self, MONO_FONT, colors, frame, frame_hover, lift, mix, surface_tint};
use crate::ui::tiles::Tile;
use crate::{EqualizePanes, TogglePaneZoom};

use super::explorer::ExplorerPath;
use super::{
    CARD_RADIUS, ContextMenuKind, DragGhost, PaneDividerDrag, PaneDividerDragView, PaneDrag,
    ReorderDrag, ReorderSlot, TabDrag, WorkspaceSection, card, split_gutter,
};

pub(super) const TAB_HEIGHT: f32 = 32.0;
pub(super) const TAB_MAX_WIDTH: f32 = 240.0;
pub(super) const TAB_RADIUS: f32 = tab_style::TAB_RADIUS;
pub(super) const TAB_TEXT_SIZE: f32 = 13.0;
/// The leading tile sits as far from the tab's top, bottom, and left edge.
pub(super) const TAB_TILE_SIZE: f32 = 20.0;
pub(super) const TAB_TILE_INSET: f32 = (TAB_HEIGHT - TAB_TILE_SIZE) / 2.0;
pub(super) const TAB_GAP: f32 = 2.0;
/// Terminal and docked review titles share a baseline and divider.
pub(super) const PANE_HEADER_HEIGHT: f32 = 36.0;
/// Room between a terminal card's top edge and its first row, which grips the pane.
const PANE_GRIP_HEIGHT: f32 = 6.0;

pub(super) fn tab_size(tab: Stateful<Div>, width: f32) -> Stateful<Div> {
    tab.w(px(width)).flex_none()
}

pub(super) fn workspace_tab_style(tab: Stateful<Div>, selected: bool, width: f32) -> Stateful<Div> {
    lifted_tab(tab_size(tab, width), selected, frame(), TAB_HEIGHT)
        .pl(px(TAB_TILE_INSET))
        .pr(px(9.0))
        .gap(px(8.0))
}

/// A tab as it looks while selected. Close and shortcut affordances stay behind
/// because they cannot be used mid-drag.
pub(super) fn tab_drag_ghost(leading: impl IntoElement, title: String) -> AnyElement {
    div()
        .h(px(TAB_HEIGHT))
        .pl(px(TAB_TILE_INSET))
        .pr(px(10.0))
        .flex()
        .items_center()
        .gap(px(8.0))
        .overflow_hidden()
        .rounded(px(TAB_RADIUS))
        .bg(tab_style::selected_fill(frame()))
        .text_color(colors().foreground)
        .child(leading)
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .truncate()
                .text_size(px(TAB_TEXT_SIZE))
                .font_weight(gpui::FontWeight::MEDIUM)
                .child(title),
        )
        .into_any_element()
}

/// A quiet icon action in a card header; `card_fill` is the card it sits on.
pub(super) fn card_header_button(
    id: impl Into<SharedString>,
    icon: &'static str,
    label: &'static str,
    card_fill: gpui::Rgba,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id.into())
        .group("card-action")
        .size(px(23.0))
        .flex_none()
        .rounded(px(5.0))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(move |button| button.bg(surface_tint(colors().hover, card_fill)))
        .tooltip(move |_, cx| super::sidebar_tooltip(label, cx))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            svg()
                .path(icon)
                .size(px(13.0))
                .flex_none()
                .text_color(colors().subtle)
                .group_hover("card-action", |icon| icon.text_color(colors().foreground)),
        )
}

/// Numbered shortcut, revealed while the tab is hovered.
pub(super) fn tab_shortcut(shortcut: String) -> gpui::Div {
    div()
        .flex_none()
        .opacity(0.0)
        .group_hover("title-tab", |hint| hint.opacity(1.0))
        .font_family(MONO_FONT)
        .text_size(px(10.0))
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(colors().subtle)
        .child(shortcut)
}

/// How long a tab takes to bring a newly focused pane to its front.
const TAB_FRONT_SWAP: Duration = Duration::from_millis(320);
/// How far a tab's title rolls as it changes to another pane's.
const TITLE_ROLL: f32 = 14.0;
/// How long the highlight and the dimming take to follow focus to another
/// pane of the same tab.
const PANE_FOCUS_FADE: Duration = Duration::from_millis(200);
/// How much of a pane's content shows while another pane of its tab has
/// focus.
const INACTIVE_PANE_OPACITY: f32 = 0.7;
/// How strongly the focused pane's outline takes the accent.
const ACTIVE_PANE_EDGE_ALPHA: f32 = 0.7;

/// The space is secondary to the task. An ordinary shell often already
/// takes its name from the project folder, so never print it twice.
pub(super) fn pane_title(space: Option<&str>, title: String, active: bool) -> Div {
    let space = space.filter(|name| !name.is_empty() && *name != title);
    div()
        .flex_1()
        .min_w(px(0.0))
        .overflow_hidden()
        .flex()
        .items_center()
        .gap(px(6.0))
        .text_size(px(13.0))
        .when_some(space, |row, name| {
            row.child(
                super::yield_to_space_name(div())
                    .max_w(relative(0.38))
                    .text_color(colors().subtle)
                    .child(name.to_owned()),
            )
            .child(
                svg()
                    .path("chrome-icons/chevron-right.svg")
                    .size(px(11.0))
                    .flex_none()
                    .text_color(colors().subtle),
            )
        })
        .child(
            div()
                .min_w(px(0.0))
                .truncate()
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(if active {
                    colors().foreground
                } else {
                    colors().muted
                })
                .child(title),
        )
}

/// How wide the area that drags a compact split's hairline is.
const COMPACT_DIVIDER_GRAB: f32 = 6.0;

/// The card corners each side of a split reaches, of those its parent does.
fn split_corners(
    corners: Corners<bool>,
    axis: WorkspaceSplitAxis,
) -> (Corners<bool>, Corners<bool>) {
    let none = Corners::all(false);
    match axis {
        WorkspaceSplitAxis::Horizontal => (
            Corners {
                top_left: corners.top_left,
                bottom_left: corners.bottom_left,
                ..none
            },
            Corners {
                top_right: corners.top_right,
                bottom_right: corners.bottom_right,
                ..none
            },
        ),
        WorkspaceSplitAxis::Vertical => (
            Corners {
                top_left: corners.top_left,
                top_right: corners.top_right,
                ..none
            },
            Corners {
                bottom_left: corners.bottom_left,
                bottom_right: corners.bottom_right,
                ..none
            },
        ),
    }
}

/// The outline a flat pane draws over its content, rounded where it reaches
/// the shared card's corners. Give it a border color.
fn pane_outline(corners: Corners<bool>) -> Div {
    let radius = px(CARD_RADIUS - 1.0);
    div()
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .bottom_0()
        .border_1()
        .when(corners.top_left, |outline| outline.rounded_tl(radius))
        .when(corners.top_right, |outline| outline.rounded_tr(radius))
        .when(corners.bottom_right, |outline| outline.rounded_br(radius))
        .when(corners.bottom_left, |outline| outline.rounded_bl(radius))
}

/// The area that drags a compact split's hairline: centered on the line,
/// which sits `fraction` of the way along the split, and wider than it. It is
/// laid over both panes, so it must be the split's last child.
fn compact_divider_grab(id: String, axis: WorkspaceSplitAxis, fraction: f32) -> Stateful<Div> {
    let offset = px(0.5 - COMPACT_DIVIDER_GRAB / 2.0);
    let grab = div()
        .id(SharedString::from(id))
        .absolute()
        // Clicks here drag the line; they must not reach the panes below,
        // or a drag would also select text. Scrolling still reaches them.
        .block_mouse_except_scroll()
        .hover(|grab| grab.bg(frame_hover()));
    match axis {
        WorkspaceSplitAxis::Horizontal => grab
            .top_0()
            .bottom_0()
            .left(relative(fraction))
            .ml(offset)
            .w(px(COMPACT_DIVIDER_GRAB))
            .cursor_ew_resize(),
        WorkspaceSplitAxis::Vertical => grab
            .left_0()
            .right_0()
            .top(relative(fraction))
            .mt(offset)
            .h(px(COMPACT_DIVIDER_GRAB))
            .cursor_ns_resize(),
    }
}

/// The pane in front in the selected tab, and the one it took over from, so
/// the highlight can fade from one to the other.
#[derive(Default)]
pub(super) struct PaneFocus {
    tab_id: Option<Uuid>,
    active: Option<Uuid>,
    previous: Option<Uuid>,
    /// Counts moves within a tab, so each fade is an animation of its own.
    generation: u64,
    moved_at: Option<Instant>,
}

impl PaneFocus {
    /// Records the pane in front of `tab_id`. Focus moving within the tab
    /// starts a fade; another tab shows its panes as they already are.
    fn observe(&mut self, tab_id: Option<Uuid>, active: Option<Uuid>) {
        if self.tab_id == tab_id && self.active == active {
            return;
        }
        if self.tab_id == tab_id && self.active.is_some() && active.is_some() {
            self.previous = self.active;
            self.generation += 1;
            self.moved_at = Some(Instant::now());
        } else {
            self.previous = None;
            self.moved_at = None;
        }
        self.tab_id = tab_id;
        self.active = active;
    }

    /// How focus last changed for `session_id`, while that change still
    /// fades: its generation, and whether the pane gained focus or lost it.
    fn fading(&self, session_id: Uuid) -> Option<(u64, bool)> {
        self.moved_at
            .filter(|moved_at| moved_at.elapsed() < PANE_FOCUS_FADE)?;
        if self.active == Some(session_id) {
            Some((self.generation, true))
        } else if self.previous == Some(session_id) {
            Some((self.generation, false))
        } else {
            None
        }
    }
}

/// What a tab shows in front, to animate the change when another of its
/// panes takes focus.
pub(super) struct TabFront {
    session_id: Uuid,
    stack: Vec<(Uuid, Tile)>,
    title: String,
    motion: Option<TabFrontMotion>,
}

#[derive(Clone)]
pub(super) struct TabFrontMotion {
    /// Gives each change an animation of its own.
    pub(super) id: u64,
    pub(super) from_stack: Vec<(Uuid, Tile)>,
    pub(super) from_title: String,
    /// 1.0 when focus moved to a later pane, so the title rolls up; −1.0 rolls down.
    pub(super) direction: f32,
    started: Instant,
}

/// The title `progress` (0 to 1) of the way from `from` to `to`: the old one
/// rolls out along `direction` while the new one rolls in behind it.
fn rolling_title(
    label: gpui::Div,
    from: &str,
    to: &str,
    direction: f32,
    progress: f32,
) -> gpui::Div {
    let line = |text: &str, offset: f32, opacity: f32| {
        div()
            .absolute()
            .left_0()
            .right_0()
            .top(px(offset))
            .bottom(px(-offset))
            .flex()
            .items_center()
            .opacity(opacity)
            .child(div().min_w(px(0.0)).truncate().child(text.to_owned()))
    };
    label
        .relative()
        .h_full()
        .overflow_hidden()
        .child(line(
            from,
            -direction * TITLE_ROLL * progress,
            1.0 - progress,
        ))
        .child(line(
            to,
            direction * TITLE_ROLL * (1.0 - progress),
            progress,
        ))
}

impl super::WorkspaceView {
    /// Records the pane `tab_id` shows in front. When another of its panes
    /// took focus since the last frame, starts the swap; returns the swap
    /// while it runs.
    pub(super) fn tab_front_motion(
        &self,
        tab_id: Uuid,
        session_id: Uuid,
        stack: &[(Uuid, Tile)],
        title: &str,
        order: &[Uuid],
    ) -> Option<TabFrontMotion> {
        let now = Instant::now();
        let mut fronts = self.tab_fronts.borrow_mut();
        let Some(front) = fronts.get_mut(&tab_id) else {
            fronts.insert(
                tab_id,
                TabFront {
                    session_id,
                    stack: stack.to_vec(),
                    title: title.to_owned(),
                    motion: None,
                },
            );
            return None;
        };
        if front.session_id != session_id {
            let position = |id: Uuid| order.iter().position(|other| *other == id);
            let direction = match (position(front.session_id), position(session_id)) {
                (Some(from), Some(to)) if to < from => -1.0,
                _ => 1.0,
            };
            let id = self.tab_front_motions.get() + 1;
            self.tab_front_motions.set(id);
            front.motion = Some(TabFrontMotion {
                id,
                from_stack: std::mem::take(&mut front.stack),
                from_title: std::mem::take(&mut front.title),
                direction,
                started: now,
            });
            front.session_id = session_id;
        }
        front.stack = stack.to_vec();
        front.title = title.to_owned();
        if front
            .motion
            .as_ref()
            .is_some_and(|motion| now.duration_since(motion.started) >= TAB_FRONT_SWAP)
        {
            front.motion = None;
        }
        front.motion.clone()
    }

    pub(super) fn center_has_splits(&self) -> bool {
        self.snapshot
            .selected_tab()
            .is_some_and(|tab| tab.sessions.len() > 1 && tab.zoomed_session_id.is_none())
    }

    pub(super) fn center_panel(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let canvas = self.terminal_canvas(window, cx).into_any_element();
        div()
            .id("center-panel")
            .flex_1()
            .min_w(px(0.0))
            .h_full()
            .flex()
            .flex_col()
            .min_h(px(0.0))
            .overflow_hidden()
            .child(canvas)
    }

    pub(super) fn tab_bar(&mut self, available: f32, cx: &mut Context<Self>) -> AnyElement {
        // A docked review belongs to its terminal tab; only standalone reviews
        // occupy a separate position in the strip.
        let terminal_hidden = self.review_covers_terminal(cx);
        let tab_ids = self.visible_tab_order(cx);
        // The tool tabs (Repository, Activity) the space holds are numbered last.
        let tools = self.open_tool_tabs();
        let tab_count = tab_ids.len() + tools.len();
        let slots = self.tab_strip_slots(cx);
        let count = slots.len() + tools.len();
        let selected = self
            .snapshot
            .selected_tab()
            .map(|tab| WorkspaceTabId::Terminal(tab.id));
        let index = if let Some(tool) = super::ToolTab::of(self.workspace_section) {
            tools
                .iter()
                .position(|t| *t == tool)
                .map(|i| tab_ids.len() + i)
        } else if terminal_hidden {
            tab_ids.iter().position(|id| *id == WorkspaceTabId::Review)
        } else {
            tab_ids.iter().position(|id| Some(*id) == selected)
        };
        let dragging = self.dragging_tab_or_pane(cx);
        self.tab_scroll
            .layout(available, count, index, self.current_location(cx), dragging);
        let width = self.tab_scroll.width;
        self.tab_motion.update(&slots, px(width + TAB_GAP));
        let workspace = self.snapshot.selected_workspace();
        let tabs = workspace
            .map(|workspace| workspace.tabs.as_slice())
            .unwrap_or_default();
        let selected_tab_id = workspace.and_then(|workspace| workspace.selected_tab_id);
        self.tab_fronts
            .get_mut()
            .retain(|id, _| tabs.iter().any(|tab| tab.id == *id));
        let project_name = self
            .snapshot
            .selected_project()
            .map(|project| project.name.as_str());
        let tab_list = div()
            .id("top-tabs")
            .debug_selector(|| "top-tabs".into())
            .w(px(self.tab_scroll.visible))
            .flex_none()
            .h_full()
            .flex()
            .items_center()
            .gap(px(TAB_GAP))
            .overflow_x_scroll()
            .track_scroll(&self.tab_scroll.handle)
            .children(slots.into_iter().map(|slot| {
                let ReorderSlot::Item(item) = slot else {
                    return self.tab_strip_gap(cx);
                };
                // Labels keep their current position until the drop.
                let index = tab_ids.iter().position(|id| *id == item).unwrap_or(0);
                let WorkspaceTabId::Terminal(tab_id) = item else {
                    return self.review_tab(index, tab_count, cx);
                };
                let slide = self.tab_motion.slide(item);
                let tab = tabs
                    .iter()
                    .find(|tab| tab.id == tab_id)
                    .expect("tab in strip");
                // With Repository in front, no terminal tab is.
                let selected = Some(tab_id) == selected_tab_id
                    && !terminal_hidden
                    && self.workspace_section == WorkspaceSection::Workspace;
                let session = tab
                    .sessions
                    .iter()
                    .find(|session| Some(session.id) == tab.selected_session_id)
                    .or_else(|| tab.sessions.first());
                let identity =
                    session.map(|session| self.pane_identity(session, project_name, index, cx));
                let session_id = session.map(|session| session.id);
                // The focused pane's tile leads; the tab's other panes stack behind it.
                let pane_stack: Vec<(Uuid, Tile)> = session_id
                    .zip(identity.as_ref())
                    .map(|(id, identity)| (id, identity.tile))
                    .into_iter()
                    .chain(
                        tab.sessions
                            .iter()
                            .filter(|other| Some(other.id) != session_id)
                            .map(|other| {
                                (
                                    other.id,
                                    self.pane_identity(other, project_name, index, cx).tile,
                                )
                            }),
                    )
                    .collect();
                let pane_tiles: Vec<Tile> = pane_stack.iter().map(|(_, tile)| *tile).collect();
                let agent_state = identity.as_ref().and_then(|identity| identity.agent_state);
                let agent_attention = identity
                    .as_ref()
                    .and_then(|identity| identity.agent_attention);
                let title = identity
                    .as_ref()
                    .map(|identity| identity.title.clone())
                    .unwrap_or_else(|| format!("Terminal {}", index + 1));
                // Later tabs keep their position in the label.
                let title = if tab_count > 1 && index >= 9 {
                    format!("{title} {}", index + 1)
                } else {
                    title
                };
                let shortcut = super::tabs::tab_shortcut_label(index, tab_count);
                let tooltip = match &shortcut {
                    Some(keys) => format!("{title} · {keys}"),
                    None => title.clone(),
                };
                let motion = session_id.and_then(|session_id| {
                    let order: Vec<Uuid> = tab.sessions.iter().map(|session| session.id).collect();
                    self.tab_front_motion(tab_id, session_id, &pane_stack, &title, &order)
                });
                let drag = TabDrag {
                    tab_id: item,
                    title: title.clone(),
                    from_pane: false,
                };
                let ghost = {
                    let title = title.clone();
                    let pane_tiles = pane_tiles.clone();
                    DragGhost::new(TAB_RADIUS, lift(frame(), 1.0), move || {
                        tab_drag_ghost(
                            agent_tile_stack(
                                &pane_tiles,
                                agent_state,
                                agent_attention,
                                lift(frame(), 1.0),
                                TAB_TILE_SIZE,
                            ),
                            title.clone(),
                        )
                    })
                };
                div()
                    .id(SharedString::from(format!("tab-{tab_id}")))
                    .debug_selector(move || format!("top-tab-{tab_id}"))
                    .group("title-tab")
                    .relative()
                    .flex()
                    .items_center()
                    .justify_start()
                    // Not clipped: the leading tile arcs above the tab as panes swap.
                    .cursor_move()
                    .map(|tab| workspace_tab_style(tab, selected, width))
                    .tooltip(move |_, cx| super::sidebar_tooltip(tooltip.clone(), cx))
                    .active(|tab| tab.opacity(0.88))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            this.reorder_drag = Some(ReorderDrag::Tab(item));
                            // Tabs own their drag gesture; only the empty bar moves the window.
                            cx.stop_propagation();
                        }),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.select_tab(tab_id, window, cx);
                    }))
                    .when_some(session_id, |tab, session_id| {
                        // Keep pane actions accessible when a CLI captures terminal mouse input.
                        tab.on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                                this.select_tab(tab_id, window, cx);
                                this.select_terminal(session_id, window, cx);
                                let x: f32 = event.position.x.into();
                                let y: f32 = event.position.y.into();
                                this.open_context_menu(
                                    ContextMenuKind::Pane { session_id },
                                    x,
                                    y,
                                    cx,
                                );
                                cx.stop_propagation();
                            }),
                        )
                    })
                    .child(ghost.measure())
                    .on_drag(drag, move |_, _, _, cx| ghost.preview(cx))
                    .map(|tab| {
                        let ring: Hsla = if selected {
                            tab_style::selected_fill(frame())
                        } else {
                            frame().into()
                        };
                        let label = div()
                            .flex_1()
                            .min_w(px(0.0))
                            .text_size(px(TAB_TEXT_SIZE))
                            .font_weight(if selected {
                                gpui::FontWeight::MEDIUM
                            } else {
                                gpui::FontWeight::NORMAL
                            });
                        let Some(motion) = motion else {
                            return tab
                                .child(agent_tile_stack(
                                    &pane_tiles,
                                    agent_state,
                                    agent_attention,
                                    ring,
                                    TAB_TILE_SIZE,
                                ))
                                .child(label.truncate().child(title));
                        };
                        // Another pane took focus: shuffle the tiles and roll the title.
                        let to = pane_stack.clone();
                        tab.child(div().flex_none().with_animation(
                            SharedString::from(format!("tab-front-stack-{}", motion.id)),
                            Animation::new(TAB_FRONT_SWAP).with_easing(gpui::ease_in_out),
                            {
                                let from = motion.from_stack.clone();
                                move |shell, progress| {
                                    shell.child(agent_tile_stack_shuffle(
                                        &from,
                                        &to,
                                        progress,
                                        agent_state,
                                        agent_attention,
                                        ring,
                                        TAB_TILE_SIZE,
                                    ))
                                }
                            },
                        ))
                        .child(label.with_animation(
                            SharedString::from(format!("tab-front-title-{}", motion.id)),
                            Animation::new(TAB_FRONT_SWAP).with_easing(gpui::ease_in_out),
                            move |label, progress| {
                                rolling_title(
                                    label,
                                    &motion.from_title,
                                    &title,
                                    motion.direction,
                                    progress,
                                )
                            },
                        ))
                    })
                    .when_some(shortcut, |tab, shortcut| tab.child(tab_shortcut(shortcut)))
                    // Tabs carry no buttons: right-click for the menu, ⌘W to close.
                    .children(self.tab_drag_zone(item, cx))
                    .map(|tab| super::slide_into_place(tab, slide, "tab", false))
            }))
            .children(tools.into_iter().enumerate().map(|(offset, tool)| {
                self.tool_strip_tab(tool, tab_ids.len() + offset, tab_count, cx)
            }));
        let overflow = self.tab_scroll.overflow();
        let strip = div()
            .id("workspace-tab-strip")
            .debug_selector(|| "workspace-tab-strip".into())
            .h_full()
            .flex_1()
            .min_w(px(0.0))
            .flex()
            .items_center()
            .when(overflow, |bar| bar.child(self.tab_scroll_button(false, cx)))
            .child(tab_list)
            .when(overflow, |bar| bar.child(self.tab_scroll_button(true, cx)))
            .child(self.tab_strip_end_target(cx));
        self.tab_strip_drop_area(strip, cx).into_any_element()
    }

    /// `corners`: which corners of the card holding the layout it reaches.
    pub(super) fn render_pane_layout(
        &mut self,
        layout: &PaneLayoutSnapshot,
        available_width: f32,
        path: Vec<PaneBranch>,
        corners: Corners<bool>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match layout {
            PaneLayoutSnapshot::Terminal { id } => {
                let session_id = *id;
                let terminal = self.terminals.get(&session_id).cloned();
                let drag_preview = terminal
                    .as_ref()
                    .map(|terminal| terminal.read(cx).drag_preview())
                    .unwrap_or_else(TerminalDragPreview::empty);
                let pane_count = self
                    .snapshot
                    .selected_tab()
                    .map_or(1, |tab| tab.sessions.len());
                let split = self.center_has_splits();
                // Compact splits share one card, so each pane lies flat on it
                // and rounds only the card's corners it reaches.
                let flat = split && self.settings.compact_panes;
                let joined = self.joined_inspector(cx);
                let mut corners = if flat { corners } else { Corners::all(true) };
                if joined {
                    corners.top_right = false;
                    corners.bottom_right = false;
                }
                if let Some(terminal) = &terminal {
                    // The grip covers the terminal's top edge.
                    let surface = Corners {
                        top_left: false,
                        top_right: false,
                        ..corners
                    };
                    terminal.update(cx, |terminal, _| terminal.set_surface_corners(surface));
                }
                let highlighted = terminal
                    .as_ref()
                    .is_some_and(|terminal| terminal.read(cx).focus_handle(cx).is_focused(window));
                let review_split = self.review_visible(cx) && !self.review_covers_terminal(cx);
                let can_drag = pane_count > 1 || review_split;
                let dragging_pane = match self.reorder_drag {
                    Some(ReorderDrag::Pane(id)) if cx.has_active_drag() => Some(id),
                    _ => None,
                };
                let is_source = dragging_pane == Some(session_id);
                let identity = self.pane_identity_by_id(session_id, cx);
                let drag = PaneDrag {
                    session_id,
                    title: identity
                        .as_ref()
                        .map(|identity| identity.title.clone())
                        .unwrap_or_else(|| "Terminal".into()),
                    preview: drag_preview,
                };
                // Among splits, the pane in front stands out from the others:
                // its outline takes the accent and theirs fade, as set in
                // Appearance. Both follow focus with a short fade.
                let active = self.pane_focus.active == Some(session_id);
                let highlight = split && self.settings.highlight_active_pane;
                let dim = split && self.settings.dim_inactive_panes;
                let fading = self.pane_focus.fading(session_id).filter(|_| split);
                let lit_edge = gpui::Rgba {
                    a: ACTIVE_PANE_EDGE_ALPHA,
                    ..colors().accent
                };
                // In Glass the card's rim draws the quiet outline, and a
                // visible border would clip it, so the border stays clear;
                // a flat pane has no outline of its own. It is the accent's
                // clear version so a fade to the accent never passes through
                // another color.
                let outlined = !theme::glass() && !flat;
                let quiet_edge = if outlined {
                    colors().border_subtle
                } else {
                    gpui::Rgba { a: 0.0, ..lit_edge }
                };
                let edge = if highlight {
                    if active { lit_edge } else { quiet_edge }
                } else if split && highlighted && outlined {
                    // Without the highlight, the focused outline only brightens.
                    mix(quiet_edge, colors().muted, 0.28)
                } else {
                    quiet_edge
                };
                let content_opacity = if dim && !active {
                    INACTIVE_PANE_OPACITY
                } else {
                    1.0
                };
                // A single terminal under the horizontal strip already
                // has a title. Continue its program surface to the top edge.
                let grip = if !can_drag {
                    let surface = terminal
                        .as_ref()
                        .and_then(|terminal| terminal.read(cx).program_surface());
                    div()
                        .h(px(PANE_GRIP_HEIGHT))
                        .flex_none()
                        .rounded_t(px(CARD_RADIUS - 1.0))
                        .when_some(surface, |grip, surface| {
                            grip.bg(surface_tint(surface.into(), colors().terminal))
                        })
                        .into_any_element()
                } else {
                    self.pane_header(
                        drag,
                        identity
                            .as_ref()
                            .map_or(Tile::TERMINAL, |identity| identity.tile),
                        pane_count > 1,
                        cx,
                    )
                };
                let body = div()
                    .flex_1()
                    .min_h(px(0.0))
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .child(grip)
                    .when(self.chats.contains_key(&session_id), |body| {
                        body.child(self.chat_view(session_id, available_width, window, cx))
                    })
                    .when_some(terminal, |body, terminal| {
                        body.child(
                            div()
                                .flex_1()
                                .min_h(px(0.0))
                                .min_w(px(0.0))
                                .overflow_hidden()
                                .child(terminal),
                        )
                    });
                let body = match fading.filter(|_| dim) {
                    Some((generation, gained)) => body
                        .with_animation(
                            SharedString::from(format!("pane-content-{session_id}-{generation}")),
                            Animation::new(PANE_FOCUS_FADE).with_easing(gpui::ease_out_quint()),
                            move |body, progress| {
                                let (from, to) = if gained {
                                    (INACTIVE_PANE_OPACITY, 1.0)
                                } else {
                                    (1.0, INACTIVE_PANE_OPACITY)
                                };
                                body.opacity(from + (to - from) * progress)
                            },
                        )
                        .into_any_element(),
                    None => body
                        .when(content_opacity < 1.0, |body| body.opacity(content_opacity))
                        .into_any_element(),
                };
                let pane = if flat {
                    div().relative().overflow_hidden()
                } else {
                    card(colors().terminal)
                        .border_color(edge)
                        .when(joined, |panel| panel.rounded_r(px(0.0)).border_r(px(0.0)))
                };
                let pane = pane
                    .id(SharedString::from(format!("pane-{session_id}")))
                    .debug_selector(move || format!("pane-{session_id}"))
                    .size_full()
                    .min_w(px(80.0))
                    .min_h(px(48.0))
                    .flex()
                    .flex_col()
                    .when(is_source, |pane| pane.opacity(0.55))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, window, cx| {
                            this.close_context_menu(cx);
                            this.select_terminal(session_id, window, cx);
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                            this.select_terminal(session_id, window, cx);
                            let x: f32 = event.position.x.into();
                            let y: f32 = event.position.y.into();
                            this.open_context_menu(ContextMenuKind::Pane { session_id }, x, y, cx);
                            cx.stop_propagation();
                        }),
                    )
                    .child(body)
                    // GPUI registers drop listeners while laying out the element. Keep this
                    // transparent target mounted before a drag begins; mounting it only once a
                    // drag is active means it never receives the drop that started that drag.
                    .child(
                        div()
                            .id(SharedString::from(format!("pane-drop-{session_id}")))
                            .absolute()
                            .top_0()
                            .left_0()
                            .right_0()
                            .bottom_0()
                            .rounded(px(CARD_RADIUS - 1.0))
                            .can_drop(move |value, _, _| {
                                value.is::<ExplorerPath>()
                                    || value.is::<gpui::ExternalPaths>()
                                    || value
                                        .downcast_ref::<PaneDrag>()
                                        .is_some_and(|drag| drag.session_id != session_id)
                            })
                            .drag_over::<ExplorerPath>(|style, _, _, _| {
                                style
                                    .border_2()
                                    .border_color(colors().accent)
                                    .bg(colors().selection)
                            })
                            .drag_over::<gpui::ExternalPaths>(|style, _, _, _| {
                                style
                                    .border_2()
                                    .border_color(colors().accent)
                                    .bg(colors().selection)
                            })
                            .on_drop(cx.listener(move |this, file: &ExplorerPath, window, cx| {
                                this.drop_paths_in_pane(
                                    session_id,
                                    std::slice::from_ref(&file.0),
                                    window,
                                    cx,
                                );
                            }))
                            .on_drop(cx.listener(
                                move |this, files: &gpui::ExternalPaths, window, cx| {
                                    this.drop_paths_in_pane(session_id, files.paths(), window, cx);
                                },
                            ))
                            .drag_over::<PaneDrag>(|style, _, _, _| {
                                style
                                    .border_2()
                                    .border_color(colors().accent)
                                    .bg(colors().selection)
                            })
                            .on_drop(cx.listener(move |this, drag: &PaneDrag, window, cx| {
                                this.swap_panes(drag.session_id, session_id, window, cx);
                            })),
                    )
                    .child(self.pane_tab_drop_targets(session_id, cx));
                let fade_edge = move |progress: f32, gained: bool| {
                    let (from, to) = if gained {
                        (quiet_edge, lit_edge)
                    } else {
                        (lit_edge, quiet_edge)
                    };
                    mix(from, to, progress)
                };
                let edge_animation = fading.filter(|_| highlight).map(|(generation, gained)| {
                    (
                        SharedString::from(format!("pane-edge-{session_id}-{generation}")),
                        gained,
                    )
                });
                if flat {
                    // A flat pane draws its outline over its content instead:
                    // the shared card's border is not its own.
                    let outline = pane_outline(corners).border_color(edge);
                    let outline = match edge_animation {
                        Some((id, gained)) => outline
                            .with_animation(
                                id,
                                Animation::new(PANE_FOCUS_FADE).with_easing(gpui::ease_out_quint()),
                                move |outline, progress| {
                                    outline.border_color(fade_edge(progress, gained))
                                },
                            )
                            .into_any_element(),
                        None => outline.into_any_element(),
                    };
                    return pane.child(outline).into_any_element();
                }
                match edge_animation {
                    Some((id, gained)) => pane
                        .with_animation(
                            id,
                            Animation::new(PANE_FOCUS_FADE).with_easing(gpui::ease_out_quint()),
                            move |pane, progress| pane.border_color(fade_edge(progress, gained)),
                        )
                        .into_any_element(),
                    None => pane.into_any_element(),
                }
            }
            PaneLayoutSnapshot::Split {
                axis,
                ratio,
                first,
                second,
            } => {
                let axis = *axis;
                let fraction = f32::from(*ratio) / 10_000.0;
                let mut first_path = path.clone();
                first_path.push(PaneBranch::First);
                let mut second_path = path.clone();
                second_path.push(PaneBranch::Second);
                let (first_corners, second_corners) = split_corners(corners, axis);
                // Resolve the chat controls in the same frame as the split.
                // The first pane owns its fraction and the second absorbs the gutter.
                let (first_width, second_width) = if axis == WorkspaceSplitAxis::Horizontal {
                    let first = available_width * fraction;
                    let gutter = if self.settings.compact_panes {
                        1.0
                    } else {
                        super::PANEL_GAP
                    };
                    (first, (available_width - first - gutter).max(0.0))
                } else {
                    (available_width, available_width)
                };
                let first = self.render_pane_layout(
                    first,
                    first_width,
                    first_path,
                    first_corners,
                    window,
                    cx,
                );
                let second = self.render_pane_layout(
                    second,
                    second_width,
                    second_path,
                    second_corners,
                    window,
                    cx,
                );
                let divider_id = format!(
                    "pane-divider-{}",
                    path.iter()
                        .map(|branch| match branch {
                            PaneBranch::First => '0',
                            PaneBranch::Second => '1',
                        })
                        .collect::<String>()
                );
                let drag = PaneDividerDrag {
                    path: path.clone(),
                    axis,
                };
                let on_drag = move |drag: &PaneDividerDrag,
                                    _: gpui::Point<Pixels>,
                                    _: &mut Window,
                                    cx: &mut App| {
                    cx.new(|_| PaneDividerDragView { axis: drag.axis })
                };
                // Compact splits divide their panes with a hairline; a wider
                // grab area over it, laid on last, keeps it easy to drag.
                let compact = self.settings.compact_panes;
                let (divider, grab) = if compact {
                    let line = div().flex_none().bg(colors().border_subtle);
                    let line = match axis {
                        WorkspaceSplitAxis::Horizontal => line.w(px(1.0)).h_full(),
                        WorkspaceSplitAxis::Vertical => line.h(px(1.0)).w_full(),
                    };
                    let grab =
                        compact_divider_grab(divider_id, axis, fraction).on_drag(drag, on_drag);
                    (line.into_any_element(), Some(grab))
                } else {
                    let gutter = split_gutter(divider_id, axis).on_drag(drag, on_drag);
                    (gutter.into_any_element(), None)
                };
                let listener_path = path;
                div()
                    .relative()
                    .size_full()
                    .min_w(px(0.0))
                    .min_h(px(0.0))
                    .flex()
                    .when(axis == WorkspaceSplitAxis::Horizontal, |split| {
                        split.flex_row()
                    })
                    .when(axis == WorkspaceSplitAxis::Vertical, |split| {
                        split.flex_col()
                    })
                    .on_drag_move(cx.listener(
                        move |this, event: &DragMoveEvent<PaneDividerDrag>, _, cx| {
                            let drag = event.drag(cx).clone();
                            if drag.path != listener_path || drag.axis != axis {
                                return;
                            }
                            let (offset, length): (f32, f32) = match axis {
                                WorkspaceSplitAxis::Horizontal => (
                                    (event.event.position.x - event.bounds.left()).into(),
                                    event.bounds.size.width.into(),
                                ),
                                WorkspaceSplitAxis::Vertical => (
                                    (event.event.position.y - event.bounds.top()).into(),
                                    event.bounds.size.height.into(),
                                ),
                            };
                            if length <= 0.0 {
                                return;
                            }
                            let ratio = ((offset / length) * 10_000.0).round() as u16;
                            if this.snapshot.set_selected_split_ratio(&drag.path, ratio) {
                                this.pane_resize_dirty = true;
                                cx.notify();
                            }
                        },
                    ))
                    .child(
                        div()
                            .min_w(px(0.0))
                            .min_h(px(0.0))
                            .flex_none()
                            .when(axis == WorkspaceSplitAxis::Horizontal, |pane| {
                                pane.w(relative(fraction)).h_full()
                            })
                            .when(axis == WorkspaceSplitAxis::Vertical, |pane| {
                                pane.h(relative(fraction)).w_full()
                            })
                            .child(first),
                    )
                    .child(divider)
                    .child(div().min_w(px(0.0)).min_h(px(0.0)).flex_1().child(second))
                    .children(grab)
                    .into_any_element()
            }
        }
    }

    /// The title moves a split pane.
    /// Keep the buttons outside the drag target so a click on an inactive
    /// pane always acts on that pane and never starts a reorder.
    fn pane_header(
        &self,
        drag: PaneDrag,
        tile: Tile,
        can_zoom: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let session_id = drag.session_id;
        let active = self.pane_focus.active == Some(session_id);
        let zoomed = self
            .snapshot
            .selected_tab()
            .is_some_and(|tab| tab.zoomed_session_id == Some(session_id));
        let space = self
            .snapshot
            .selected_project()
            .map(|project| project.name.as_str());
        let button = |id: &str, icon, label| {
            card_header_button(
                format!("pane-{id}-{session_id}"),
                icon,
                label,
                colors().terminal,
            )
        };
        let grip = div()
            .id(SharedString::from(format!("pane-grip-{session_id}")))
            .debug_selector(move || format!("pane-grip-{session_id}"))
            .h_full()
            .flex_1()
            .min_w(px(0.0))
            .overflow_hidden()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(tile.render(TAB_TILE_SIZE))
            .child(pane_title(space, drag.title.clone(), active))
            .map(|grip| {
                grip.cursor_move()
                    .on_drag(drag, |drag, offset, _, cx| drag.preview(offset, cx))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                            this.reorder_drag = Some(ReorderDrag::Pane(session_id));
                            if can_zoom && event.click_count == 2 {
                                this.toggle_pane_zoom_for(session_id, window, cx);
                            }
                        }),
                    )
            });
        div()
            .w_full()
            .h(px(PANE_HEADER_HEIGHT))
            .flex_none()
            .flex()
            .items_center()
            .pl(px(8.0))
            .pr(px(6.0))
            .gap(px(3.0))
            .border_b_1()
            .border_color(colors().border_subtle)
            .child(grip)
            .child(
                button("options", "chrome-icons/ellipsis.svg", "Pane actions").on_click(
                    cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
                        let point = event.position();
                        this.open_context_menu(
                            ContextMenuKind::Pane { session_id },
                            point.x.into(),
                            point.y.into(),
                            cx,
                        );
                    }),
                ),
            )
            .when(can_zoom, |header| {
                let (icon, label) = if zoomed {
                    ("chrome-icons/minimize.svg", "Restore panes · ⇧⌘↵")
                } else {
                    ("chrome-icons/maximize.svg", "Zoom pane · ⇧⌘↵")
                };
                header.child(button("zoom", icon, label).on_click(cx.listener(
                    move |this, _, window, cx| {
                        this.toggle_pane_zoom_for(session_id, window, cx);
                    },
                )))
            })
            .child(
                button("close", "chrome-icons/close.svg", "Close pane · ⌘W").on_click(cx.listener(
                    move |this, _, window, cx| {
                        this.close_pane(session_id, window, cx);
                    },
                )),
            )
            .into_any_element()
    }

    pub(super) fn split_pane_for(
        &mut self,
        session_id: Uuid,
        direction: PaneSplitDirection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.snapshot.select_terminal_global(session_id) {
            self.split_pane(direction, window, cx);
        }
    }

    /// Enlarges a pane to fill its tab, or restores the split.
    pub(super) fn toggle_pane_zoom_for(
        &mut self,
        session_id: Uuid,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.snapshot.select_terminal_global(session_id)
            && self.snapshot.toggle_selected_pane_zoom()
        {
            self.sync_terminal_surface_visibility(cx);
            self.persist(cx);
            self.focus_selected_terminal(window, cx);
            cx.notify();
        }
    }

    pub(super) fn close_pane(
        &mut self,
        session_id: Uuid,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.snapshot.close_terminal(session_id) {
            self.follow_spaces();
            self.reconcile_terminal_views(cx);
            self.sync_diff_root(cx);
            self.refresh_project_files(cx);
            self.persist(cx);
            self.focus_selected_terminal(window, cx);
        }
    }

    /// The space's tab that holds `session_id`.
    pub(super) fn tab_of_session(
        &self,
        session_id: Uuid,
    ) -> Option<&crate::domain::workspace::TabSnapshot> {
        self.snapshot
            .selected_workspace()?
            .tabs
            .iter()
            .find(|tab| tab.sessions.iter().any(|session| session.id == session_id))
    }

    pub(super) fn close_tab(&mut self, tab_id: Uuid, window: &mut Window, cx: &mut Context<Self>) {
        let review_in_front = self.review_covers_terminal(cx);
        let closing_selected = self
            .snapshot
            .selected_tab()
            .is_some_and(|tab| tab.id == tab_id);
        if self.snapshot.close_tab(tab_id) {
            self.reconcile_terminal_views(cx);
            if closing_selected && !review_in_front {
                self.show_terminal_tab(window, cx);
            } else {
                self.persist(cx);
            }
            cx.notify();
        }
    }

    pub(super) fn terminal_canvas(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let tab = self.snapshot.selected_tab();
        let (tab_id, active) = (
            tab.map(|tab| tab.id),
            tab.and_then(|tab| tab.selected_session_id),
        );
        self.pane_focus.observe(tab_id, active);
        let layout = self.snapshot.selected_tab().map(|tab| {
            tab.zoomed_session_id
                .map_or_else(|| tab.layout.clone(), PaneLayoutSnapshot::terminal)
        });
        let panes = layout.as_ref().map(|layout| {
            let mut width = self.center_content_width();
            if self.review_visible(cx) && !self.review_covers_terminal(cx) {
                width = match self.review_split_direction {
                    PaneSplitDirection::Left => {
                        width * (1.0 - self.settings.review_split) - super::PANEL_GAP
                    }
                    PaneSplitDirection::Right => width * self.settings.review_split,
                    _ => width,
                };
            }
            self.render_pane_layout(layout, width, Vec::new(), Corners::all(true), window, cx)
        });
        let is_empty = panes.is_none();
        // Each pane draws its own card; with none, or with a compact split's
        // panes lying flat on one, the canvas is the card.
        let shared = is_empty || self.settings.compact_panes && self.center_has_splits();
        let canvas = if shared {
            card(colors().terminal).when(self.joined_inspector(cx), |panel| {
                panel.rounded_r(px(0.0)).border_r(px(0.0))
            })
        } else {
            div().relative().overflow_hidden()
        };
        canvas
            .flex_1()
            .min_h(px(0.0))
            .when_some(panes, |canvas, panes| canvas.child(panes))
            .when(is_empty, |canvas| {
                canvas.child(self.empty_project_content(cx))
            })
    }

    /// Pane commands act on what the user sees: a full-tab review steps
    /// aside for the terminal first.
    fn reveal_terminal(&mut self, cx: &mut Context<Self>) {
        if self.review_covers_terminal(cx) {
            self.review_tab_active = false;
            self.sync_terminal_surface_visibility(cx);
            self.sync_git_panel_visibility(cx);
        }
    }

    pub(super) fn split_pane(
        &mut self,
        direction: PaneSplitDirection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_section(WorkspaceSection::Workspace, window, cx);
        self.reveal_terminal(cx);
        self.capture_selected_working_directory(cx);
        if let Some(session_id) = self.snapshot.split_selected_terminal(direction) {
            self.reconcile_terminal_views(cx);
            self.sync_diff_root(cx);
            self.persist(cx);
            self.focus_terminal(session_id, window, cx);
        }
    }

    pub(super) fn focus_pane(
        &mut self,
        direction: PaneFocusDirection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_section(WorkspaceSection::Workspace, window, cx);
        self.reveal_terminal(cx);
        if self.snapshot.focus_terminal(direction) {
            self.terminal_selection_changed(cx);
        }
        self.focus_selected_terminal(window, cx);
    }

    pub(super) fn cycle_pane(
        &mut self,
        offset: isize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_section(WorkspaceSection::Workspace, window, cx);
        self.reveal_terminal(cx);
        if self.snapshot.cycle_terminal(offset) {
            self.terminal_selection_changed(cx);
        }
        self.focus_selected_terminal(window, cx);
    }

    pub(super) fn resize_pane(&mut self, direction: PaneResizeDirection, cx: &mut Context<Self>) {
        if self.workspace_section != WorkspaceSection::Workspace {
            return;
        }
        self.reveal_terminal(cx);
        if self.snapshot.resize_selected_pane(direction) {
            self.persist(cx);
        }
    }

    /// A press that ends without a drag was a click, so the row it marked as a
    /// reorder source is not moving. Runs in the capture phase because a
    /// row's click handler stops the release before it reaches the root, and a
    /// stale source would make the next drag of any kind (resizing Agents, a
    /// file from Finder) open a reorder gap in its list.
    pub(super) fn forget_unstarted_reorder(
        &mut self,
        _: &MouseUpEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !cx.has_active_drag() && self.reorder_drag.take().is_some() {
            cx.notify();
        }
    }

    pub(super) fn finish_pane_resize(
        &mut self,
        _: &MouseUpEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pane_drop_preview = None;
        self.tab_strip_drop = None;
        self.project_drop = None;
        if self.pane_resize_dirty {
            self.pane_resize_dirty = false;
            self.persist(cx);
        }
        if self.sidebar_resize_dirty {
            self.sidebar_resize_dirty = false;
            self.persist_settings(cx);
        }
        if self.reorder_drag.take().is_some() {
            cx.notify();
        }
    }

    pub(super) fn swap_panes(
        &mut self,
        from: Uuid,
        onto: Uuid,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.reorder_drag = None;
        if self.snapshot.swap_tab_terminals(from, onto) {
            self.terminal_selection_changed(cx);
            self.focus_terminal(from, window, cx);
        }
        cx.notify();
    }

    pub(super) fn equalize_panes(
        &mut self,
        _: &EqualizePanes,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.workspace_section != WorkspaceSection::Workspace {
            return;
        }
        self.reveal_terminal(cx);
        if self.snapshot.equalize_selected_panes() {
            self.persist(cx);
        }
    }

    pub(super) fn toggle_pane_zoom(
        &mut self,
        _: &TogglePaneZoom,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_section(WorkspaceSection::Workspace, window, cx);
        if let Some(session) = self.snapshot.selected_session().map(|item| item.id) {
            self.reveal_terminal(cx);
            self.toggle_pane_zoom_for(session, window, cx);
        }
    }
}

#[cfg(test)]
mod split_corner_tests {
    use super::*;

    #[test]
    fn each_side_of_a_split_keeps_the_corners_it_reaches() {
        let corners = |top_left, top_right, bottom_right, bottom_left| Corners {
            top_left,
            top_right,
            bottom_right,
            bottom_left,
        };
        let (left, right) = split_corners(Corners::all(true), WorkspaceSplitAxis::Horizontal);
        assert_eq!(left, corners(true, false, false, true));
        assert_eq!(right, corners(false, true, true, false));

        // The right half split again: only its outer corners stay rounded.
        let (top, bottom) = split_corners(right, WorkspaceSplitAxis::Vertical);
        assert_eq!(top, corners(false, true, false, false));
        assert_eq!(bottom, corners(false, false, true, false));
    }
}

#[cfg(test)]
mod pane_focus_tests {
    use super::*;

    #[test]
    fn focus_fades_only_between_panes_of_one_tab() {
        let (tab, other_tab) = (Uuid::new_v4(), Uuid::new_v4());
        let (left, right, elsewhere) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let mut focus = PaneFocus::default();

        // The first pane seen has nothing to fade from.
        focus.observe(Some(tab), Some(left));
        assert_eq!(focus.fading(left), None);

        // Moving within the tab fades the new pane in and the old one out.
        focus.observe(Some(tab), Some(right));
        assert_eq!(focus.fading(right), Some((1, true)));
        assert_eq!(focus.fading(left), Some((1, false)));
        assert_eq!(focus.fading(elsewhere), None);

        // Seeing the same pane again changes nothing.
        focus.observe(Some(tab), Some(right));
        assert_eq!(focus.fading(right), Some((1, true)));

        // Another tab shows its panes as they are.
        focus.observe(Some(other_tab), Some(elsewhere));
        assert_eq!(focus.fading(elsewhere), None);
        assert_eq!(focus.fading(right), None);

        // Each move gets an animation of its own.
        focus.observe(Some(other_tab), Some(left));
        assert_eq!(focus.fading(left), Some((2, true)));
    }
}
