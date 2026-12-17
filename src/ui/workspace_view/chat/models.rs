//! A provider rail, searchable model list and model-specific reasoning levels.
//! Pending picks are local to the popup, so Escape cannot change a conversation.
use super::{ChatAgent, ChatChoice, WorkspaceView};
use crate::{
    domain::chat::{ChatSession, Effort},
    infrastructure::chat::{
        catalog::{self, Model},
        valid_model,
    },
    ui::{
        agent_marks::agent_tile,
        menu::{menu_hover, menu_panel},
        text_edit::{TextKeyOutcome, apply_text_key},
        theme::{CONTROL_RADIUS, colors, mix},
        workspace_view::{ContextMenuAnchor, ContextMenuKind, ContextMenuState, sidebar_tooltip},
    },
};
use gpui::{
    AnyElement, Context, Corner, Div, FontWeight, KeyDownEvent, MouseButton, ScrollHandle,
    SharedString, Window, div, point, prelude::*, px, svg,
};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use uuid::Uuid;

pub(in crate::ui::workspace_view) struct ChatCatalog {
    models: Vec<Model>,
    refreshed: Option<Instant>,
}

impl Default for ChatCatalog {
    fn default() -> Self {
        Self {
            models: catalog::defaults(),
            refreshed: None,
        }
    }
}

impl ChatCatalog {
    pub(super) fn label(&self, agent: ChatAgent, id: Option<&str>) -> String {
        self.models
            .iter()
            .find(|m| m.matches(agent, id))
            .map_or_else(
                || id.unwrap_or(agent.label()).to_owned(),
                |m| m.label().to_owned(),
            )
    }
}

#[derive(Debug, Clone)]
pub(in crate::ui::workspace_view) struct ModelPicker {
    agent: ChatAgent,
    query: String,
    rows: Arc<Vec<Model>>,
    index: usize,
    level: Option<Effort>,
    levels_focused: bool,
    list: ScrollHandle,
    levels: ScrollHandle,
}

impl ModelPicker {
    fn new(chat: &ChatSession, catalog: &ChatCatalog) -> Self {
        let mut picker = Self {
            agent: chat.agent,
            query: String::new(),
            rows: Arc::default(),
            index: 0,
            level: chat.effort,
            levels_focused: false,
            list: ScrollHandle::new(),
            levels: ScrollHandle::new(),
        };
        picker.filter(chat, catalog);
        picker
    }

    fn filter(&mut self, chat: &ChatSession, catalog: &ChatCatalog) {
        let query = self.query.trim();
        let terms = query.to_lowercase();
        let mut rows = Vec::new();
        for model in catalog.models.iter() {
            if terms.is_empty() {
                if self.agent != model.agent {
                    continue;
                }
            } else {
                let labels = format!(
                    "{} {} {}",
                    model.agent.label(),
                    model.name,
                    model.id.as_deref().unwrap_or_default()
                )
                .to_lowercase();
                if !terms.split_whitespace().all(|s| labels.contains(s)) {
                    continue;
                }
            }
            rows.push(model.clone());
        }
        if !terms.is_empty() {
            rows.sort_by_key(|model| {
                let name = model.name.to_lowercase();
                let id = model.id.as_deref().unwrap_or_default().to_lowercase();
                (
                    name != terms && id != terms,
                    model.agent != self.agent,
                    !name.starts_with(&terms),
                )
            });
        }
        // Keep a previously chosen custom ID accessible even without a cache.
        if query.is_empty()
            && self.agent == chat.agent
            && let Some(id) = chat.model.as_deref()
            && !rows.iter().any(|row| row.id.as_deref() == Some(id))
        {
            rows.insert(1.min(rows.len()), Model::for_id(self.agent, Some(id)));
        }
        if !query.is_empty()
            && valid_model(query)
            && !catalog
                .models
                .iter()
                .any(|m| m.matches(self.agent, Some(query)))
        {
            let mut custom = Model::for_id(self.agent, Some(query));
            custom.name = format!("Use “{query}”");
            rows.push(custom);
        }
        let active = if terms.is_empty() {
            rows.iter()
                .position(|m| m.matches(chat.agent, chat.model.as_deref()))
                .unwrap_or(0)
        } else {
            0
        };
        self.rows = Arc::new(rows);
        self.level = if self.rows.get(active).is_some_and(|m| m.agent == chat.agent) {
            chat.effort
        } else {
            None
        };
        self.index = active;
        self.select(active);
    }

    fn select(&mut self, index: usize) {
        if self.model().map(|m| m.agent) != self.rows.get(index).map(|m| m.agent) {
            self.level = None;
        }
        self.index = index;
        self.levels_focused = false;
        self.list.scroll_to_item(index);
        self.level = self
            .level
            .filter(|level| self.model().is_some_and(|m| m.efforts.contains(level)));
        self.levels.scroll_to_item(self.level_index());
    }

    fn model(&self) -> Option<&Model> {
        self.rows.get(self.index)
    }

    fn level_index(&self) -> usize {
        self.model()
            .and_then(|m| {
                m.efforts
                    .iter()
                    .position(|level| Some(*level) == self.level)
            })
            .map_or(0, |i| i + 1)
    }

    fn step(&mut self, down: bool) {
        let advance = |current: usize, len: usize| {
            if down {
                (current + 1) % len
            } else {
                (current + len - 1) % len
            }
        };
        if let Some(model) = self.model() {
            if self.levels_focused {
                let next = advance(self.level_index(), model.efforts.len() + 1);
                self.level = next.checked_sub(1).map(|i| model.efforts[i]);
                self.levels.scroll_to_item(next);
            } else {
                self.select(advance(self.index, self.rows.len()));
            }
        }
    }
}

impl WorkspaceView {
    pub(super) fn refresh_chat_models(&mut self, cx: &mut Context<Self>) {
        if self
            .chat_catalog
            .refreshed
            .is_some_and(|time| time.elapsed() < Duration::from_secs(300))
        {
            return;
        }
        self.chat_catalog.refreshed = Some(Instant::now());
        let home = self.home_directory.clone();
        let task = cx.background_spawn(async move { catalog::load(home.as_deref()) });
        cx.spawn(async move |this, cx| {
            let models = task.await;
            let _ = this.update(cx, |this, cx| {
                this.chat_catalog.models = models;
                if let Some(ContextMenuState {
                    kind: ContextMenuKind::ChatModels { session_id, picker },
                    ..
                }) = &mut this.context_menu
                    && let Some(chat) = this.snapshot.chat(*session_id)
                {
                    let previous = picker.model().cloned();
                    let level = picker.level;
                    let focused = picker.levels_focused;
                    picker.filter(chat, &this.chat_catalog);
                    if let Some(previous) = previous
                        && let Some(index) = picker
                            .rows
                            .iter()
                            .position(|m| m.matches(previous.agent, previous.id.as_deref()))
                    {
                        picker.select(index);
                        picker.level =
                            level.filter(|l| picker.model().is_some_and(|m| m.efforts.contains(l)));
                        picker.levels_focused =
                            focused && picker.model().is_some_and(|m| !m.efforts.is_empty());
                        picker.levels.scroll_to_item(picker.level_index());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn open_models(&mut self, id: Uuid, cx: &mut Context<Self>) {
        self.refresh_chat_models(cx);
        let Some(pane) = self.chats.get(&id).filter(|p| !p.running()) else {
            return;
        };
        let Some(chat) = self.snapshot.chat(id) else {
            return;
        };
        let rect = pane.model_bounds.get();
        self.show_context_menu(
            ContextMenuKind::ChatModels {
                session_id: id,
                picker: Box::new(ModelPicker::new(chat, &self.chat_catalog)),
            },
            ContextMenuAnchor::Button {
                left: rect.left().into(),
                top: rect.top().into(),
                bottom: rect.bottom().into(),
            },
            cx,
        );
    }

    fn edit_picker(
        &mut self,
        change: impl FnOnce(&mut ModelPicker, &ChatSession, &ChatCatalog),
        cx: &mut Context<Self>,
    ) {
        if let Some(ContextMenuState {
            kind: ContextMenuKind::ChatModels { session_id, picker },
            ..
        }) = &mut self.context_menu
            && let Some(chat) = self.snapshot.chat(*session_id)
        {
            change(picker, chat, &self.chat_catalog);
            cx.notify();
        }
    }

    fn apply_model(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ContextMenuState {
            kind:
                ContextMenuKind::ChatModels {
                    session_id: id,
                    picker,
                },
            ..
        }) = &self.context_menu
        else {
            return;
        };
        let Some(model) = picker.model().cloned() else {
            return;
        };
        let id = *id;
        let effort = picker.level.filter(|level| model.efforts.contains(level));
        self.close_context_menu(cx);
        if self.chats.get(&id).is_none_or(|pane| pane.running()) {
            return;
        }
        let create = self
            .snapshot
            .chat(id)
            .is_some_and(|c| c.agent != model.agent && !c.is_draft());
        self.choose_chat(id, ChatChoice::Agent(model.agent), window, cx);
        let target = if create {
            let Some(new_id) = self
                .snapshot
                .selected_session()
                .map(|s| s.id)
                .filter(|next| *next != id)
            else {
                return;
            };
            new_id
        } else {
            id
        };
        if let Some(chat) = self
            .snapshot
            .chat_mut(target)
            .filter(|chat| chat.agent == model.agent)
        {
            chat.model = model.id;
            chat.effort = effort;
            self.persist(cx);
            self.focus_terminal(target, window, cx);
            cx.notify();
        }
    }

    pub(in crate::ui::workspace_view) fn handle_model_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(ContextMenuState {
            kind: ContextMenuKind::ChatModels { session_id, picker },
            ..
        }) = &mut self.context_menu
        else {
            return false;
        };
        let Some(chat) = self.snapshot.chat(*session_id) else {
            self.close_context_menu(cx);
            return true;
        };
        let k = &event.keystroke;
        match k.key.as_str() {
            "up" | "down" => picker.step(k.key == "down"),
            "left" => picker.levels_focused = false,
            "right" | "tab" => {
                picker.levels_focused = (k.key == "right" || !picker.levels_focused)
                    && picker.model().is_some_and(|m| !m.efforts.is_empty());
            }
            _ => match apply_text_key(
                &mut picker.query,
                &k.key,
                k.key_char.as_deref(),
                &k.modifiers,
                false,
                || cx.read_from_clipboard().and_then(|item| item.text()),
            ) {
                TextKeyOutcome::Cancel => self.close_context_menu(cx),
                TextKeyOutcome::Submit => self.apply_model(window, cx),
                TextKeyOutcome::Edited => {
                    // A pasted value longer than a model ID must stay invalid,
                    // even if its first 128 bytes alone look like a valid ID.
                    picker.query.truncate(picker.query.floor_char_boundary(256));
                    picker.filter(chat, &self.chat_catalog);
                }
                _ => {}
            },
        }
        cx.notify();
        true
    }

    pub(in crate::ui::workspace_view) fn model_overlay(
        &self,
        id: Uuid,
        picker: &ModelPicker,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let pane = self.chats.get(&id)?;
        let chat = self.snapshot.chat(id)?;
        let viewport = window.viewport_size();
        let width = (f32::from(viewport.width) - 16.).clamp(240., 476.);
        let height = (f32::from(viewport.height) - 16.).clamp(145., 342.);
        let selected = picker.model();
        let provider = selected.map_or(picker.agent, |m| m.agent);
        let rail = div()
            .flex_none()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(4.))
            .pt(px(5.))
            .px(px(4.))
            .border_r_1()
            .border_color(colors().border_subtle)
            .children(ChatAgent::ALL.into_iter().map(|agent| {
                let active = agent == picker.agent && picker.query.is_empty();
                div()
                    .id(SharedString::from(format!(
                        "chat-provider-{}",
                        agent.label()
                    )))
                    .debug_selector(move || format!("chat-provider-{}", agent.label()))
                    .size(px(32.))
                    .rounded(px(CONTROL_RADIUS))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .when(active, |s| s.bg(menu_hover()))
                    .hover(|s| s.bg(menu_hover()))
                    .tooltip(move |_, cx| sidebar_tooltip(agent.label(), cx))
                    .child(agent_tile(Some(agent.label()), 19.))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.edit_picker(
                            |p, chat, catalog| {
                                p.agent = agent;
                                p.query.clear();
                                p.filter(chat, catalog);
                            },
                            cx,
                        );
                    }))
            }));
        let search = div()
            .id("chat-model-search")
            .cursor_text()
            .on_click(cx.listener(|this, _, _, cx| {
                this.edit_picker(|picker, _, _| picker.levels_focused = false, cx);
            }))
            .flex_none()
            .h(px(36.))
            .w_full()
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(10.))
            .border_b_1()
            .border_color(colors().border_subtle)
            .child(
                svg()
                    .path("chrome-icons/search.svg")
                    .size(px(14.))
                    .text_color(colors().subtle)
                    .flex_none(),
            )
            .child(
                div()
                    .min_w(px(0.))
                    .flex_1()
                    .flex()
                    .items_center()
                    .when(picker.query.is_empty(), |row| {
                        row.when(!picker.levels_focused, |row| {
                            row.child(crate::ui::dialog::caret(15.))
                        })
                        .child(
                            div()
                                .min_w(px(0.))
                                .truncate()
                                .text_color(colors().subtle)
                                .child("Search models or enter an ID"),
                        )
                    })
                    .when(!picker.query.is_empty(), |row| {
                        row.child(div().min_w(px(0.)).truncate().child(picker.query.clone()))
                            .when(!picker.levels_focused, |row| {
                                row.child(crate::ui::dialog::caret(15.))
                            })
                    }),
            )
            .when(!picker.query.is_empty(), |s| {
                s.child(
                    super::render::soft_button("chat-model-clear")
                        .size(px(20.))
                        .px(px(0.))
                        .child(
                            svg()
                                .path("chrome-icons/close.svg")
                                .size(px(12.))
                                .text_color(colors().muted),
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.edit_picker(
                                |p, chat, catalog| {
                                    p.query.clear();
                                    p.filter(chat, catalog);
                                },
                                cx,
                            )
                        })),
                )
            });
        let list = div()
            .id("chat-model-rows")
            .min_h(px(0.))
            .flex_1()
            .overflow_y_scroll()
            .track_scroll(&picker.list)
            .p(px(4.))
            .flex()
            .flex_col()
            .when(picker.rows.is_empty(), |list| {
                list.child(
                    div()
                        .p(px(10.))
                        .text_color(colors().subtle)
                        .text_size(px(12.))
                        .child("No models found"),
                )
            })
            .children(picker.rows.iter().enumerate().map(|(index, model)| {
                let active = index == picker.index;
                let is_current = model.matches(chat.agent, chat.model.as_deref());
                let label = model.name.clone();
                let hint = model
                    .id
                    .clone()
                    .unwrap_or_else(|| format!("Use the {} CLI default", model.agent.label()));
                let row = picker_row(
                    format!("chat-model-row-{index}"),
                    active,
                    !picker.levels_focused,
                )
                .debug_selector(move || format!("chat-model-row-{index}"))
                .when(!picker.query.is_empty(), |d| {
                    d.child(agent_tile(Some(model.agent.label()), 15.))
                })
                .child(div().min_w(px(0.)).flex_1().truncate().child(label))
                .when(is_current, |row| row.child(tick()))
                .tooltip(move |_, cx| sidebar_tooltip(hint.clone(), cx));
                row.on_click(cx.listener(move |this, _, _, cx| {
                    this.edit_picker(|p, _, _| p.select(index), cx);
                }))
            }));
        let models = div()
            .min_w(px(0.))
            .flex_1()
            .flex()
            .flex_col()
            .child(search)
            .child(list);
        let reasoning = div()
            .w(px(if width < 405. { 106. } else { 145. }))
            .flex_none()
            .flex()
            .flex_col()
            .border_l_1()
            .border_color(colors().border_subtle)
            .child(section("Reasoning"))
            .child(
                div()
                    .id("chat-model-levels")
                    .min_h(px(0.))
                    .flex_1()
                    .overflow_y_scroll()
                    .track_scroll(&picker.levels)
                    .p(px(4.))
                    .flex()
                    .flex_col()
                    .when_some(selected, |list, model| {
                        if model.efforts.is_empty() {
                            return list.child(
                                div()
                                    .id("chat-reasoning-managed")
                                    .debug_selector(|| "chat-reasoning-managed".to_owned())
                                    .p(px(8.))
                                    .text_size(px(12.))
                                    .line_height(px(17.))
                                    .text_color(colors().subtle)
                                    .child("Managed by the model"),
                            );
                        }
                        list.children(
                            std::iter::once(None)
                                .chain(model.efforts.iter().copied().map(Some))
                                .map(|effort| {
                                    let name = effort.map_or("Default", Effort::label);
                                    let slug = effort.map_or("default", Effort::id);
                                    let active = picker.level == effort;
                                    picker_row(
                                        format!("chat-effort-{slug}"),
                                        active,
                                        picker.levels_focused,
                                    )
                                    .debug_selector(move || format!("chat-effort-{slug}"))
                                    .child(div().min_w(px(0.)).flex_1().truncate().child(name))
                                    .when(active, |row| row.child(tick()))
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            this.edit_picker(
                                                |p, _, _| {
                                                    p.level = effort;
                                                    p.levels_focused = true;
                                                },
                                                cx,
                                            );
                                        },
                                    ))
                                }),
                        )
                    }),
            );
        let new_chat = !chat.is_draft() && provider != chat.agent;
        let caption = if new_chat {
            format!("Opens a new {} chat", provider.label())
        } else {
            selected.map_or_else(String::new, |model| {
                format!("{}  ·  {}", provider.label(), model.name)
            })
        };
        let footer = div()
            .h(px(41.))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(8.))
            .border_t_1()
            .border_color(colors().border_subtle)
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .truncate()
                    .text_size(px(12.))
                    .text_color(colors().muted)
                    .child(caption),
            )
            .child(
                div()
                    .id("chat-model-confirm")
                    .h(px(27.))
                    .rounded(px(CONTROL_RADIUS))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .cursor_pointer()
                    .text_size(px(12.5))
                    .debug_selector(|| "chat-model-confirm".to_owned())
                    .flex_none()
                    .px(px(10.))
                    .text_color(colors().background)
                    .bg(colors().foreground)
                    .hover(|s| {
                        s.text_color(colors().background)
                            .bg(colors().foreground)
                            .opacity(0.88)
                    })
                    .when(selected.is_none(), |b| b.opacity(0.4).cursor_default())
                    .child(if new_chat { "New chat" } else { "Use model" })
                    .child(div().text_size(px(11.)).opacity(0.65).child("↵"))
                    .on_click(cx.listener(|this, _, window, cx| this.apply_model(window, cx))),
            );
        let panel = menu_panel()
            .id("chat-model-picker")
            .debug_selector(|| "chat-model-picker".to_owned())
            .w(px(width))
            .h(px(height))
            .p(px(0.))
            .overflow_hidden()
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.))
                    .flex()
                    .child(rail)
                    .child(models)
                    .child(reasoning),
            )
            .child(footer);
        Some(
            div()
                .absolute()
                .inset_0()
                .occlude()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| this.close_context_menu(cx)),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(|this, _, _, cx| this.close_context_menu(cx)),
                )
                .child(super::render::composer_popup(
                    pane.model_bounds.clone(),
                    move |rect| {
                        gpui::anchored()
                            .anchor(Corner::BottomRight)
                            .position(point(rect.right(), rect.top() - px(6.)))
                            .snap_to_window_with_margin(px(8.))
                            .child(panel)
                    },
                ))
                .into_any_element(),
        )
    }
}

fn section(label: &'static str) -> Div {
    div()
        .h(px(36.))
        .flex_none()
        .flex()
        .items_center()
        .px(px(12.))
        .font_weight(FontWeight::MEDIUM)
        .text_size(px(12.))
        .text_color(colors().subtle)
        .border_b_1()
        .border_color(colors().border_subtle)
        .child(label)
}

fn picker_row(id: String, selected: bool, focused: bool) -> gpui::Stateful<Div> {
    div()
        .id(SharedString::from(id))
        .h(px(31.))
        .flex_none()
        .flex()
        .items_center()
        .gap(px(7.))
        .px(px(8.))
        .rounded(px(CONTROL_RADIUS))
        .cursor_pointer()
        .text_color(if selected {
            colors().foreground
        } else {
            colors().muted
        })
        .when(selected, |s| {
            s.bg(mix(
                colors().elevated,
                colors().foreground,
                if focused { 0.10 } else { 0.055 },
            ))
        })
        .when(!selected, |s| {
            s.hover(|s| s.bg(menu_hover()).text_color(colors().foreground))
        })
}

fn tick() -> impl IntoElement {
    svg()
        .path("chrome-icons/check.svg")
        .size(px(13.))
        .flex_none()
        .text_color(colors().muted)
}
