use super::{ChatMenu, WorkspaceView};
use crate::domain::chat::{ChatAccess, ChatSession, MAX_PROMPT_BYTES};
use crate::ui::{
    agent_marks::agent_tile,
    theme::{colors, frame_hover, mix},
    workspace_view::{ContextMenuKind, RightSidebarMode, sidebar_tooltip},
};
use gpui::{
    AnyElement, Context, Div, Focusable, FontWeight, ParentElement, PathPromptOptions,
    SharedString, Stateful, Window, div, prelude::*, px, svg,
};
use uuid::Uuid;

const CHAT_WIDTH: f32 = 752.0;

/// The workspace is laid out before its overlays. Read the trigger's current
/// bounds at prepaint time, including during sidebar animations and resizes.
/// Reading them in render() would place the popup at last frame's position.
pub(in crate::ui::workspace_view) fn composer_popup(
    anchor: super::Anchor,
    build: impl FnOnce(gpui::Bounds<gpui::Pixels>) -> gpui::Anchored + 'static,
) -> AnyElement {
    gpui::canvas(
        move |_, window, cx| {
            let mut overlay = build(anchor.get()).into_any_element();
            overlay.prepaint_as_root(
                gpui::Point::default(),
                window.viewport_size().into(),
                window,
                cx,
            );
            overlay
        },
        |_, mut overlay, window, cx| overlay.paint(window, cx),
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

/// Use each pane's actual content width. A split can be narrower than
/// either sidebar, even when the containing window is large.
#[derive(Clone, Copy, Eq, PartialEq)]
enum ChatLayout {
    Tiny,
    Narrow,
    Compact,
    Regular,
}

impl ChatLayout {
    fn from_width(width: f32) -> Self {
        match width {
            w if w < 165.0 => Self::Tiny,
            w if w < 340.0 => Self::Narrow,
            w if w < 480.0 => Self::Compact,
            _ => Self::Regular,
        }
    }

    fn stacked(self) -> bool {
        matches!(self, Self::Tiny | Self::Narrow)
    }

    fn margin(self) -> f32 {
        match self {
            Self::Tiny => 3.,
            Self::Narrow => 8.,
            Self::Compact => 12.,
            Self::Regular => 20.,
        }
    }
}

fn disclosure() -> impl IntoElement {
    svg()
        .path("chrome-icons/chevron-down.svg")
        .size(px(11.0))
        .flex_none()
        .text_color(colors().subtle)
}

pub(super) fn soft_button(id: impl Into<SharedString>) -> Stateful<Div> {
    div()
        .id(id.into())
        .h(px(27.0))
        .min_w(px(0.0))
        .px(px(7.0))
        .rounded(px(crate::ui::theme::CONTROL_RADIUS))
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .text_size(px(12.5))
        .text_color(colors().muted)
        .hover(|b| b.bg(frame_hover()).text_color(colors().foreground))
}

impl WorkspaceView {
    pub(in crate::ui::workspace_view) fn chat_view(
        &self,
        id: Uuid,
        available_width: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (Some(chat), Some(pane)) = (self.snapshot.chat(id), self.chats.get(&id)) else {
            return div().into_any_element();
        };
        let welcome = chat.is_draft();
        let focused = pane.composer.read(cx).focus_handle(cx).is_focused(window);
        let layout = ChatLayout::from_width(available_width);
        let mut view = div()
            .id(SharedString::from(format!("chat-{id}")))
            .debug_selector(move || format!("chat-view-{id}"))
            .when(
                pane.artifacts.target(cx).is_some() || !pane.saved_board.is_empty(),
                |d| {
                    d.on_action(
                        cx.listener(move |view, _: &crate::ToggleArtifact, window, cx| {
                            view.reopen_chat_board(id, window, cx);
                        }),
                    )
                },
            )
            .flex_1()
            .min_h(px(0.0))
            .min_w(px(0.0))
            .w_full()
            .overflow_hidden()
            .flex()
            .flex_col()
            .items_center();
        if welcome {
            let project = self.snapshot.project_for_session(id);
            let folder = project.map(|p| p.name.as_str()).unwrap_or("Choose project");
            let branch = project
                .and_then(|p| self.project_branch(p, cx))
                .unwrap_or_else(|| "Local".into());
            // Decide on a single line before layout, so a long project name
            // never leaves the introduction or the question mark on its own.
            let heading_size = match layout {
                ChatLayout::Regular => 27.,
                ChatLayout::Compact => 22.,
                _ => 17.,
            };
            let inline = layout == ChatLayout::Regular && {
                let line = format!("What should we build in {folder}?").replace(['\r', '\n'], " ");
                let font = gpui::font(".SystemUIFont");
                let run = gpui::TextRun {
                    len: line.len(),
                    font,
                    color: colors().foreground.into(),
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let width = window
                    .text_system()
                    .shape_line(line.into(), px(heading_size), &[run], None)
                    .width;
                width + px(38.) < px((available_width - layout.margin() * 2.).min(CHAT_WIDTH))
            };
            let project_picker = div()
                .id(SharedString::from(format!("chat-folder-{id}")))
                .debug_selector(move || format!("chat-folder-{id}"))
                .h(px(if inline { 37. } else { 27. }))
                .text_size(px(if inline { heading_size } else { 15. }))
                .min_w(px(0.0))
                .max_w_full()
                .flex()
                .items_center()
                .gap(px(5.0))
                .cursor_pointer()
                .text_color(colors().muted)
                .font_weight(FontWeight::MEDIUM)
                .hover(|p| p.text_color(colors().foreground))
                .tooltip(|_, cx| sidebar_tooltip("Choose a project folder", cx))
                .child(div().min_w(px(0.0)).truncate().child(if inline {
                    format!("{folder}?")
                } else {
                    folder.to_owned()
                }))
                .child(
                    svg()
                        .path("chrome-icons/chevron-down.svg")
                        .size(px(if inline { 15. } else { 12. }))
                        .flex_none()
                        .text_color(colors().subtle),
                );
            let heading =
                div()
                    .w_full()
                    .flex()
                    .when(!inline, |head| head.flex_col())
                    .items_center()
                    .justify_center()
                    .gap_x(px(8.0))
                    .gap_y(px(3.0))
                    .mb(px(if layout.stacked() { 12. } else { 22. }))
                    .text_size(px(heading_size))
                    .line_height(px(34.0))
                    .text_color(colors().foreground)
                    .when(!layout.stacked(), |head| {
                        head.child(div().min_w(px(0.)).max_w_full().text_center().child(
                            if inline {
                                "What should we build in"
                            } else {
                                "What should we build?"
                            },
                        ))
                    })
                    .child(self.chat_menu_button(id, ChatMenu::Project, project_picker, cx));
            view = view.overflow_y_scroll().child(
                div()
                    .w_full()
                    .min_h_full()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .px(px(layout.margin()))
                    .py(px(16.0))
                    .child(
                        div()
                            .w_full()
                            .max_w(px(CHAT_WIDTH))
                            .flex_none()
                            .flex()
                            .flex_col()
                            .items_center()
                            .child(heading)
                            .child(self.chat_composer(id, chat, layout, focused, cx))
                            .child(self.terminal_options(id, branch, layout, cx)),
                    ),
            );
        } else {
            pane.scroll.sync_count(chat.turns.len());
            let history = div()
                .id(SharedString::from(format!("chat-history-{id}")))
                .debug_selector(move || format!("chat-history-{id}"))
                .w_full()
                .max_w(px(CHAT_WIDTH + 2.0 * layout.margin()))
                .flex_1()
                .min_h(px(0.0))
                .overflow_hidden()
                .px(px(layout.margin()))
                .child(
                    gpui::list(
                        pane.scroll.0.clone(),
                        cx.processor(move |this, n: usize, _, cx| {
                            this.chat_turn(id, n, cx).into_any_element()
                        }),
                    )
                    .size_full(),
                );
            // New text follows the stream only while reading near the end.
            // An overlay takes no space away from the transcript or editor.
            let transcript = div()
                .relative()
                .flex_1()
                .min_h(px(0.0))
                .w_full()
                .flex()
                .flex_col()
                .items_center()
                .child(history)
                .when(!pane.scroll.near_latest(), |body| {
                    body.child(
                        div()
                            .id(SharedString::from(format!("chat-latest-{id}")))
                            .h(px(28.0))
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .rounded(px(crate::ui::theme::CONTROL_RADIUS))
                            .text_size(px(12.0))
                            .text_color(colors().foreground)
                            .cursor_pointer()
                            .debug_selector(move || format!("chat-latest-{id}"))
                            .absolute()
                            .bottom(px(8.0))
                            .px(px(10.0))
                            .border_1()
                            .border_color(colors().border_subtle)
                            .bg(colors().elevated)
                            .shadow_sm()
                            .hover(|s| s.bg(mix(colors().elevated, colors().foreground, 0.06)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(pane) = this.chats.get(&id) {
                                    pane.scroll.scroll_to_bottom();
                                    cx.notify();
                                }
                            }))
                            .child(
                                svg()
                                    .path("chrome-icons/chevron-down.svg")
                                    .size(px(12.0))
                                    .text_color(colors().muted),
                            )
                            .child("Jump to latest"),
                    )
                });
            view = view.child(transcript).child(
                div()
                    .w_full()
                    .px(px(layout.margin()))
                    .pb(px(14.0))
                    .pt(px(4.0))
                    .flex_none()
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .w_full()
                            .max_w(px(CHAT_WIDTH))
                            .when(
                                !pane.artifacts.open()
                                    && (!pane.saved_board.is_empty()
                                        || pane.artifacts.target(cx).is_some()),
                                |d| {
                                    d.child(
                                        soft_button(format!("reopen-chat-board-{id}"))
                                            .debug_selector(move || {
                                                format!("reopen-chat-board-{id}")
                                            })
                                            .tooltip(|_, cx| {
                                                sidebar_tooltip("Open board (⇧⌘A)", cx)
                                            })
                                            .on_click(cx.listener(move |view, _, window, cx| {
                                                view.reopen_chat_board(id, window, cx)
                                            }))
                                            .child(
                                                svg()
                                                    .path("chrome-icons/artifact.svg")
                                                    .size(px(14.))
                                                    .text_color(colors().accent),
                                            )
                                            .child("Open board"),
                                    )
                                },
                            )
                            .child(self.chat_composer(id, chat, layout, focused, cx)),
                    ),
            );
        }
        view.into_any_element()
    }

    fn chat_menu_button(
        &self,
        id: Uuid,
        menu: ChatMenu,
        button: Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let bounds = self.chats[&id].menu_anchor(menu);
        button
            .relative()
            .child(crate::ui::workspace_view::measure_bounds(bounds.clone()))
            .on_click(cx.listener(move |this, _, _, cx| {
                if this.chats.get(&id).is_none_or(|pane| pane.running()) {
                    return;
                }
                let rect = bounds.get();
                this.show_context_menu(
                    ContextMenuKind::Chat {
                        session_id: id,
                        menu,
                        keyboard: None,
                        scroll: gpui::ScrollHandle::new(),
                    },
                    crate::ui::workspace_view::ContextMenuAnchor::Button {
                        left: rect.left().into(),
                        top: rect.top().into(),
                        bottom: rect.bottom().into(),
                    },
                    cx,
                );
            }))
    }

    /// Keep the current branch and shell launcher close to the composer.
    /// The adjacent disclosure exposes installed agent CLIs without a second toolbar.
    fn terminal_options(
        &self,
        id: Uuid,
        branch: String,
        layout: ChatLayout,
        cx: &mut Context<Self>,
    ) -> Div {
        div()
            .w_full()
            .mt(px(9.0))
            .flex()
            .items_center()
            .gap(px(4.0))
            .when(!layout.stacked(), |bar| {
                bar.child(
                    soft_button(format!("chat-branch-{id}"))
                        .tooltip(|_, cx| sidebar_tooltip("Review branch changes", cx))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.set_right_sidebar_mode(RightSidebarMode::Diff, cx);
                            this.diff_view
                                .update(cx, |diff, cx| diff.show_branch_comparison(cx));
                        }))
                        .child(
                            svg()
                                .path("chrome-icons/git-branch.svg")
                                .size(px(14.0))
                                .flex_none()
                                .text_color(colors().subtle),
                        )
                        .child(div().min_w(px(0.0)).truncate().child(branch)),
                )
            })
            .when(!layout.stacked(), |bar| bar.child(div().flex_1()))
            .when(layout.stacked(), |bar| bar.justify_center())
            .child(
                soft_button(format!("launch-terminal-{id}"))
                    .debug_selector(move || format!("launch-terminal-{id}"))
                    .tooltip(|_, cx| sidebar_tooltip("Open a shell · ⌘T", cx))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.launch_terminal(id, None, window, cx)
                    }))
                    .child(agent_tile(None, 16.0))
                    .when(layout != ChatLayout::Tiny, |b| {
                        b.child(div().min_w(px(0.0)).truncate().child("Terminal"))
                    }),
            )
            .child(
                div()
                    .flex_none()
                    .h(px(14.0))
                    .w(px(1.0))
                    .bg(colors().border_subtle),
            )
            .child(
                self.chat_menu_button(
                    id,
                    ChatMenu::Terminal,
                    soft_button(format!("terminal-agents-{id}"))
                        .flex_none()
                        .size(px(24.0))
                        .px(px(0.0))
                        .tooltip(|_, cx| sidebar_tooltip("Run an agent in a terminal", cx))
                        .child(disclosure()),
                    cx,
                ),
            )
    }

    fn chat_composer(
        &self,
        id: Uuid,
        chat: &ChatSession,
        layout: ChatLayout,
        focused: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let pane = &self.chats[&id];
        let draft = pane.composer.read(cx).text();
        let busy = pane.running();
        let too_long = draft.len() > MAX_PROMPT_BYTES;
        let enabled = busy || (!draft.trim().is_empty() && !too_long);
        let label = self.chat_catalog.label(chat.agent, chat.model.as_deref());
        let message = if too_long {
            Some("Messages can contain up to 64 KiB.")
        } else {
            pane.error.as_deref()
        };
        let access = pane.access;
        let stacked = layout.stacked();
        let tiny = layout == ChatLayout::Tiny;
        let access_controls = div()
            .text_color(colors().subtle)
            .when(!stacked, |group| group.flex_none())
            .when(stacked, |group| group.w_full().justify_between())
            .flex()
            .items_center()
            .gap(px(3.0))
            .child(
                soft_button(format!("chat-add-{id}"))
                    .flex_none()
                    .size(px(27.0))
                    .px(px(0.0))
                    .tooltip(|_, cx| sidebar_tooltip("Add file references", cx))
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.add_chat_files(id, window, cx)),
                    )
                    .child(
                        svg()
                            .path("chrome-icons/paperclip.svg")
                            .size(px(17.0))
                            .text_color(colors().muted),
                    ),
            )
            .child(
                soft_button(format!("chat-access-{id}"))
                    .debug_selector(move || format!("chat-access-{id}"))
                    .when(busy, |b| b.opacity(0.65).cursor_default())
                    .when(access == ChatAccess::Edit, |b| {
                        b.text_color(colors().warning)
                    })
                    .tooltip(move |_, cx| {
                        sidebar_tooltip(
                            match access {
                                ChatAccess::ReadOnly => "Request read-only access from the agent",
                                ChatAccess::Edit => "The agent may edit files without asking",
                            },
                            cx,
                        )
                    })
                    .map(|button| self.chat_menu_button(id, ChatMenu::Permissions, button, cx))
                    .child(
                        svg()
                            .path(if access == ChatAccess::Edit {
                                "chrome-icons/pencil.svg"
                            } else {
                                "chrome-icons/shield.svg"
                            })
                            .size(px(14.0))
                            .flex_none()
                            .text_color(if access == ChatAccess::Edit {
                                colors().warning
                            } else {
                                colors().subtle
                            }),
                    )
                    .when(!tiny, |button| {
                        button.child(div().truncate().min_w(px(0.0)).child(access.label()))
                    })
                    .child(disclosure()),
            );
        let send_controls = div()
            .min_w(px(0.0))
            .when(stacked, |group| group.w_full().justify_between())
            .when(!stacked, |group| group.flex_1().justify_end())
            .flex()
            .items_center()
            .gap(px(3.0))
            .child(
                soft_button(format!("chat-agent-{id}"))
                    .debug_selector(move || format!("chat-agent-{id}"))
                    .when(busy, |b| b.opacity(0.65).cursor_default())
                    .tooltip({
                        let hint = format!(
                            "Choose model and reasoning · {label}{}",
                            chat.effort
                                .map_or(String::new(), |e| format!(" · {}", e.label()))
                        );
                        move |_, cx| sidebar_tooltip(hint.clone(), cx)
                    })
                    .relative()
                    .child(crate::ui::workspace_view::measure_bounds(
                        pane.model_bounds.clone(),
                    ))
                    .on_click(cx.listener(move |this, _, _, cx| this.open_models(id, cx)))
                    .child(agent_tile(Some(chat.agent.label()), 16.0))
                    .when(!tiny, |button| {
                        button.child(div().truncate().min_w(px(0.0)).child(label))
                    })
                    .when_some(
                        chat.effort.filter(|_| layout == ChatLayout::Regular),
                        |button, effort| {
                            button.child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(colors().subtle)
                                    .flex_none()
                                    .child(effort.label()),
                            )
                        },
                    ),
            )
            .child(
                div()
                    .id(SharedString::from(format!("chat-send-{id}")))
                    .debug_selector(move || format!("chat-send-{id}"))
                    .flex_none()
                    .size(px(31.0))
                    .rounded(px(crate::ui::theme::PANEL_RADIUS))
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(if enabled {
                        colors().foreground
                    } else {
                        mix(colors().terminal, colors().foreground, 0.115)
                    })
                    .when(enabled, |b| b.cursor_pointer().hover(|b| b.opacity(0.86)))
                    .tooltip(move |_, cx| {
                        sidebar_tooltip(
                            if busy {
                                "Stop · Esc"
                            } else {
                                "Send · Return    New line · ⇧Return"
                            },
                            cx,
                        )
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if busy {
                            this.cancel_chat(id, cx);
                        } else if enabled {
                            this.send_chat(id, cx);
                        }
                        this.focus_terminal(id, window, cx);
                    }))
                    .when(busy, |b| {
                        b.child(div().size(px(11.0)).rounded(px(2.0)).bg(colors().terminal))
                    })
                    .when(!busy, |b| {
                        b.child(
                            svg()
                                .path("chrome-icons/arrow-up.svg")
                                .size(px(17.0))
                                .text_color(if enabled {
                                    colors().terminal
                                } else {
                                    colors().muted
                                }),
                        )
                    }),
            );
        let controls = div()
            .w_full()
            .flex()
            .when(stacked, |bar| bar.flex_col())
            .items_center()
            .gap(px(3.0))
            .child(access_controls)
            .child(send_controls);
        div()
            .w_full()
            .min_w(px(0.0))
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(7.0))
            .relative()
            .child(crate::ui::workspace_view::measure_bounds(
                pane.surface_bounds.clone(),
            ))
            .when(pane.reset_context, |form| {
                form.child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(6.))
                        .text_color(colors().muted)
                        .text_size(px(12.))
                        .child(
                            div()
                                .min_w(px(0.))
                                .truncate()
                                .child("Next message starts a fresh context"),
                        )
                        .child(
                            soft_button(format!("chat-undo-reset-{id}"))
                                .debug_selector(move || format!("chat-undo-reset-{id}"))
                                .flex_none()
                                .child("Undo")
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if let Some(pane) = this.chats.get_mut(&id) {
                                        pane.reset_context = false;
                                        cx.notify();
                                    }
                                })),
                        ),
                )
            })
            .when_some(message, |form, error| {
                form.child(
                    div()
                        .px(px(4.0))
                        .text_size(px(12.0))
                        .text_color(colors().danger)
                        .child(error.to_owned()),
                )
            })
            .child(
                div()
                    .w_full()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .rounded(px(crate::ui::theme::PANEL_RADIUS))
                    .border_1()
                    .border_color(mix(
                        colors().terminal,
                        colors().foreground,
                        if focused { 0.165 } else { 0.095 },
                    ))
                    .bg(mix(colors().terminal, colors().foreground, 0.048))
                    .when(!colors().is_dark(), |surface| surface.shadow_sm())
                    .px(px(if tiny {
                        2.
                    } else if stacked {
                        7.
                    } else {
                        12.
                    }))
                    .pt(px(14.0))
                    .pb(px(9.0))
                    .child(
                        div()
                            .w_full()
                            .min_w(px(0.0))
                            .px(px(4.0))
                            .child(pane.composer.clone()),
                    )
                    .child(controls),
            )
    }

    fn add_chat_files(&mut self, id: Uuid, window: &mut Window, cx: &mut Context<Self>) {
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Add references".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = picker.await;
            let _ = this.update_in(cx, |this, window, cx| {
                let error = match result {
                    Ok(Ok(Some(paths))) => {
                        this.insert_chat_paths(id, &paths, cx);
                        None
                    }
                    Ok(Err(error)) => Some(format!("Could not choose files: {error}")),
                    _ => None,
                };
                if let Some(pane) = this.chats.get_mut(&id) {
                    pane.error = error;
                }
                this.focus_terminal(id, window, cx);
                cx.notify();
            });
        })
        .detach();
    }
}
