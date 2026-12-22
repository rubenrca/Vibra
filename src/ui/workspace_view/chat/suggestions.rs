//! Native completions share the composer's focus. The file and skill indexes
//! live only while the corresponding token is being edited.
use super::WorkspaceView;
use crate::{
    infrastructure::chat::skills,
    ports::files::FileEntryKind,
    ui::{
        chat_input::{Trigger, TriggerKind},
        menu::{menu_heading, menu_hover, menu_panel},
        theme::{CONTROL_RADIUS, colors},
        workspace_view::{
            WorkspaceSection,
            files::{file_tree_icon, file_tree_icon_color},
        },
    },
};
use gpui::{
    AnyElement, Context, Corner, Focusable, KeyDownEvent, MouseButton, ScrollHandle, SharedString,
    Task, Window, div, point, prelude::*, px, svg,
};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Command {
    Model,
    Side,
    Clear,
}

#[derive(Clone, Debug)]
enum Action {
    Path(FileEntryKind),
    VisualTool,
    Skill,
    Command(Command),
}

#[derive(Clone, Debug)]
struct Entry {
    label: String,
    detail: String,
    action: Action,
    search: String,
}

impl Entry {
    fn new(label: &str, detail: &str, action: Action) -> Self {
        Self {
            label: label.to_owned(),
            detail: detail.to_owned(),
            action,
            search: label.to_lowercase(),
        }
    }

    fn files(root: &Path, paths: Vec<PathBuf>) -> Vec<Self> {
        let mut entries = Vec::with_capacity(paths.len());
        let mut folders = BTreeSet::new();
        for path in &paths {
            let Some(relative) = path.strip_prefix(root).ok().and_then(Path::to_str) else {
                continue;
            };
            if relative.is_empty() || relative.contains(char::is_control) {
                continue;
            }
            let folder = relative.rsplit_once('/').map_or("", |(dir, _)| dir);
            entries.push(Self::new(
                relative,
                folder,
                Action::Path(FileEntryKind::File),
            ));
            let mut next = folder;
            while !next.is_empty() && folders.len() < 4000 && folders.insert(next) {
                next = next.rsplit_once('/').map_or("", |(dir, _)| dir);
            }
        }
        for folder in folders {
            let parent = folder.rsplit_once('/').map_or("", |(dir, _)| dir);
            entries.push(Self::new(
                folder,
                parent,
                Action::Path(FileEntryKind::Directory),
            ));
        }
        entries
    }

    fn commands() -> Vec<Self> {
        [
            (
                "model",
                "Choose a model and reasoning level",
                Command::Model,
            ),
            ("side", "Open a side chat in a split", Command::Side),
            ("btw", "Ask a question in a side chat", Command::Side),
            (
                "clear",
                "Start fresh and keep earlier messages visible",
                Command::Clear,
            ),
        ]
        .into_iter()
        .map(|(name, detail, action)| Self::new(name, detail, Action::Command(action)))
        .collect()
    }

    fn title(&self) -> String {
        match self.action {
            Action::Path(_) => self
                .label
                .rsplit('/')
                .next()
                .unwrap_or(&self.label)
                .to_owned(),
            Action::Skill => format!("${}", self.label),
            Action::VisualTool => format!("@{}", self.label),
            Action::Command(_) => format!("/{}", self.label),
        }
    }

    fn insertion(&self) -> String {
        match self.action {
            Action::Path(_) => format!("@{:?}", self.label),
            Action::Skill | Action::VisualTool => self.title(),
            Action::Command(_) => String::new(),
        }
    }

    fn score(&self, query: &str) -> Option<(usize, usize)> {
        if matches!(self.action, Action::VisualTool) {
            return self.search.starts_with(query).then_some((0, 0));
        }
        let base = self.search.rsplit('/').next().unwrap_or(&self.search);
        let tier = if query.is_empty() {
            self.search.matches('/').count()
        } else if self.search == query || base == query {
            0
        } else if base.starts_with(query) {
            1
        } else if self.search.starts_with(query) {
            2
        } else if base.contains(query) {
            3
        } else if self.search.contains(query) {
            4
        } else if matches!(self.action, Action::Path(_)) {
            let mut chars = self.search.chars();
            if !query.chars().all(|c| chars.any(|next| next == c)) {
                return None;
            }
            5
        } else {
            return None;
        };
        let length = if matches!(self.action, Action::Command(_)) {
            0
        } else {
            self.label.len()
        };
        Some((tier, length))
    }
}

pub(super) struct Suggestions {
    trigger: Trigger,
    source: Vec<Entry>,
    rows: Vec<usize>,
    index: usize,
    scroll: ScrollHandle,
    loading: Option<Task<()>>,
    error: Option<&'static str>,
}

impl Suggestions {
    fn filter(&mut self) {
        let query = self.trigger.query.to_lowercase();
        let mut matches: Vec<_> = self
            .source
            .iter()
            .enumerate()
            .filter_map(|(i, e)| e.score(&query).map(|score| (score, i)))
            .collect();
        const LIMIT: usize = 64;
        if matches.len() > LIMIT {
            matches.select_nth_unstable(LIMIT);
            matches.truncate(LIMIT);
        }
        matches.sort_unstable();
        self.rows = matches.into_iter().map(|(_, i)| i).collect();
        self.index = 0;
        self.scroll.scroll_to_top_of_item(0);
    }

    fn step(&mut self, down: bool) {
        let n = self.rows.len();
        if n == 0 {
            return;
        }
        self.index = if down {
            (self.index + 1) % n
        } else {
            (self.index + n - 1) % n
        };
        self.scroll.scroll_to_item(self.index);
    }

    fn message(&self) -> &'static str {
        if self.loading.is_some() {
            return "Searching…";
        }
        self.error.unwrap_or(match self.trigger.kind {
            TriggerKind::Path => "No matching files",
            TriggerKind::Skill => "No matching skills",
            TriggerKind::Command => "No matching commands",
        })
    }
}

impl WorkspaceView {
    pub(super) fn update_suggestions(&mut self, id: Uuid, cx: &mut Context<Self>) {
        let Some(pane) = self.chats.get_mut(&id) else {
            return;
        };
        let Some(trigger) = pane.composer.read(cx).trigger() else {
            if pane.suggestions.take().is_some() {
                cx.notify();
            }
            return;
        };
        if let Some(current) = pane
            .suggestions
            .as_mut()
            .filter(|s| s.trigger.kind == trigger.kind)
        {
            if current.trigger != trigger {
                current.trigger = trigger;
                current.filter();
                cx.notify();
            }
            return;
        }
        let Some(session) = self.snapshot.terminal_sessions().find(|s| s.id == id) else {
            return;
        };
        let Some(chat) = &session.chat else { return };
        let kind = trigger.kind;
        let mut menu = Suggestions {
            trigger,
            source: Vec::new(),
            rows: Vec::new(),
            index: 0,
            scroll: ScrollHandle::new(),
            loading: None,
            error: None,
        };
        if kind == TriggerKind::Command {
            menu.source = Entry::commands();
            if pane.running() {
                menu.source
                    .retain(|e| matches!(e.action, Action::Command(Command::Side)));
            } else if chat.is_draft() || pane.reset_context {
                menu.source
                    .retain(|e| !matches!(e.action, Action::Command(Command::Clear)));
            }
            menu.filter();
        } else {
            let root = PathBuf::from(&session.working_directory);
            let port = self.file_port.clone();
            let home = self.home_directory.clone();
            let agent = chat.agent;
            if kind == TriggerKind::Path && agent == crate::domain::chat::ChatAgent::Codex {
                menu.source.push(Entry::new(
                    "Artifact",
                    "Interactive canvas in a new tab",
                    Action::VisualTool,
                ));
                menu.source.push(Entry::new(
                    "Visualize",
                    "Interactive visual in this chat",
                    Action::VisualTool,
                ));
                menu.filter();
            }
            let task = cx.background_spawn(async move {
                if kind == TriggerKind::Skill {
                    let skills = skills::discover(agent, &root, home.as_deref());
                    (
                        skills
                            .into_iter()
                            .map(|skill| Entry::new(&skill.name, skill.scope, Action::Skill))
                            .collect(),
                        None,
                    )
                } else {
                    // Disk results use canonical paths while Git keeps the
                    // supplied root. Normalize once before either adapter runs.
                    let root = root.canonicalize().unwrap_or(root);
                    let mut files = Vec::new();
                    let error = port
                        .search_files(&root, &mut files)
                        .err()
                        .map(|_| "Unable to search this folder");
                    (Entry::files(&root, files), error)
                }
            });
            menu.loading = Some(cx.spawn(async move |this, cx| {
                let (entries, error) = task.await;
                let _ = this.update(cx, |this, cx| {
                    let Some(menu) = this
                        .chats
                        .get_mut(&id)
                        .and_then(|p| p.suggestions.as_mut())
                        .filter(|m| m.trigger.kind == kind)
                    else {
                        return;
                    };
                    menu.source.extend(entries);
                    menu.error = error;
                    menu.loading = None;
                    menu.filter();
                    cx.notify();
                });
            }));
        }
        pane.suggestions = Some(menu);
        cx.notify();
    }

    pub(in crate::ui::workspace_view) fn suggestion_target(
        &self,
        window: &Window,
        cx: &gpui::App,
    ) -> Option<Uuid> {
        if self.workspace_section != WorkspaceSection::Workspace
            || self.context_menu.is_some()
            || self.palette.mode.is_some()
            || self.rename_prompt.is_some()
            || self.ide_menu_open
            || self.review_covers_terminal(cx)
        {
            return None;
        }
        let id = self.snapshot.selected_session()?.id;
        let pane = self.chats.get(&id)?;
        pane.suggestions.as_ref()?;
        pane.composer
            .read(cx)
            .focus_handle(cx)
            .is_focused(window)
            .then_some(id)
    }

    pub(in crate::ui::workspace_view) fn handle_suggestion_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(id) = self.suggestion_target(window, cx) else {
            return false;
        };
        let key = &event.keystroke;
        let m = key.modifiers;
        if m.platform || m.control || m.alt || m.shift {
            return false;
        }
        let pane = self.chats.get_mut(&id).unwrap();
        let menu = pane.suggestions.as_mut().unwrap();
        // Never take over a macOS input method's own candidate list.
        if pane.composer.read(cx).trigger().as_ref() != Some(&menu.trigger) {
            return false;
        }
        match key.key.as_str() {
            "escape" | "esc" => pane.suggestions = None,
            "up" | "down" => menu.step(key.key == "down"),
            "tab" | "enter" | "return" => {
                if menu.loading.is_none()
                    || menu.rows.get(menu.index).is_some_and(|i| {
                        matches!(menu.source[*i].action, Action::VisualTool)
                            && !menu.trigger.query.is_empty()
                    })
                {
                    let index = menu.index;
                    self.accept_suggestion(id, index, window, cx);
                }
            }
            _ => return false,
        }
        cx.notify();
        true
    }

    fn accept_suggestion(
        &mut self,
        id: Uuid,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(pane) = self.chats.get_mut(&id) else {
            return;
        };
        let Some(menu) = pane.suggestions.take() else {
            return;
        };
        cx.notify();
        let Some(&row) = menu.rows.get(index) else {
            return;
        };
        let entry = &menu.source[row];
        if !pane.composer.update(cx, |editor, cx| {
            editor.complete(&menu.trigger, &entry.insertion(), cx)
        }) {
            return;
        }
        match entry.action {
            Action::Command(Command::Model) => self.open_models(id, cx),
            Action::Command(Command::Side) => self.split_chat_for(id, window, cx),
            Action::Command(Command::Clear) => pane.reset_context = true,
            _ => self.focus_terminal(id, window, cx),
        }
    }

    pub(in crate::ui::workspace_view) fn suggestion_overlay(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let id = self.suggestion_target(window, cx)?;
        let pane = self.chats.get(&id)?;
        let menu = pane.suggestions.as_ref()?;
        let viewport = window.viewport_size();
        let heading = match menu.trigger.kind {
            TriggerKind::Path
                if menu
                    .rows
                    .iter()
                    .any(|i| matches!(menu.source[*i].action, Action::VisualTool)) =>
            {
                "Tools, files and folders"
            }
            TriggerKind::Path => "Files and folders",
            TriggerKind::Skill => "Skills",
            TriggerKind::Command => "Commands",
        };
        let list = div()
            .id("chat-suggestions-list")
            .flex()
            .flex_col()
            .min_h(px(0.))
            .overflow_y_scroll()
            .track_scroll(&menu.scroll)
            .when(menu.rows.is_empty(), |list| {
                list.child(
                    div()
                        .px(px(8.))
                        .py(px(7.))
                        .text_color(colors().subtle)
                        .child(menu.message()),
                )
            })
            .children(menu.rows.iter().enumerate().map(|(index, &row)| {
                let entry = &menu.source[row];
                let title = entry.title();
                let icon = match entry.action {
                    Action::Path(kind) => {
                        file_tree_icon(kind, false, &title, file_tree_icon_color(kind, &title))
                    }
                    Action::VisualTool | Action::Skill | Action::Command(_) => {
                        let path = match entry.action {
                            Action::Command(Command::Side) => "chrome-icons/split-view.svg",
                            Action::Command(Command::Clear) => "chrome-icons/refresh.svg",
                            _ => "chrome-icons/sparkles.svg",
                        };
                        svg()
                            .path(path)
                            .size(px(14.))
                            .text_color(colors().muted)
                            .into_any_element()
                    }
                };
                let name = format!("chat-suggestion-{index}");
                let active = menu.index == index;
                div()
                    .id(SharedString::from(name.clone()))
                    .debug_selector(move || name.clone())
                    .flex_none()
                    .h(px(32.))
                    .flex()
                    .items_center()
                    .gap(px(9.))
                    .px(px(9.))
                    .rounded(px(CONTROL_RADIUS))
                    .cursor_pointer()
                    .when(active, |s| s.bg(menu_hover()))
                    .child(
                        div()
                            .size(px(16.))
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon),
                    )
                    .child(
                        div()
                            .min_w(px(0.))
                            .max_w(gpui::relative(0.62))
                            .truncate()
                            .child(title),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .truncate()
                            .text_size(px(12.))
                            .text_color(colors().subtle)
                            .child(entry.detail.clone()),
                    )
                    .when(active, |s| {
                        s.child(div().flex_none().text_color(colors().subtle).child("↵"))
                    })
                    .on_mouse_move(cx.listener(move |this, _, _, cx| {
                        if let Some(menu) =
                            this.chats.get_mut(&id).and_then(|p| p.suggestions.as_mut())
                            && menu.index != index
                        {
                            menu.index = index;
                            cx.notify();
                        }
                    }))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.accept_suggestion(id, index, window, cx)
                    }))
            }));
        let popup = menu_panel()
            .id("chat-suggestions")
            .debug_selector(|| "chat-suggestions".to_owned())
            .min_w(px(0.))
            .occlude()
            .child(menu_heading(heading))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down_out(cx.listener(move |this, _, _, cx| {
                if let Some(pane) = this.chats.get_mut(&id) {
                    pane.suggestions = None;
                    cx.notify();
                }
            }));
        Some(super::render::composer_popup(
            pane.surface_bounds.clone(),
            move |rect| {
                let width = f32::from(rect.size.width)
                    .clamp(230., 584.)
                    .min(f32::from(viewport.width) - 16.);
                let below = viewport.height - rect.bottom();
                let above = rect.top();
                let (corner, anchor, available) = if above < px(220.) && below > above {
                    (Corner::TopLeft, rect.bottom() + px(6.), below)
                } else {
                    (Corner::BottomLeft, rect.top() - px(6.), above)
                };
                let height = (f32::from(available) - 20.).clamp(100., 275.);
                gpui::anchored()
                    .anchor(corner)
                    .position(point(rect.left(), anchor))
                    .snap_to_window_with_margin(px(8.))
                    .child(popup.w(px(width)).child(list.max_h(px(height - 36.))))
            },
        ))
    }
}
