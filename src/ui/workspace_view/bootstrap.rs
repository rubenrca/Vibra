use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use gpui::{Context, FocusHandle, SharedString};

use crate::domain::workspace::{PaneSplitDirection, WorkspaceSnapshot};
use crate::infrastructure::automation::initialize_agent_hooks;
use crate::infrastructure::settings::AppSettings;
use crate::ui::diff_view::{DiffFileIndexView, DiffView, DiffViewEvent};
use crate::ui::terminal::TerminalInsertStatus;
use crate::ui::theme;

use super::*;

/// Keep unreadable files intact, including during shutdown.
fn load_document<T: Default>(result: anyhow::Result<T>, action: &str) -> (T, Option<SharedString>) {
    match result {
        Ok(value) => (value, None),
        Err(error) => (T::default(), Some(format!(
            "Could not {action}: {error}. Changes will not be saved until the file is repaired."
        ).into())),
    }
}

struct RestoredWorkspace {
    snapshot: WorkspaceSnapshot,
    workspace_load_error: Option<SharedString>,
    persistence_error: Option<SharedString>,
}

fn restore_workspace(
    repository: &WorkspaceRepository,
    launch_directory: &Path,
    home: Option<&Path>,
    files: &dyn FileSystemPort,
    settings: &AppSettings,
) -> RestoredWorkspace {
    let (restored, workspace_load_error) =
        load_document(repository.load(), "restore the workspace");
    let first_launch = restored.is_none() && workspace_load_error.is_none();
    let mut snapshot = restored.unwrap_or_default();
    // Each step can change the snapshot, even if a previous one already did.
    let mut changed = snapshot.consolidate_project_sessions();
    changed |=
        launch_directory.is_dir() && snapshot.relocate_root(Path::new("/"), launch_directory);
    changed |= snapshot.follow_space_locations(|cwd| spaces::locate_space(files, cwd, home));
    if first_launch {
        let project = snapshot.add_project(launch_directory);
        if settings.new_session_mode == crate::domain::chat::NewSessionMode::Chat {
            snapshot.open_chat_in_directory(
                project,
                launch_directory.to_string_lossy().into_owned(),
                settings.chat_agent,
            );
        } else {
            snapshot.open_tab_in_project(project, true);
        }
        changed = true;
    }
    let persistence_error = if changed && workspace_load_error.is_none() {
        repository
            .save(&snapshot)
            .err()
            .map(|error| format!("Could not save the workspace: {error}").into())
    } else {
        None
    };
    RestoredWorkspace {
        snapshot,
        workspace_load_error,
        persistence_error,
    }
}

impl WorkspaceView {
    pub fn new(
        dependencies: WorkspaceDependencies,
        launch_directory: PathBuf,
        focus_handle: FocusHandle,
        cx: &mut Context<Self>,
    ) -> Self {
        let WorkspaceDependencies {
            repository,
            settings_repository,
            initial_settings,
            terminal_port,
            file_port,
            git_port,
        } = dependencies;
        theme::refresh_user_themes();
        let (settings, settings_load_error) = load_document(initial_settings, "load settings");
        let home_directory = directories::BaseDirs::new().map(|dirs| dirs.home_dir().to_path_buf());
        let RestoredWorkspace {
            snapshot,
            workspace_load_error,
            persistence_error,
        } = restore_workspace(
            &repository,
            &launch_directory,
            home_directory.as_deref(),
            file_port.as_ref(),
            &settings,
        );
        let diff_root = snapshot
            .selected_project()
            .and_then(|project| project.directory().map(PathBuf::from))
            .unwrap_or_else(|| launch_directory.clone());
        let diff_view = cx.new(|cx| {
            let mut view = DiffView::new(diff_root, git_port.clone(), cx);
            view.set_preferences(
                settings.diff_split,
                settings.diff_wrap,
                settings.diff_font_size,
                cx,
            );
            view
        });
        let diff_file_index = cx.new(|cx| DiffFileIndexView::new(diff_view.clone(), cx));
        let diff_subscription = cx.subscribe(&diff_view, |this, _, event, cx| {
            this.handle_diff_event(event, cx)
        });
        let visible = snapshot.painted_session_ids();
        let deferred_terminals = snapshot
            .terminal_sessions()
            .filter(|session| session.chat.is_none() && !visible.contains(&session.id))
            .map(|session| session.id)
            .collect();
        let mut view = Self {
            snapshot,
            deferred_terminals,
            repository,
            settings_repository,
            launch_directory,
            terminal_port,
            file_port,
            git_port,
            branch_summary: None,
            project_diff_stats: HashMap::new(),
            project_branches: HashMap::new(),
            _status_task: None,
            keep_awake: KeepAwake::default(),
            keep_awake_error: None,
            diff_view,
            diff_file_index,
            _diff_subscription: diff_subscription,
            pending_focus_session: None,
            chats: HashMap::new(),
            chat_catalog: Default::default(),
            terminals: HashMap::new(),
            terminal_subscriptions: HashMap::new(),
            visible_surfaces: HashSet::new(),
            pending_review_pastes: HashMap::new(),
            automation_tokens: HashMap::new(),
            automation: None,
            agent_presence: HashMap::new(),
            hook_agent_presence: HashMap::new(),
            pane_names: HashMap::new(),
            agent_activity_seen: HashMap::new(),
            agent_notification_requests: HashMap::new(),
            agent_state_since: HashMap::new(),
            _agent_clock_task: None,
            redraw_clock: None,
            arcade: empty_space::ArcadeState::new(settings.snake_best),
            agent_hook_status: None,
            agent_hook_error: None,
            agent_hook_task: None,
            window_is_active: true,
            focus_handle,
            sidebar_layout: Default::default(),
            viewport_width: settings.window_width,
            left_sidebar_progress: if settings.left_sidebar_visible {
                1.0
            } else {
                0.0
            },
            workspace_section: WorkspaceSection::Workspace,
            review_tab_active: false,
            review_split_direction: PaneSplitDirection::Right,
            review_docked_tab_id: None,
            pane_drop_preview: None,
            tab_strip_drop: None,
            tab_motion: SlotMotion::default(),
            tab_scroll: Default::default(),
            tab_fronts: Default::default(),
            tab_front_motions: Cell::new(0),
            project_motion: RefCell::new([SlotMotion::default(), SlotMotion::default()]),
            project_drop: None,
            navigation: tabs::Navigation::default(),
            work_inbox: work_inbox::WorkInbox::default(),
            expanded_directories: HashSet::new(),
            project_files_root: None,
            project_files: Arc::new(Vec::new()),
            selected_file_path: None,
            file_error: None,
            palette: Default::default(),
            settings_page: SettingsPage::General,
            theme_query: String::new(),
            context_menu: None,
            tool_tabs: Default::default(),
            activity: Default::default(),
            ide_menu_open: false,
            ide_discovering: false,
            installed_editors: Vec::new(),
            ide_icons: HashMap::new(),
            rename_prompt: None,
            right_sidebar_progress: if settings.right_sidebar_visible {
                1.0
            } else {
                0.0
            },
            right_sidebar_mode: RightSidebarMode::Files,
            sidebar_anim_token: 0,
            _sidebar_anim_task: None,
            initial_terminal_focus_pending: true,
            pane_resize_dirty: false,
            sidebar_resize_dirty: false,
            reorder_drag: None,
            dismissed_banner_errors: HashSet::new(),
            persistence_error,
            workspace_save_error: workspace_load_error.clone(),
            settings_save_error: settings_load_error.clone(),
            workspace_load_error,
            settings_load_error,
            persistence_queue: None,
            _persistence_result_task: None,
            persist_generation: 0,
            _persist_task: None,
            settings_generation: 0,
            files_request_id: 0,
            _files_task: None,
            files_watch: None,
            _open_ide_task: None,
            home_directory,
            _appearance_subscription: None,
            window_backdrop: None,
            pane_focus: Default::default(),
            _activation_subscription: None,
            _window_bounds_subscription: None,
            window_size_persist_generation: 0,
            _window_size_persist_task: None,
            settings,
        };
        view.start_persistence(cx);
        if !cfg!(test) {
            view.start_automation(cx);
            if view.settings.agent_notifications {
                crate::infrastructure::notifications::request_authorization();
            }
        }
        // System appearance is refined on first paint via observe_window_appearance.
        view.apply_theme_preference(true, cx);
        view.reconcile_terminal_views(cx);
        view.sync_diff_root(cx);
        view.refresh_project_files(cx);
        view.sync_panel_visibility(cx);
        view.start_status_poll(cx);
        view.start_agent_clock(cx);
        if !cfg!(test) {
            view.run_agent_hook_task(initialize_agent_hooks, cx);
            cx.background_spawn(async {
                crate::infrastructure::work_items::remove_legacy_linear_data()
            })
            .detach();
        }
        view
    }

    fn handle_diff_event(&mut self, event: &DiffViewEvent, cx: &mut Context<Self>) {
        match event {
            DiffViewEvent::ReviewOpened => {
                // Opened from the right sidebar beside Repository or
                // Activity: the review shows in the space.
                if ToolTab::of(self.workspace_section).is_some() {
                    self.workspace_section = WorkspaceSection::Workspace;
                    self.sync_panel_visibility(cx);
                    self.sync_files_watcher(cx);
                }
                self.sync_review_docking(cx);
                if let Some(tab_id) = self.review_dock_owner() {
                    self.snapshot.select_tab(tab_id);
                }
                self.review_tab_active = true;
                self.sync_terminal_surface_visibility(cx);
                cx.notify();
            }
            DiffViewEvent::Changed => {
                self.sync_review_docking(cx);
                if !self.diff_view.read(cx).review_expanded() {
                    self.review_tab_active = false;
                }
                self.sync_terminal_surface_visibility(cx);
                self.sync_panel_visibility(cx);
                cx.notify();
            }
            DiffViewEvent::ReturnToTerminal => {
                if self.workspace_section == WorkspaceSection::Workspace {
                    self.pending_focus_session =
                        self.snapshot.selected_session().map(|session| session.id);
                    cx.notify();
                }
            }
            // The workspace review has no remote "Viewed" marks.
            DiffViewEvent::ToggleViewed { .. } => {}
            DiffViewEvent::PreferencesChanged { split, wrap } => {
                self.settings.diff_split = *split;
                self.settings.diff_wrap = *wrap;
                self.sync_inbox_review_preferences(cx);
                self.persist_settings(cx);
            }
            DiffViewEvent::SendReview {
                prompt,
                delivery_id,
            } => {
                let status = self.send_review_to_agent(prompt, *delivery_id, cx);
                if status == TerminalInsertStatus::Pending {
                    return;
                }
                let diff_view = self.diff_view.clone();
                let delivery_id = *delivery_id;
                cx.spawn(async move |_, cx| {
                    let _ = diff_view.update(cx, |view, cx| {
                        view.resolve_review_delivery(
                            delivery_id,
                            status == TerminalInsertStatus::Accepted,
                            cx,
                        );
                    });
                })
                .detach();
            }
        }
    }
}
