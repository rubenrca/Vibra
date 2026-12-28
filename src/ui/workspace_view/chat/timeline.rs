//! A compact transcript with optional activity and per-response Git comparisons.
use gpui::{
    ClipboardItem, Context, Div, FontWeight, SharedString, Window, div, prelude::*, px, relative,
    svg,
};
use uuid::Uuid;

use super::{ChatPane, LiveTurn, WorkspaceView, render::soft_button};
use crate::domain::chat::{
    ChatChanges, ChatSession, ChatTurn, ChatWork, StepKind,
    visualize::{self, Part},
};
use crate::infrastructure::clock::local_utc_offset;
use crate::ui::{
    agent_marks::agent_tile,
    markdown::markdown_chat,
    theme::{CONTROL_RADIUS, MONO_FONT, PANEL_RADIUS, colors, frame_hover, mix},
    visualization::{Delivery, Visualization},
    workspace_view::{RightSidebarMode, sidebar_tooltip},
};

fn duration(seconds: u64) -> String {
    match seconds {
        0 => "under a second".into(),
        1..60 => format!("{seconds}s"),
        60..3600 => format!("{}m {}s", seconds / 60, seconds % 60),
        _ => format!("{}h {}m", seconds / 3600, seconds / 60 % 60),
    }
}

fn clock(timestamp: u64) -> String {
    let epoch = timestamp as i64;
    let local = epoch
        .saturating_add(local_utc_offset(epoch) as i64)
        .rem_euclid(86400);
    format!("{:02}:{:02}", local / 3600, local / 60 % 60)
}

fn chevron(open: bool) -> impl IntoElement {
    svg()
        .path(if open {
            "chrome-icons/chevron-down.svg"
        } else {
            "chrome-icons/chevron-right.svg"
        })
        .size(px(11.0))
        .flex_none()
        .text_color(colors().subtle)
}

fn counts(added: usize, deleted: usize) -> Div {
    div()
        .flex()
        .items_center()
        .flex_none()
        .gap(px(6.0))
        .font_family(MONO_FONT)
        .text_size(px(11.0))
        .when(added != 0, |d| {
            d.child(
                div()
                    .text_color(colors().diff_added)
                    .child(format!("+{added}")),
            )
        })
        .when(deleted != 0, |d| {
            d.child(
                div()
                    .text_color(colors().diff_deleted)
                    .child(format!("−{deleted}")),
            )
        })
}

fn step_icon(kind: StepKind) -> &'static str {
    match kind {
        StepKind::Read => "chrome-icons/files.svg",
        StepKind::Search => "chrome-icons/search.svg",
        StepKind::Edit => "chrome-icons/pencil.svg",
        StepKind::Command => "chrome-icons/terminal.svg",
        StepKind::Plan => "chrome-icons/rows.svg",
        StepKind::Delegate => "chrome-icons/split-view.svg",
        StepKind::Tool => "chrome-icons/settings.svg",
        StepKind::Update => "chrome-icons/comment.svg",
    }
}

fn progress_summary(work: &ChatWork, live: bool, agent: &'static str) -> Div {
    div()
        .w_full()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(12.))
        .text_size(px(12.))
        .text_color(colors().muted)
        .when_some(work.subagents, |row, counts| {
            let running = counts
                .total
                .saturating_sub(counts.completed.saturating_add(counts.failed));
            let total = counts.total;
            let label = if total == 1 {
                "1 subagent".to_string()
            } else {
                format!("{total} subagents")
            };
            row.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .children((0..total.min(3)).map(|n| {
                        div()
                            .when(n > 0, |s| s.ml(px(-9.)))
                            .child(agent_tile(Some(agent), 16.))
                    }))
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(colors().foreground)
                            .child(label),
                    )
                    .when(live && running > 0, |s| {
                        s.child(
                            div()
                                .text_color(colors().accent)
                                .child(format!("{running} working")),
                        )
                    })
                    .when(counts.completed != 0, |s| {
                        s.child(format!("{} done", counts.completed))
                    })
                    .when(counts.failed != 0, |s| {
                        s.child(
                            div()
                                .text_color(colors().warning)
                                .child(format!("{} stopped", counts.failed)),
                        )
                    }),
            )
        })
        .when_some(work.plan, |row, plan| {
            row.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        svg()
                            .path(if plan.completed == plan.total {
                                "chrome-icons/check.svg"
                            } else {
                                "chrome-icons/rows.svg"
                            })
                            .size(px(13.))
                            .flex_none()
                            .text_color(if plan.completed == plan.total {
                                colors().success
                            } else {
                                colors().subtle
                            }),
                    )
                    .child(format!(
                        "{} of {} tasks complete",
                        plan.completed, plan.total
                    )),
            )
        })
}

fn work_log(work: &ChatWork) -> Div {
    div()
        .ml(px(5.))
        .pl(px(13.))
        .border_l_1()
        .border_color(colors().border_subtle)
        .flex()
        .flex_col()
        .gap(px(5.))
        .text_size(px(12.5))
        .line_height(px(19.))
        .text_color(colors().muted)
        .children(work.steps.iter().map(|step| {
            let note = step.kind == StepKind::Update;
            div()
                .min_w(px(0.))
                .flex()
                .items_start()
                .gap(px(8.))
                .child(
                    svg()
                        .path(step_icon(step.kind))
                        .size(px(13.))
                        .mt(px(3.))
                        .flex_none()
                        .text_color(colors().subtle),
                )
                .child(
                    div()
                        .min_w(px(0.))
                        .when(!note, |s| s.truncate())
                        .child(step.label.clone()),
                )
                .when(step.count > 1, |line| {
                    line.child(
                        div()
                            .flex_none()
                            .text_color(colors().subtle)
                            .child(format!("×{}", step.count)),
                    )
                })
        }))
}

fn boundary() -> Div {
    let line = || div().flex_1().h(px(1.)).bg(colors().border_subtle);
    div()
        .w_full()
        .flex()
        .items_center()
        .gap(px(10.))
        .mb(px(12.))
        .text_size(px(11.5))
        .text_color(colors().subtle)
        .child(line())
        .child("Fresh context")
        .child(line())
}

struct TurnRow<'a> {
    id: Uuid,
    key: (u64, usize),
    pane: &'a ChatPane,
    chat: &'a ChatSession,
    turn: &'a ChatTurn,
    live: Option<&'a LiveTurn>,
}

impl WorkspaceView {
    pub(super) fn response(
        &self,
        id: Uuid,
        key: (u64, usize),
    ) -> Option<(&ChatTurn, Option<&LiveTurn>)> {
        let pane = self.chats.get(&id)?;
        let chat = self.snapshot.chat(id)?;
        let position = key.1.checked_sub(pane.first_turn)?;
        let turn = chat.turns.get(position).filter(|t| t.timestamp == key.0)?;
        let live = pane
            .turn
            .as_ref()
            .filter(|_| position + 1 == chat.turns.len());
        Some((turn, live))
    }

    pub(super) fn chat_turn(&self, id: Uuid, n: usize, cx: &mut Context<Self>) -> Div {
        let (Some(chat), Some(pane)) = (self.snapshot.chat(id), self.chats.get(&id)) else {
            return div();
        };
        let Some(turn) = chat.turns.get(n) else {
            return div();
        };
        let last = n + 1 == chat.turns.len();
        let row = TurnRow {
            id,
            key: (turn.timestamp, pane.first_turn + n),
            pane,
            chat,
            turn,
            live: pane.turn.as_ref().filter(|_| last),
        };
        let mut label = self.chat_catalog.label(chat.agent, turn.model.as_deref());
        if let Some(effort) = turn.effort {
            label.push_str(" · ");
            label.push_str(effort.label());
        }

        div()
            .w_full()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(11.))
            .when(n == 0, |row| row.pt(px(28.)))
            .pb(px(if last { 20. } else { 16. }))
            .when(n == 0 && chat.truncated, |row| {
                row.child(
                    div()
                        .text_size(px(12.))
                        .text_color(colors().subtle)
                        .child("Showing recent messages"),
                )
            })
            .when(turn.context_reset, |body| body.child(boundary()))
            .child(row.question(cx))
            .child(row.answer(label, cx))
    }

    fn open_response_diff(
        &mut self,
        id: Uuid,
        key: (u64, usize),
        path: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(changes) = self
            .response(id, key)
            .and_then(|(turn, _)| turn.work.as_ref()?.changes.clone())
        else {
            return;
        };
        self.snapshot.select_terminal_global(id);
        self.set_workspace_mode(RightSidebarMode::Diff, cx);
        self.diff_view.update(cx, |diff, cx| {
            diff.open_chat_diff(&changes, path, window, cx)
        });
    }
}

impl TurnRow<'_> {
    fn copy_button(&self, prompt: bool, cx: &mut Context<WorkspaceView>) -> gpui::Stateful<Div> {
        let (id, key, index) = (self.id, self.key, self.key.1);
        let kind = if prompt { "message" } else { "response" };
        let copied = self.pane.copied == Some((key.0, index, prompt));
        soft_button(format!("copy-{kind}-{id}-{index}"))
            .debug_selector(move || format!("copy-{kind}-{id}-{index}"))
            .size(px(22.0))
            .flex_none()
            .px(px(0.0))
            .tooltip(move |_, cx| {
                sidebar_tooltip(
                    if copied {
                        "Copied"
                    } else if prompt {
                        "Copy message"
                    } else {
                        "Copy response"
                    },
                    cx,
                )
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                let Some((turn, live)) = this.response(id, key) else {
                    return;
                };
                let text = if prompt {
                    &turn.prompt
                } else {
                    live.map_or(&turn.reply, |t| &t.reply)
                };
                cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                if let Some(pane) = this.chats.get_mut(&id) {
                    pane.copied = Some((key.0, index, prompt));
                    pane._copy_feedback = Some(cx.spawn(async move |this, cx| {
                        gpui::Timer::after(std::time::Duration::from_millis(1400)).await;
                        let _ = this.update(cx, |this, cx| {
                            if let Some(pane) = this.chats.get_mut(&id) {
                                pane.copied = None;
                                cx.notify();
                            }
                        });
                    }));
                    cx.notify();
                }
            }))
            .child(
                svg()
                    .path(if copied {
                        "chrome-icons/check.svg"
                    } else {
                        "chrome-icons/copy.svg"
                    })
                    .size(px(13.0))
                    .text_color(if copied {
                        colors().success
                    } else {
                        colors().subtle
                    }),
            )
    }

    fn edit_button(
        &self,
        suffix: &'static str,
        cx: &mut Context<WorkspaceView>,
    ) -> gpui::Stateful<Div> {
        let (id, key, index) = (self.id, self.key, self.key.1);
        soft_button(format!("edit-message-{id}-{index}-{suffix}"))
            .debug_selector(move || format!("edit-message-{id}-{index}-{suffix}"))
            .flex_none()
            .when(suffix == "prompt", |b| b.size(px(22.)).px(px(0.)))
            .when(suffix == "error", |b| b.bg(frame_hover()))
            .tooltip(|_, cx| sidebar_tooltip("Edit as a new message", cx))
            .child(
                svg()
                    .path("chrome-icons/pencil.svg")
                    .size(px(13.))
                    .text_color(colors().subtle),
            )
            .when(suffix == "error", |b| {
                b.child(
                    div()
                        .min_w(px(0.))
                        .truncate()
                        .child("Edit as a new message"),
                )
            })
            .on_click(cx.listener(move |this, _, window, cx| {
                let Some((turn, _)) = this.response(id, key) else {
                    return;
                };
                let prompt = turn.prompt.clone();
                if let Some(pane) = this.chats.get(&id) {
                    pane.composer
                        .update(cx, |input, cx| input.append_text(&prompt, cx));
                }
                this.focus_terminal(id, window, cx);
            }))
    }

    fn question(&self, cx: &mut Context<WorkspaceView>) -> Div {
        let (turn, key, index) = (self.turn, self.key, self.key.1);
        div()
            .group("chat-question")
            .w_full()
            .flex()
            .flex_col()
            .items_end()
            .gap(px(3.0))
            .child(
                div()
                    .max_w(relative(0.80))
                    .min_w(px(0.0))
                    .rounded(px(PANEL_RADIUS))
                    .bg(mix(colors().terminal, colors().foreground, 0.088))
                    .px(px(14.0))
                    .py(px(10.0))
                    .text_size(px(14.5))
                    .line_height(px(22.0))
                    .text_color(colors().foreground)
                    .child(turn.prompt.clone()),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(3.0))
                    .text_size(px(11.0))
                    .text_color(colors().subtle)
                    .when(self.pane.copied != Some((key.0, index, true)), |row| {
                        row.opacity(0.)
                            .group_hover("chat-question", |row| row.opacity(1.))
                    })
                    .child(div().mr(px(4.)).child(clock(turn.timestamp)))
                    .child(self.edit_button("prompt", cx))
                    .child(self.copy_button(true, cx)),
            )
    }

    fn header(
        &self,
        label: &str,
        expanded: bool,
        cx: &mut Context<WorkspaceView>,
    ) -> gpui::Stateful<Div> {
        let (id, key, index, live) = (self.id, self.key, self.key.1, self.live);
        let error = self.turn.error.as_deref();
        let work = self.turn.work.as_ref();
        let can_expand = self.work().is_some_and(|w| !w.steps.is_empty());
        let status = if let Some(live) = live {
            format!("{}…", live.activity)
        } else if let Some(work) = work {
            let summary = match error {
                Some("Stopped." | "This turn was interrupted.") => "Stopped after",
                Some(_) => "Failed after",
                None => "Worked for",
            };
            format!("{summary} {}", duration(work.duration))
        } else {
            label.to_owned()
        };
        div()
            .id(SharedString::from(format!("chat-work-{id}-{index}")))
            .debug_selector(move || format!("chat-work-{id}-{index}"))
            .min_w(px(0.0))
            .w_full()
            .h(px(31.0))
            .pb(px(6.))
            .flex()
            .items_center()
            .gap(px(6.0))
            .text_size(px(12.5))
            .text_color(colors().subtle)
            .border_b_1()
            .border_color(mix(colors().terminal, colors().foreground, 0.065))
            .tooltip({
                let model = label.to_owned();
                move |_, cx| sidebar_tooltip(model.clone(), cx)
            })
            .when(live.is_some(), |row| {
                row.child(
                    div()
                        .size(px(6.))
                        .flex_none()
                        .rounded(px(3.))
                        .bg(colors().accent),
                )
            })
            .child(div().truncate().min_w(px(0.0)).child(status))
            .when(can_expand, |row| {
                row.cursor_pointer()
                    .hover(|s| s.text_color(colors().foreground))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(pane) = this.chats.get_mut(&id) {
                            if !pane.expanded_work.remove(&key) {
                                pane.expanded_work.insert(key);
                            }
                            cx.notify();
                        }
                    }))
                    .child(chevron(expanded))
            })
            .when_some(live, |row, turn| {
                let secs = turn.started.elapsed().as_secs();
                row.child(div().flex_1()).when(secs > 0, |s| {
                    s.child(div().flex_none().text_size(px(11.5)).child(duration(secs)))
                })
            })
    }

    fn work(&self) -> Option<&ChatWork> {
        self.live.map(|t| &t.work).or(self.turn.work.as_ref())
    }

    fn answer(&self, label: String, cx: &mut Context<WorkspaceView>) -> Div {
        let (key, index, live, chat) = (self.key, self.key.1, self.live, self.chat);
        let text = live.map_or(self.turn.reply.as_str(), |t| t.reply.as_str());
        let error = self.turn.error.as_deref().filter(|_| live.is_none());
        let work = self.work();
        let expanded = self.pane.expanded_work.contains(&key);
        div()
            .group("chat-answer")
            .w_full()
            .flex()
            .flex_col()
            .gap(px(11.0))
            .child(self.header(&label, expanded, cx))
            .when_some(
                work.filter(|w| w.plan.is_some() || w.subagents.is_some()),
                |body, work| body.child(progress_summary(work, live.is_some(), chat.agent.label())),
            )
            .when_some(work.filter(|_| expanded), |body, work| {
                body.child(work_log(work))
            })
            .when_some(
                live.filter(|_| !expanded && text.is_empty()).and_then(|t| {
                    t.work
                        .steps
                        .iter()
                        .rev()
                        .find(|s| s.kind == StepKind::Update)
                }),
                |body, note| {
                    body.child(
                        div()
                            .text_size(px(14.))
                            .line_height(px(21.))
                            .text_color(colors().muted)
                            .child(note.label.clone()),
                    )
                },
            )
            .when(!text.is_empty(), |body| self.content(body, text, cx))
            .when_some(error, |body, error| {
                body.child(
                    div()
                        .text_size(px(13.0))
                        .line_height(px(18.0))
                        .text_color(if error == "Stopped." {
                            colors().subtle
                        } else {
                            colors().danger
                        })
                        .child(error.to_owned()),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(5.))
                        .text_size(px(12.))
                        .text_color(colors().muted)
                        .child(self.edit_button("error", cx)),
                )
            })
            .when_some(work.and_then(|w| w.changes.as_ref()), |body, changes| {
                body.child(self.changes(changes, cx))
            })
            .when(!text.is_empty(), |body| {
                body.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(7.))
                        .text_size(px(11.5))
                        .text_color(colors().subtle)
                        .when(self.pane.copied != Some((key.0, index, false)), |row| {
                            row.opacity(0.)
                                .group_hover("chat-answer", |row| row.opacity(1.))
                        })
                        .child(self.copy_button(false, cx))
                        .child(agent_tile(Some(chat.agent.label()), 14.))
                        .child(div().min_w(px(0.)).truncate().child(label)),
                )
            })
    }

    fn content(&self, body: Div, text: &str, cx: &mut Context<WorkspaceView>) -> Div {
        let (id, index, chat, turn, live, pane) = (
            self.id, self.key.1, self.chat, self.turn, self.live, self.pane,
        );
        let position = index - pane.first_turn;
        let base = format!("chat-answer-{id}-{}-{index}", turn.timestamp);
        if !visualize::possible(text) {
            return body.child(markdown_chat(&base, text));
        }
        let thread = self
            .work()
            .and_then(|w| w.visualization_thread)
            .or_else(|| {
                // Never resolve a pre-/clear reply against the new conversation.
                if chat
                    .turns
                    .iter()
                    .skip(position + 1)
                    .any(|t| t.context_reset)
                {
                    None
                } else {
                    chat.thread_id
                }
            });
        let mut body = body;
        let parts = visualize::reply_parts(chat.agent, &turn.prompt, text, live.is_some());
        // A restored conversation has the complete reply but no live canvas.
        // Keep the sibling frames together without touching old file paths.
        let frames = std::rc::Rc::new(
            parts
                .iter()
                .filter_map(|part| match part {
                    Part::Visual(v) if v.canvas && v.source.embedded() => Some(v.clone()),
                    _ => None,
                })
                .collect::<Vec<_>>(),
        );
        for (i, part) in parts.into_iter().enumerate() {
            let key = format!("{base}-{i}");
            body = match part {
                Part::Text(markdown) => body.child(markdown_chat(&key, markdown)),
                Part::Visual(visual) if live.is_none() && turn.error.is_none() => {
                    let workspace = cx.weak_entity();
                    let target = visual.clone();
                    let memory = pane.visualization_memory.clone();
                    let card_id = format!("visual-{key}");
                    let frames = frames.clone();
                    let open = move |_: &mut Window, cx: &mut gpui::App| {
                        let _ = workspace.update(cx, |view, cx| {
                            if target.canvas
                                && target.source.embedded()
                                && frames.len() > 1
                                && view
                                    .chats
                                    .get(&id)
                                    .is_some_and(|p| p.artifacts.target(cx).is_none())
                            {
                                for peer in frames.iter().filter(|v| *v != &target) {
                                    view.show_chat_artifact(
                                        id,
                                        peer.clone(),
                                        thread,
                                        Delivery::Agent,
                                        cx,
                                    );
                                }
                            }
                            let delivery = if target.source.embedded() && !target.canvas {
                                Delivery::Inline(memory.get(&card_id))
                            } else {
                                Delivery::Open
                            };
                            view.show_chat_artifact(id, target.clone(), thread, delivery, cx);
                        });
                    };
                    if visualize::uses_canvas(
                        &turn.prompt,
                        visual.canvas || self.work().is_some_and(|w| w.continued_artifact),
                    ) {
                        body.child(
                            soft_button(format!("open-artifact-{key}"))
                                .debug_selector(move || format!("open-artifact-{key}"))
                                .border_1()
                                .border_color(colors().border_subtle)
                                .child(
                                    svg()
                                        .path("chrome-icons/artifact.svg")
                                        .size(px(14.))
                                        .text_color(colors().accent),
                                )
                                .child(div().min_w(px(0.)).truncate().child(
                                    if visual.title == "Visualization" {
                                        "Open artifact".to_owned()
                                    } else {
                                        visual.title
                                    },
                                ))
                                .child(svg().path("chrome-icons/chevron-right.svg").size(px(12.)))
                                .on_click(move |_, window, cx| open(window, cx)),
                        )
                    } else {
                        body.child(Visualization::chat(
                            (id, format!("visual-{key}")),
                            visual,
                            thread,
                            pane.visualization_memory.clone(),
                            pane.scroll.clone(),
                            WorkspaceView::chat_insert(id, cx),
                            open,
                        ))
                    }
                }
                _ => body.child(div().text_size(px(12.)).text_color(colors().muted).child(
                    if live.is_some() {
                        "Preparing visualization…"
                    } else {
                        "Visualization unavailable."
                    },
                )),
            };
        }
        body
    }

    fn changes(&self, changes: &ChatChanges, cx: &mut Context<WorkspaceView>) -> Div {
        let (id, key) = (self.id, self.key);
        let expanded = self.pane.expanded_files.contains(&key);
        let index = key.1;
        let count = changes.files;
        let summary = if count == 1 {
            "1 changed file".to_string()
        } else {
            format!("{count} changed files")
        };
        let toggle = div()
            .id(SharedString::from(format!("chat-files-{id}-{index}")))
            .debug_selector(move || format!("chat-files-{id}-{index}"))
            .h(px(28.0))
            .min_w(px(0.0))
            .flex()
            .items_center()
            .gap(px(8.0))
            .cursor_pointer()
            .text_color(colors().muted)
            .hover(|row| row.text_color(colors().foreground))
            .child(chevron(expanded))
            .child(
                div()
                    .min_w(px(0.0))
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .child(summary),
            )
            .child(counts(changes.additions, changes.deletions))
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(pane) = this.chats.get_mut(&id) {
                    if !pane.expanded_files.remove(&key) {
                        pane.expanded_files.insert(key);
                    }
                    cx.notify();
                }
            }));
        let open = soft_button(format!("chat-diff-{id}-{index}"))
            .debug_selector(move || format!("chat-diff-{id}-{index}"))
            .flex_none()
            .text_size(px(12.0))
            .gap(px(5.0))
            .child(
                svg()
                    .path("chrome-icons/diff-unified.svg")
                    .size(px(13.0))
                    .text_color(colors().muted),
            )
            .child("Open diff")
            .tooltip(|_, cx| {
                sidebar_tooltip(
                    "Review all edits made during this turn, including concurrent changes",
                    cx,
                )
            })
            .on_click(cx.listener(move |this, _, window, cx| {
                this.open_response_diff(id, key, None, window, cx)
            }));
        div()
            .mt(px(4.0))
            .w_full()
            .px(px(7.0))
            .py(px(5.0))
            .rounded(px(CONTROL_RADIUS))
            .bg(mix(colors().terminal, colors().foreground, 0.032))
            .border_1()
            .border_color(colors().border_subtle)
            .flex()
            .flex_col()
            .text_size(px(12.0))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .pl(px(4.0))
                    .child(toggle)
                    .child(open),
            )
            .when(expanded, |body| {
                body.children(changes.preview.iter().enumerate().map(|(n, file)| {
                    let path = file.path.clone();
                    div()
                        .id(SharedString::from(format!("turn-file-{id}-{index}-{n}")))
                        .h(px(27.0))
                        .flex()
                        .items_center()
                        .gap(px(7.0))
                        .px(px(7.0))
                        .rounded(px(CONTROL_RADIUS))
                        .cursor_pointer()
                        .hover(|r| r.bg(frame_hover()))
                        .text_color(colors().muted)
                        .child(
                            svg()
                                .path("file-icons/file.svg")
                                .size(px(13.0))
                                .flex_none()
                                .text_color(colors().subtle),
                        )
                        .child(div().min_w(px(0.0)).truncate().flex_1().child(path.clone()))
                        .tooltip({
                            let hint = path.clone();
                            move |_, cx| sidebar_tooltip(hint.clone(), cx)
                        })
                        .child(counts(file.additions, file.deletions))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.open_response_diff(id, key, Some(path.clone()), window, cx)
                        }))
                }))
                .when(count > changes.preview.len(), |body| {
                    body.child(
                        soft_button(format!("chat-more-files-{id}-{index}"))
                            .debug_selector(move || format!("chat-more-files-{id}-{index}"))
                            .text_size(px(12.0))
                            .text_color(colors().muted)
                            .child(format!("View all {count} files"))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.open_response_diff(id, key, None, window, cx)
                            })),
                    )
                })
            })
    }
}
