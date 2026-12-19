//! Workspace state and coordination. Feature modules share this view's state:
//! settings owns its pages and automation resolves agent activity.
//! None of them introduces a second workspace model.

mod actions;
mod activity;
mod automation;
mod bootstrap;
mod chat;
mod chrome;
mod context_menu;
mod drag;
mod empty_space;
mod explorer;
mod files;
mod input;
mod navigation;
mod palette;
mod panes;
mod projects;
mod settings;
mod spaces;
mod status_bar;
mod storage;
mod tab_drag;
mod tab_scroll;
mod tabs;
mod terminals;
mod titlebar;
mod types;
mod work_inbox;

use automation::HookAgentPresence;
pub(crate) use chat::ChatScroll;
use chrome::*;
pub(crate) use chrome::{icon_button, sidebar_tooltip};
pub(crate) use drag::*;
pub(crate) use files::{file_tree_icon, file_tree_icon_color};
use settings::SettingsPage;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    Context, DragMoveEvent, Entity, FocusHandle, IntoElement, MouseButton, ParentElement, Render,
    SharedString, Styled, Subscription, Task, Timer, Window, div, prelude::*, px,
};
use uuid::Uuid;

use crate::domain::workspace::{PaneSplitDirection, WorkspaceSnapshot};
use crate::infrastructure::automation::{AgentHookStatus, AutomationServer};
use crate::infrastructure::editor::InstalledEditor;
use crate::infrastructure::keep_awake::KeepAwake;
use crate::infrastructure::notifications::AgentActivitySnapshot;
use crate::infrastructure::persistence::{PersistenceQueue, WorkspaceRepository};
use crate::infrastructure::settings::{
    AppSettings, MAX_LEFT_SIDEBAR_WIDTH, MAX_RIGHT_SIDEBAR_WIDTH, MIN_LEFT_SIDEBAR_WIDTH,
    MIN_RIGHT_SIDEBAR_WIDTH, SettingsRepository,
};
use crate::ports::files::FileSystemPort;
use crate::ports::git::GitPort;
use crate::ports::terminal::TerminalAgentPresence;
use crate::ports::terminal::TerminalPort;
use crate::ui::diff_view::{DiffFileIndexView, DiffView};
use crate::ui::terminal::TerminalView;
use crate::ui::theme::{colors, frame_surface, window_surface};

const TITLEBAR_HEIGHT: f32 = 40.0;
/// Open/close duration — short enough to feel snappy, long enough to read as motion.
const SIDEBAR_ANIM_DURATION: Duration = Duration::from_millis(160);
/// ~60 fps ticks; only runs while a sidebar is mid-animation.
const SIDEBAR_ANIM_FRAME: Duration = Duration::from_millis(16);
pub(super) use types::*;

/// Derive narrower display widths without overwriting the widths that
/// the user dragged to. Restore them as soon as the window has room.
fn fitted_sidebars(viewport: f32, left: f32, right: f32, lp: f32, rp: f32) -> (f32, f32) {
    let minimum = MIN_LEFT_SIDEBAR_WIDTH * lp + MIN_RIGHT_SIDEBAR_WIDTH * rp;
    let extra = (left - MIN_LEFT_SIDEBAR_WIDTH) * lp + (right - MIN_RIGHT_SIDEBAR_WIDTH) * rp;
    if extra <= 0.0 || minimum + extra + 386.0 <= viewport {
        return (left, right);
    }
    let scale = ((viewport - 386.0 - minimum) / extra).clamp(0.0, 1.0);
    (
        MIN_LEFT_SIDEBAR_WIDTH + ((left - MIN_LEFT_SIDEBAR_WIDTH) * scale).floor(),
        MIN_RIGHT_SIDEBAR_WIDTH + ((right - MIN_RIGHT_SIDEBAR_WIDTH) * scale).floor(),
    )
}

pub struct WorkspaceView {
    snapshot: WorkspaceSnapshot,
    repository: WorkspaceRepository,
    settings_repository: SettingsRepository,
    settings: AppSettings,
    launch_directory: PathBuf,
    terminal_port: Arc<dyn TerminalPort>,
    file_port: Arc<dyn FileSystemPort>,
    git_port: Arc<dyn GitPort>,
    branch_summary: Option<(PathBuf, crate::ports::git::GitBranchSummary)>,
    project_diff_stats: HashMap<PathBuf, projects::ProjectDiffStats>,
    /// Checked-out branch per project root, shown on its agent cards.
    project_branches: HashMap<PathBuf, String>,
    _status_task: Option<Task<()>>,
    keep_awake: KeepAwake,
    keep_awake_error: Option<SharedString>,
    diff_view: Entity<DiffView>,
    diff_file_index: Entity<DiffFileIndexView>,
    _diff_subscription: Subscription,
    pending_focus_session: Option<Uuid>,
    chats: HashMap<Uuid, chat::ChatPane>,
    chat_catalog: chat::ChatCatalog,
    terminals: HashMap<Uuid, Entity<TerminalView>>,
    terminal_subscriptions: HashMap<Uuid, Subscription>,
    visible_surfaces: HashSet<Uuid>,
    /// Restored shells start when first shown. Explicit launches are always immediate.
    deferred_terminals: HashSet<Uuid>,
    /// External paste token → destination pane. DiffView owns the comments.
    pending_review_pastes: HashMap<Uuid, Uuid>,
    automation_tokens: HashMap<Uuid, Uuid>,
    automation: Option<(AutomationServer, Task<()>)>,
    agent_presence: HashMap<Uuid, TerminalAgentPresence>,
    hook_agent_presence: HashMap<Uuid, HookAgentPresence>,
    /// Display names assigned by the user or an automation. Agent identity
    /// and process lifetime do not own these names; closing the pane does.
    pane_names: HashMap<Uuid, String>,
    agent_activity_seen: HashMap<Uuid, AgentActivitySnapshot>,
    /// Last desktop notification an agent asked for, per pane, to rate-limit them.
    agent_notification_requests: HashMap<Uuid, Instant>,
    /// When each agent entered its current state, for the sidebar's Agents list.
    agent_state_since: HashMap<Uuid, Instant>,
    _agent_clock_task: Option<Task<()>>,
    /// Redraws moving ripples while a space's agents work.
    /// Only one of Activity or live conversations can be in front.
    redraw_clock: Option<(Duration, Task<()>)>,
    arcade: empty_space::ArcadeState,
    agent_hook_status: Option<AgentHookStatus>,
    agent_hook_error: Option<SharedString>,
    agent_hook_task: Option<Task<()>>,
    window_is_active: bool,
    focus_handle: FocusHandle,
    /// Visual open amount for the left sidebar (`0.0` closed … `1.0` open).
    left_sidebar_progress: f32,
    /// The live width can differ from a restored or full-screen frame.
    viewport_width: f32,
    sidebar_layout: navigation::SidebarLayout,
    workspace_section: WorkspaceSection,
    /// The open review's tab is in front of the terminal tabs.
    review_tab_active: bool,
    review_split_direction: PaneSplitDirection,
    review_docked_tab_id: Option<Uuid>,
    pane_drop_preview: Option<(Uuid, PaneSplitDirection)>,
    tab_strip_drop: Option<TabStripDrop>,
    tab_motion: SlotMotion<crate::domain::workspace::WorkspaceTabId>,
    /// Width of a tab in the strip, which is the distance a reordered tab slides.
    tab_scroll: tab_scroll::TabScroll,
    /// The pane each tab shows in front, to animate a change of focus.
    tab_fronts: RefCell<HashMap<Uuid, panes::TabFront>>,
    tab_front_motions: Cell<u64>,
    /// Pinned and unpinned sections slide independently.
    project_motion: RefCell<[SlotMotion<Uuid>; 2]>,
    /// The project a dragged one lands before; `Some(None)` is the end.
    project_drop: Option<Option<Uuid>>,
    navigation: tabs::Navigation,
    work_inbox: work_inbox::WorkInbox,
    expanded_directories: HashSet<PathBuf>,
    project_files_root: Option<PathBuf>,
    project_files: Arc<Vec<ProjectFileRow>>,
    selected_file_path: Option<PathBuf>,
    file_error: Option<SharedString>,
    palette: palette::PaletteState,
    settings_page: SettingsPage,
    theme_query: String,
    context_menu: Option<ContextMenuState>,
    /// The tool tabs each space's strip holds, after its own tabs.
    tool_tabs: HashSet<(Uuid, ToolTab)>,
    activity: activity::ActivityState,
    ide_menu_open: bool,
    ide_discovering: bool,
    installed_editors: Vec<InstalledEditor>,
    ide_icons: HashMap<&'static str, Arc<gpui::Image>>,
    rename_prompt: Option<RenamePrompt>,
    /// Visual open amount for the right sidebar (`0.0` closed … `1.0` open).
    right_sidebar_progress: f32,
    right_sidebar_mode: RightSidebarMode,
    sidebar_anim_token: u64,
    _sidebar_anim_task: Option<Task<()>>,
    initial_terminal_focus_pending: bool,
    pane_resize_dirty: bool,
    sidebar_resize_dirty: bool,
    reorder_drag: Option<ReorderDrag>,
    dismissed_banner_errors: HashSet<SharedString>,
    persistence_error: Option<SharedString>,
    workspace_save_error: Option<SharedString>,
    settings_save_error: Option<SharedString>,
    workspace_load_error: Option<SharedString>,
    settings_load_error: Option<SharedString>,
    persistence_queue: Option<PersistenceQueue>,
    _persistence_result_task: Option<Task<()>>,
    persist_generation: u64,
    _persist_task: Option<Task<()>>,
    settings_generation: u64,
    files_request_id: u64,
    _files_task: Option<Task<()>>,
    files_watch: Option<files::FilesWatch>,
    _open_ide_task: Option<Task<()>>,
    home_directory: Option<PathBuf>,
    /// Subscribed once so system light/dark flips re-resolve the palette.
    _appearance_subscription: Option<Subscription>,
    /// The native backdrop last set on the window: blurred glass for dark
    /// palettes, solid for light ones and with transparency off.
    window_backdrop: Option<gpui::WindowBackgroundAppearance>,
    /// Which pane of the selected tab is in front, to fade the highlight
    /// from one pane to another as focus moves.
    pane_focus: panes::PaneFocus,
    _activation_subscription: Option<Subscription>,
    _window_bounds_subscription: Option<Subscription>,
    window_size_persist_generation: u64,
    _window_size_persist_task: Option<Task<()>>,
}

pub struct WorkspaceDependencies {
    pub repository: WorkspaceRepository,
    pub settings_repository: SettingsRepository,
    pub initial_settings: anyhow::Result<AppSettings>,
    pub terminal_port: Arc<dyn TerminalPort>,
    pub file_port: Arc<dyn FileSystemPort>,
    pub git_port: Arc<dyn GitPort>,
}

impl WorkspaceView {
    /// The right sidebar stays as it was when Repository or Activity comes
    /// forward; only Settings, which takes the whole window, sets it aside.
    pub(super) fn right_sidebar_allowed(&self) -> bool {
        self.workspace_section != WorkspaceSection::Settings
    }

    fn sync_panel_visibility(&mut self, cx: &mut Context<Self>) {
        let sidebar = self.right_sidebar_allowed()
            && (self.settings.right_sidebar_visible || self.right_sidebar_progress > 0.001);
        let visible = self.has_project_context() && (self.review_visible(cx) || sidebar);
        self.diff_view
            .update(cx, |diff_view, cx| diff_view.set_panel_visible(visible, cx));
        self.sync_inbox_poll(
            self.has_project_context()
                && sidebar
                && self.right_sidebar_mode == RightSidebarMode::Diff,
            cx,
        );
        self.sync_activity_poll(cx);
    }

    fn sync_diff_root(&mut self, cx: &mut Context<Self>) {
        if !self.has_project_context() {
            self.diff_view
                .update(cx, |diff, cx| diff.set_review_expanded(false, cx));
            self.sync_panel_visibility(cx);
            return;
        }
        let root = self.project_root();
        self.diff_view
            .update(cx, |diff_view, cx| diff_view.set_root(root, cx));
    }

    /// The space's folder: the repository its selected terminal is in, kept
    /// up to date by `follow_selected_space` rather than read from the live cwd.
    fn project_root(&self) -> PathBuf {
        self.snapshot
            .selected_project()
            .and_then(|project| project.directory())
            .map(PathBuf::from)
            .or_else(|| {
                self.snapshot
                    .selected_session()
                    .map(|session| PathBuf::from(&session.working_directory))
            })
            .unwrap_or_else(|| self.launch_directory.clone())
    }

    fn has_project_context(&self) -> bool {
        self.snapshot.selected_project().is_some_and(|project| {
            project.directory().is_some() || self.snapshot.selected_session().is_some()
        })
    }

    fn toggle_workspace_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.right_sidebar_allowed() {
            self.set_workspace_mode(self.right_sidebar_mode, cx);
            self.focus_selected_terminal(window, cx);
            return;
        }
        self.set_right_sidebar_visible(!self.settings.right_sidebar_visible, true, cx);
        if self.settings.right_sidebar_visible {
            self.sync_diff_root(cx);
        }
    }

    /// Desired open/closed state for the left sidebar, with a light width animation.
    fn set_left_sidebar_visible(&mut self, visible: bool, persist: bool, cx: &mut Context<Self>) {
        if self.settings.left_sidebar_visible == visible {
            // Caller may have changed mode/content; repaint without restarting motion.
            cx.notify();
            return;
        }
        self.settings.left_sidebar_visible = visible;
        if persist {
            self.persist_settings(cx);
        }
        self.start_sidebar_animation(cx);
    }

    /// Desired open/closed state for the right sidebar, with a light width animation.
    fn set_right_sidebar_visible(&mut self, visible: bool, persist: bool, cx: &mut Context<Self>) {
        if self.settings.right_sidebar_visible == visible {
            self.sync_panel_visibility(cx);
            self.sync_files_watcher(cx);
            cx.notify();
            return;
        }
        self.settings.right_sidebar_visible = visible;
        self.sync_panel_visibility(cx);
        if persist {
            self.persist_settings(cx);
        }
        self.start_sidebar_animation(cx);
        self.sync_files_watcher(cx);
    }

    /// Interpolates left/right sidebar progress toward their targets (~160ms ease-out).
    /// Cheap: only schedules frames while mid-animation; drops previous task on restart.
    fn start_sidebar_animation(&mut self, cx: &mut Context<Self>) {
        let left_to = if self.settings.left_sidebar_visible {
            1.0
        } else {
            0.0
        };
        let right_to = if self.settings.right_sidebar_visible {
            1.0
        } else {
            0.0
        };
        let left_from = self.left_sidebar_progress;
        let right_from = self.right_sidebar_progress;

        if (left_from - left_to).abs() < 0.001 && (right_from - right_to).abs() < 0.001 {
            self.left_sidebar_progress = left_to;
            self.right_sidebar_progress = right_to;
            self._sidebar_anim_task = None;
            cx.notify();
            return;
        }

        let token = self.sidebar_anim_token.wrapping_add(1);
        self.sidebar_anim_token = token;
        let started = Instant::now();

        self._sidebar_anim_task = Some(cx.spawn(async move |this, cx| {
            loop {
                Timer::after(SIDEBAR_ANIM_FRAME).await;
                let cont = this
                    .update(cx, |this, cx| {
                        if this.sidebar_anim_token != token {
                            return false;
                        }
                        let t = (started.elapsed().as_secs_f32()
                            / SIDEBAR_ANIM_DURATION.as_secs_f32())
                        .min(1.0);
                        let eased = ease_out_cubic(t);
                        this.left_sidebar_progress = left_from + (left_to - left_from) * eased;
                        this.right_sidebar_progress = right_from + (right_to - right_from) * eased;
                        if t >= 1.0 {
                            this.left_sidebar_progress = left_to;
                            this.right_sidebar_progress = right_to;
                            this._sidebar_anim_task = None;
                            this.sync_panel_visibility(cx);
                            cx.notify();
                            return false;
                        }
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);
                if !cont {
                    break;
                }
            }
        }));
        cx.notify();
    }

    fn close_review(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.review_docked_tab_id = None;
        self.diff_view
            .update(cx, |diff, cx| diff.set_review_expanded(false, cx));
        self.sync_terminal_surface_visibility(cx);
        self.sync_panel_visibility(cx);
        self.focus_selected_terminal(window, cx);
        cx.notify();
    }

    fn sidebar_widths(&self) -> (f32, f32) {
        fitted_sidebars(
            self.viewport_width,
            self.settings.left_sidebar_width,
            self.settings.right_sidebar_width,
            self.left_sidebar_progress,
            if self.right_sidebar_allowed() {
                self.right_sidebar_progress
            } else {
                0.0
            },
        )
    }

    /// Use the same available width for inner navigation and responsive
    /// columns as the workspace uses to lay out its three panels.
    fn center_content_width(&self) -> f32 {
        let (left, right) = self.sidebar_widths();
        let occupied = |w: f32, p: f32| w * p + PANEL_GAP * (1.0 - p);
        (self.viewport_width
            - occupied(left, self.left_sidebar_progress)
            - occupied(right, self.right_sidebar_progress)
            - 2.0)
            .max(0.0)
    }

    fn left_sidebar_width(&self) -> f32 {
        self.sidebar_widths().0
    }
    fn right_sidebar_width(&self) -> f32 {
        self.sidebar_widths().1
    }

    // Join the inspector to a single workspace surface. Separate split
    // cards and the Glass rim keep their own margins.
    fn joined_inspector(&self, cx: &gpui::App) -> bool {
        self.right_sidebar_progress > 0.001
            && self.workspace_section == WorkspaceSection::Workspace
            && !self.review_visible(cx)
            && !crate::ui::theme::glass()
            && (!self.center_has_splits() || self.settings.compact_panes)
    }

    fn set_sidebar_width(&mut self, edge: SidebarResizeEdge, width: f32, cx: &mut Context<Self>) {
        let width = match edge {
            SidebarResizeEdge::Left => width.clamp(MIN_LEFT_SIDEBAR_WIDTH, MAX_LEFT_SIDEBAR_WIDTH),
            SidebarResizeEdge::Right => {
                width.clamp(MIN_RIGHT_SIDEBAR_WIDTH, MAX_RIGHT_SIDEBAR_WIDTH)
            }
        };
        let current = match edge {
            SidebarResizeEdge::Left => self.settings.left_sidebar_width,
            SidebarResizeEdge::Right => self.settings.right_sidebar_width,
        };
        if (current - width).abs() < 0.5 {
            return;
        }
        match edge {
            SidebarResizeEdge::Left => self.settings.left_sidebar_width = width,
            SidebarResizeEdge::Right => self.settings.right_sidebar_width = width,
        }
        self.sidebar_resize_dirty = true;
        cx.notify();
    }

    fn on_sidebar_resize_move(
        &mut self,
        event: &DragMoveEvent<SidebarResizeEdge>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let edge = *event.drag(cx);
        let x: f32 = event.event.position.x.into();
        let left: f32 = event.bounds.left().into();
        let right: f32 = event.bounds.right().into();
        let width = match edge {
            SidebarResizeEdge::Left => x - left,
            SidebarResizeEdge::Right => right - x,
        };
        self.set_sidebar_width(edge, width, cx);
    }

    fn sidebar_resize_handle(
        &self,
        id: &'static str,
        edge: SidebarResizeEdge,
        _cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let docked_end = matches!(edge, SidebarResizeEdge::Right);
        div()
            .id(id)
            .debug_selector(move || id.into())
            .absolute()
            .top_0()
            .bottom_0()
            .when(docked_end, |handle| handle.left_0())
            .when(!docked_end, |handle| handle.right_0())
            .w(px(8.0))
            .cursor_ew_resize()
            .on_drag(edge, |edge, _, _, cx| {
                let _ = edge;
                cx.new(|_| SidebarResizeDragView)
            })
    }

    fn sync_redraw_clock(&mut self, cx: &mut Context<Self>) {
        let interval = match self.workspace_section {
            _ if !self.window_is_active => None,
            WorkspaceSection::Activity
                if self
                    .snapshot
                    .projects
                    .iter()
                    .any(|p| self.space_activity(p).moves()) =>
            {
                Some(Duration::from_millis(50))
            }
            WorkspaceSection::Workspace
                if self
                    .visible_surfaces
                    .iter()
                    .any(|id| self.chats.get(id).is_some_and(chat::ChatPane::running)) =>
            {
                Some(Duration::from_secs(1))
            }
            _ => None,
        };
        if self.redraw_clock.as_ref().map(|(tick, _)| *tick) == interval {
            return;
        }
        self.redraw_clock = interval.map(|tick| {
            let task = cx.spawn(async move |this, cx| {
                loop {
                    Timer::after(tick).await;
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        break;
                    }
                }
            });
            (tick, task)
        });
    }

    fn update_window_activity(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.window_is_active = window.is_window_active();
        self.sync_panel_visibility(cx);
        for id in &self.visible_surfaces {
            if let Some(terminal) = self.terminals.get(id) {
                terminal.update(cx, |terminal, cx| {
                    terminal.set_surface_visible(true, self.window_is_active, cx)
                });
            }
        }
    }

    fn ensure_activation_subscription(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self._activation_subscription.is_some() {
            return;
        }
        self.update_window_activity(window, cx);
        self._activation_subscription =
            Some(cx.observe_window_activation(window, |this, window, cx| {
                this.update_window_activity(window, cx);
                cx.notify();
            }));
    }

    fn ensure_window_bounds_subscription(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self._window_bounds_subscription.is_some() {
            return;
        }
        self._window_bounds_subscription =
            Some(cx.observe_window_bounds(window, |this, window, cx| {
                let size = window.window_bounds().get_bounds().size;
                let width: f32 = size.width.into();
                let height: f32 = size.height.into();
                if !this.settings.set_window_size(width, height) {
                    return;
                }
                this.window_size_persist_generation =
                    this.window_size_persist_generation.wrapping_add(1);
                let generation = this.window_size_persist_generation;
                this._window_size_persist_task = Some(cx.spawn(async move |this, cx| {
                    Timer::after(Duration::from_millis(400)).await;
                    let _ = this.update(cx, |this, cx| {
                        if this.window_size_persist_generation == generation {
                            this.persist_settings(cx);
                        }
                    });
                }));
            }));
    }

    fn sidebar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let content = div().size_full().flex().flex_col().child(
            div()
                .flex_1()
                .min_h(px(0.0))
                .flex()
                .flex_col()
                .child(self.global_sidebar_content(cx)),
        );
        let full_width = self.left_sidebar_width();
        let width = full_width * self.left_sidebar_progress;
        let show_handle = self.left_sidebar_progress > 0.99;
        // The sidebar is part of the frame, which the root paints once.
        clipped_width_panel(width, full_width, content).when(show_handle, |sidebar| {
            sidebar.child(self.sidebar_resize_handle(
                "resize-left-sidebar",
                SidebarResizeEdge::Left,
                cx,
            ))
        })
    }

    fn right_sidebar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let mode = self.right_sidebar_mode;
        let full_width = self.right_sidebar_width();
        let width = full_width * self.right_sidebar_progress;
        let show_handle = self.right_sidebar_progress > 0.99;
        let content = if !self.has_project_context() {
            div()
                .p_3()
                .text_size(px(12.0))
                .text_color(colors().muted)
                .child(if self.snapshot.selected_project().is_some() {
                    "Start a chat or terminal in this space"
                } else {
                    "Open a space with ⌘N"
                })
                .into_any_element()
        } else {
            match mode {
                RightSidebarMode::Files => self.files_sidebar_content(cx),
                RightSidebarMode::Diff => self.diff_file_index.clone().into_any_element(),
            }
        };

        let joined = self.joined_inspector(cx);
        let content = card(colors().terminal)
            .when(joined, |panel| panel.rounded_l(px(0.0)))
            .flex_1()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .child(self.inspector_tabs(cx))
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.0))
                    .flex()
                    .flex_col()
                    .child(content),
            )
            .when(
                mode == RightSidebarMode::Diff && self.has_project_context(),
                |panel| panel.child(self.inspector_repository_links(cx)),
            );
        let content = div()
            .size_full()
            .flex()
            .pr(px(PANEL_GAP))
            .when(!joined, |panel| panel.pl(px(PANEL_GAP)))
            .child(content);
        clipped_width_panel(width, full_width, content).when(show_handle, |sidebar| {
            sidebar.child(self.sidebar_resize_handle(
                "resize-right-sidebar",
                SidebarResizeEdge::Right,
                cx,
            ))
        })
    }

    /// The outer margin follows each sidebar as it slides away.
    fn floating_area(&self, content: impl IntoElement, cx: &mut Context<Self>) -> gpui::Div {
        let right_progress = if self.right_sidebar_allowed() {
            self.right_sidebar_progress
        } else {
            0.0
        };
        let margin = |progress: f32| px(PANEL_GAP * (1.0 - progress.clamp(0.0, 1.0)));
        div()
            .debug_selector(|| "workspace-center".into())
            .flex_1()
            .min_w(px(0.0))
            .h_full()
            .flex()
            .pl(margin(self.left_sidebar_progress))
            .when(!self.joined_inspector(cx), |area| {
                area.pr(margin(right_progress))
            })
            .child(content)
    }

    fn current_banner_errors(&self) -> Vec<SharedString> {
        [
            self.persistence_error.as_ref(),
            self.workspace_save_error.as_ref(),
            self.settings_save_error.as_ref(),
            self.keep_awake_error.as_ref(),
        ]
        .into_iter()
        .flatten()
        .cloned()
        .collect()
    }

    fn dismiss_error_banner(&mut self, cx: &mut Context<Self>) {
        // Load errors also prevent unsafe saves; dismiss only their presentation.
        self.dismissed_banner_errors
            .extend(self.current_banner_errors());
        cx.notify();
    }

    fn error_banner(&mut self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let mut errors = self.current_banner_errors();
        // Once an error clears, a later occurrence may be shown again.
        self.dismissed_banner_errors
            .retain(|error| errors.contains(error));
        errors.retain(|error| !self.dismissed_banner_errors.contains(error));
        (!errors.is_empty()).then(|| {
            let error = errors
                .iter()
                .map(|error| error.as_ref())
                .collect::<Vec<_>>()
                .join(" · ");
            div()
                .w_full()
                .min_w(px(0.0))
                .h(px(30.0))
                .flex_none()
                .flex()
                .items_center()
                .px_3()
                .gap_2()
                .bg(colors().elevated)
                .border_t_1()
                .border_color(colors().danger)
                .text_size(px(10.5))
                .text_color(colors().danger)
                .child(
                    div()
                        .size(px(5.0))
                        .flex_none()
                        .rounded_full()
                        .bg(colors().danger),
                )
                .child(div().min_w(px(0.0)).flex_1().truncate().child(error))
                .child(
                    div()
                        .id("dismiss-error-banner")
                        .size(px(22.0))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .hover(|button| button.bg(colors().hover))
                        .tooltip(|_, cx| sidebar_tooltip("Dismiss errors", cx))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.dismiss_error_banner(cx);
                            cx.stop_propagation();
                        }))
                        .child(
                            gpui::svg()
                                .path("chrome-icons/close.svg")
                                .size(px(12.0))
                                .text_color(colors().danger),
                        ),
                )
        })
    }
}

impl Render for WorkspaceView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.viewport_width = window.viewport_size().width.into();
        self.ensure_activation_subscription(window, cx);
        self.settle_space_front(window, cx);
        self.sync_terminal_surface_visibility(cx);
        self.sync_redraw_clock(cx);
        self.sync_arcade_clock(cx);
        self.ensure_appearance_subscription(window, cx);
        self.sync_window_backdrop(window);
        self.ensure_window_bounds_subscription(window, cx);
        if self.initial_terminal_focus_pending {
            self.initial_terminal_focus_pending = false;
            cx.defer_in(window, |this, window, cx| {
                this.focus_selected_terminal(window, cx);
            });
        }
        if let Some(session_id) = self.pending_focus_session.take() {
            cx.defer_in(window, move |this, window, cx| {
                this.focus_terminal(session_id, window, cx);
            });
        }
        let mut body = self
            .bind_workspace_actions(div().id("vibra-root").track_focus(&self.focus_handle), cx)
            .capture_key_down(cx.listener(Self::on_workspace_key_down))
            .capture_any_mouse_up(cx.listener(Self::forget_unstarted_reorder))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::finish_pane_resize))
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .font_family(".SystemUIFont")
            .text_size(px(12.0))
            .text_color(colors().foreground)
            .bg(window_surface());

        self.record_navigation(cx);
        body = body.child(self.titlebar(cx));

        let expanded_review = self.has_project_context() && self.review_visible(cx);
        // The frame behind the cards, and behind the status items at the
        // sidebars' feet. The titlebar paints the same tone beside it, never
        // over it, so the tint is applied once.
        let mut layout = div()
            .id("workspace-columns")
            .relative()
            .flex_1()
            .min_h(px(0.0))
            .flex()
            .bg(frame_surface())
            .on_drag_move(cx.listener(Self::on_sidebar_resize_move));
        // Keep both navigators visible while reviewing code in the center.
        if self.workspace_section == WorkspaceSection::Settings {
            layout = layout.child(self.settings_sidebar(cx));
        } else if self.left_sidebar_progress > 0.001 {
            layout = layout.child(self.sidebar(cx));
        }
        if self.workspace_section == WorkspaceSection::Workspace {
            if expanded_review && self.diff_view.read(cx).review_focused() {
                layout = layout.child(
                    self.floating_area(
                        card(colors().panel)
                            .id("review-pane")
                            .flex_1()
                            .min_w(px(0.0))
                            .h_full()
                            .on_drop(cx.listener(|this, drag: &TabDrag, window, cx| {
                                this.dock_tab(
                                    drag.tab_id,
                                    crate::domain::workspace::WorkspaceTabId::Review,
                                    window,
                                    cx,
                                );
                            }))
                            .drag_over::<TabDrag>(|style, _, _, _| {
                                style.border_2().border_color(colors().accent)
                            })
                            .child(self.diff_view.clone()),
                        cx,
                    ),
                );
            } else if expanded_review {
                // The review opens beside the terminal, like an editor split.
                let terminal = self.center_panel(window, cx).into_any_element();
                let review = self.diff_view.clone().into_any_element();
                let split = self.review_split(terminal, review, cx);
                layout = layout.child(self.floating_area(split, cx));
            } else {
                let center = self.center_panel(window, cx).into_any_element();
                layout = layout.child(self.floating_area(center, cx));
            }
            if self.right_sidebar_progress > 0.001 {
                layout = layout.child(self.right_sidebar(cx));
            }
        } else if ToolTab::of(self.workspace_section).is_some() {
            // Repository and Activity lay out their own cards on the frame,
            // beside the space's right sidebar when it is open.
            let content = self.global_section_content(window, cx);
            layout = layout.child(self.floating_area(content, cx));
            if self.right_sidebar_progress > 0.001 {
                layout = layout.child(self.right_sidebar(cx));
            }
        } else {
            // Settings: its navigation on the frame, the page on a card.
            let content = self.global_section_content(window, cx);
            layout = layout.child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .h_full()
                    .flex()
                    .pr(px(PANEL_GAP))
                    .pb(px(PANEL_GAP))
                    .child(
                        card(colors().background)
                            .flex_1()
                            .min_w(px(0.0))
                            .h_full()
                            .flex()
                            .flex_col()
                            .child(content),
                    ),
            );
        }

        body = body.child(layout);
        if self.workspace_section != WorkspaceSection::Settings {
            body = body.child(self.workspace_footer(cx));
        }
        if let Some(banner) = self.error_banner(cx) {
            body = body.child(banner);
        }
        if let Some(suggestions) = self.suggestion_overlay(window, cx) {
            body = body.child(suggestions);
        }
        if let Some(popover) = self.inbox_popover(window, cx) {
            body = body.child(popover);
        }
        if let Some(modal) = self.palette_modal(cx) {
            body = body.child(modal);
        } else if let Some(modal) = self.rename_modal(cx) {
            body = body.child(modal);
        }
        if let Some(menu) = self.context_menu_overlay(window, cx) {
            body = body.child(menu);
        }
        if let Some(menu) = self.ide_menu_overlay(cx) {
            body = body.child(menu);
        }
        body
    }
}

impl WorkspaceView {
    /// Native child views draw above Metal. Yield to GPUI menus and dialogs
    /// until the user has finished interacting with them.
    pub(crate) fn visual_covered(&self, window: &Window, cx: &gpui::App) -> bool {
        self.workspace_section != WorkspaceSection::Workspace
            || self.context_menu.is_some()
            || self.palette.mode.is_some()
            || self.rename_prompt.is_some()
            || self.ide_menu_open
            || self.review_covers_terminal(cx)
            || self.suggestion_target(window, cx).is_some()
    }
}

#[cfg(test)]
mod tests;
