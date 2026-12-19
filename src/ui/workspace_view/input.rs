//! Workspace-level key routing for overlays and global pages.

use gpui::{Context, KeyDownEvent, Window};

impl super::WorkspaceView {
    pub(super) fn on_workspace_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = event.keystroke.key.to_ascii_lowercase();
        let allows_text_input = !event.keystroke.modifiers.platform
            && !event.keystroke.modifiers.control
            && !event.keystroke.modifiers.alt;
        if matches!(key.as_str(), "escape" | "esc")
            && self.reorder_drag.is_some()
            && cx.stop_active_drag(window)
        {
            self.reorder_drag = None;
            self.pane_drop_preview = None;
            self.tab_strip_drop = None;
            self.project_drop = None;
            cx.notify();
            cx.stop_propagation();
            return;
        }
        if self.ide_menu_open {
            if matches!(key.as_str(), "escape" | "esc") {
                self.ide_menu_open = false;
                cx.notify();
            }
            cx.stop_propagation();
            return;
        }
        if self.handle_model_key(event, window, cx) || self.handle_chat_menu_key(&key, window, cx) {
            cx.stop_propagation();
            return;
        }
        if let Some(super::ContextMenuState {
            kind: super::ContextMenuKind::NewSession { keyboard },
            ..
        }) = &mut self.context_menu
        {
            use crate::domain::chat::NewSessionMode;
            let [default, alternate] = self.settings.new_session_mode.preferred_first();
            match key.as_str() {
                "up" | "down" => {
                    *keyboard = Some(match *keyboard {
                        None if key == "up" => alternate,
                        Some(mode) if mode == default => alternate,
                        _ => default,
                    });
                    cx.notify();
                }
                "enter" | "return" => {
                    let action = match keyboard.unwrap_or(default) {
                        NewSessionMode::Chat => super::ContextMenuAction::NewChat,
                        NewSessionMode::Terminal => super::ContextMenuAction::NewTab,
                    };
                    self.run_context_menu_action(action, window, cx);
                    cx.stop_propagation();
                    return;
                }
                _ => {}
            }
        }
        if self.context_menu.is_some() {
            if matches!(key.as_str(), "escape" | "esc") {
                self.close_context_menu(cx);
            }
            cx.stop_propagation();
            return;
        }
        if self.rename_prompt.is_some() {
            match key.as_str() {
                "escape" | "esc" => {
                    self.rename_prompt = None;
                    cx.notify();
                }
                "enter" | "return" => self.confirm_rename_prompt(cx),
                "backspace" => {
                    if let Some(prompt) = self.rename_prompt.as_mut() {
                        prompt.value.pop();
                        cx.notify();
                    }
                }
                _ if allows_text_input => {
                    if let Some(text) = event.keystroke.key_char.as_ref()
                        && let Some(prompt) = self.rename_prompt.as_mut()
                    {
                        prompt.value.push_str(text);
                        cx.notify();
                    }
                }
                _ => {}
            }
            cx.stop_propagation();
            return;
        }
        if self.palette.mode.is_some() {
            match key.as_str() {
                "escape" | "esc" => {
                    self.close_palette(cx);
                }
                "up" => {
                    self.palette.selected = self.palette.selected.saturating_sub(1);
                    cx.notify();
                }
                "down" => {
                    let count = self.palette_items().len();
                    self.palette.selected =
                        (self.palette.selected + 1).min(count.saturating_sub(1));
                    cx.notify();
                }
                "enter" | "return" => {
                    let items = self.palette_items();
                    if let Some(item) = items.get(self.palette.selected) {
                        self.execute_palette_action(item.action.clone(), window, cx);
                    }
                }
                "backspace" => {
                    self.palette.query.pop();
                    self.palette.selected = 0;
                    cx.notify();
                }
                _ if allows_text_input => {
                    if let Some(text) = event.keystroke.key_char.as_ref() {
                        self.palette.query.push_str(text);
                        self.palette.selected = 0;
                        cx.notify();
                    }
                }
                _ => {}
            }
            cx.stop_propagation();
            return;
        }
        if self.handle_suggestion_key(event, window, cx) {
            cx.stop_propagation();
            return;
        }
        if self.workspace_section == super::WorkspaceSection::Settings {
            if matches!(key.as_str(), "escape" | "esc") {
                if self.settings_page == super::SettingsPage::Appearance
                    && !self.theme_query.is_empty()
                {
                    self.theme_query.clear();
                    cx.notify();
                }
            } else if self.settings_page == super::SettingsPage::Appearance && allows_text_input {
                match key.as_str() {
                    "backspace" => {
                        self.theme_query.pop();
                        cx.notify();
                    }
                    _ => {
                        if let Some(text) = event.keystroke.key_char.as_ref() {
                            self.theme_query.push_str(text);
                            cx.notify();
                        }
                    }
                }
            }
            // Keep app shortcuts available while editing settings.
            if allows_text_input {
                cx.stop_propagation();
            }
            return;
        }
        // The empty space's game, only while nothing else holds the keyboard,
        // so typing elsewhere (a chat draft, a filter) never steers it.
        if allows_text_input
            && self.focus_handle.is_focused(window)
            && self.arcade_shown(cx)
            && self.arcade_key(&key, cx)
        {
            cx.stop_propagation();
            return;
        }
        if self.handle_inbox_key(event, window, cx) {
            cx.stop_propagation();
        }
    }
}
