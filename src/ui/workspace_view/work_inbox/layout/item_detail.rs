use super::*;
use crate::domain::work_items::WorkComment;
use crate::ui::markdown::{markdown, safe_link};

/// Reading width of the conversation.
const PROSE_WIDTH: f32 = 800.0;
/// Space between the detail card's edge and its content.
const DETAIL_INSET: f32 = 18.0;

impl WorkspaceView {
    pub(super) fn inbox_detail_panel(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(item) = self.selected_work_item() else {
            return div().into_any_element();
        };
        let state = self.work_inbox.details.get(&item.url);
        let pull = item.kind == WorkKind::PullRequest;
        let tab = if pull {
            self.work_inbox.detail_tab
        } else {
            DetailTab::Summary
        };
        let mut header = div()
            .flex_none()
            .min_w(px(0.0))
            .px(px(DETAIL_INSET))
            .pt(px(14.0))
            .pb(px(if pull { 0.0 } else { 14.0 }))
            .flex()
            .flex_col()
            .gap(px(10.0))
            .border_b_1()
            .border_color(colors().border_subtle)
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(6.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .pt(px(2.0))
                            .text_size(px(16.0))
                            .line_height(px(22.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(colors().foreground)
                            .child(item.title.clone()),
                    )
                    .child({
                        let url = item.url.clone();
                        icon_button(
                            "inbox-external",
                            "chrome-icons/open-external.svg",
                            "Open on GitHub · O",
                        )
                        .on_click(move |_, _, cx| cx.open_url(&url))
                    })
                    .child(
                        icon_button(
                            "inbox-more",
                            "chrome-icons/ellipsis.svg",
                            if self.work_inbox.show_item_actions {
                                "Hide actions"
                            } else {
                                "More actions"
                            },
                        )
                        .debug_selector(|| "inbox-more".into())
                        .when(self.work_inbox.show_item_actions, |button| {
                            button.bg(card_selected())
                        })
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.dismiss_inbox_menu();
                            this.work_inbox.show_item_actions = !this.work_inbox.show_item_actions;
                            this.work_inbox.comment_editing = false;
                            cx.notify();
                        })),
                    ),
            )
            .when(self.work_inbox.show_item_actions, |bar| {
                bar.child(self.inbox_header_actions(item, state, cx))
            })
            .child(self.inbox_meta_row(item, state, cx));
        if let Some(feedback) = self.inbox_local_feedback(&item.url) {
            header = header.child(feedback);
        }
        if pull {
            header = header.child(self.inbox_detail_tabs(state, cx));
        }
        let full_bleed = pull
            && (tab == DetailTab::Code
                || (tab == DetailTab::Commits
                    && state.is_some_and(|state| state.selected_commit.is_some())));
        let body = if full_bleed {
            div()
                .flex_1()
                .min_h(px(0.0))
                .flex()
                .flex_col()
                .child(if tab == DetailTab::Code {
                    self.inbox_diff_body(item, state, cx)
                } else {
                    self.inbox_commits_body(item, state, cx)
                })
                .into_any_element()
        } else {
            div()
                .id(SharedString::from(format!(
                    "inbox-detail-scroll-{}-{}",
                    item.url, tab as u8
                )))
                .flex_1()
                .min_h(px(0.0))
                .overflow_y_scroll()
                .px(px(DETAIL_INSET))
                .pt(px(20.0))
                .pb(px(28.0))
                .child(div().w_full().max_w(px(PROSE_WIDTH)).child(match tab {
                    DetailTab::Checks => self.inbox_checks_body(item, state, cx),
                    DetailTab::Commits => self.inbox_commits_body(item, state, cx),
                    _ => self.inbox_summary_body(item, state, cx),
                }))
                .into_any_element()
        };
        let center = div()
            .flex_1()
            .min_w(px(0.0))
            .h_full()
            .flex()
            .flex_col()
            .child(header)
            .child(body);
        div()
            .relative()
            .flex_1()
            .min_w(px(0.0))
            .h_full()
            .flex()
            .child(center)
            .when(
                self.work_inbox.composer_open || self.work_inbox.discussion_open,
                |row| row.child(self.inbox_agent_panel(item, cx)),
            )
            .into_any_element()
    }

    /// Agent actions, the link to GitHub, and the pull request's state menu.
    fn inbox_header_actions(
        &self,
        item: &WorkItem,
        state: Option<&ItemState>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let pull = item.kind == WorkKind::PullRequest;
        let summary = state.and_then(|state| state.summary.data.as_ref());
        let actions = super::merge::available_pr_actions(item, summary);
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(
                header_button(
                    "inbox-send-to-agent",
                    Some("chrome-icons/send.svg"),
                    "Send to agent",
                    !pull,
                )
                .tooltip(|_, cx| sidebar_tooltip("Start an agent on this task (A)", cx))
                .on_click(cx.listener(|this, _, _, cx| this.open_inbox_composer(cx))),
            )
            .child(
                header_button("inbox-ask", Some("chrome-icons/comment.svg"), "Ask", false)
                    .tooltip(|_, cx| sidebar_tooltip("Ask an agent about it, read-only", cx))
                    .on_click(
                        cx.listener(|this, _, window, cx| this.open_inbox_discussion(window, cx)),
                    ),
            )
            .when(pull && !actions.is_empty(), |row| {
                row.child(
                    header_button("inbox-pr-actions", None, "PR actions", false)
                        .child(
                            svg()
                                .path("chrome-icons/chevron-down.svg")
                                .size(px(12.0))
                                .text_color(colors().subtle),
                        )
                        .on_click(cx.listener(|this, event, _, cx| {
                            this.open_inbox_menu(InboxMenu::PrActions, event, cx)
                        })),
                )
            })
    }

    /// State, number, people, branch, freshness, agents, and labels.
    fn inbox_meta_row(
        &self,
        item: &WorkItem,
        state: Option<&ItemState>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let (icon, color) = status_mark(item);
        let (label, label_color) = match item.pull_step() {
            Some(step) => (step.label().to_owned(), step_color(step)),
            None => (item.state_label.clone(), color),
        };
        let sessions: Vec<_> = self
            .settings
            .inbox
            .linked_sessions
            .get(&item.url)
            .into_iter()
            .flatten()
            .filter_map(|pane| {
                self.snapshot
                    .terminal_sessions()
                    .find(|session| session.id == *pane)
            })
            .collect();
        let dot = || div().flex_none().text_color(colors().subtle).child("·");
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(6.0))
            .text_size(px(12.0))
            .text_color(colors().subtle)
            .child(
                div()
                    .flex_none()
                    .h(px(22.0))
                    .pl(px(7.0))
                    .pr(px(9.0))
                    .rounded(px(crate::ui::theme::SMALL_CONTROL_RADIUS))
                    .flex()
                    .items_center()
                    .gap(px(5.0))
                    .bg(tinted(label_color, 0.14))
                    .text_color(label_color)
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .child(svg().path(icon).size(px(12.0)).text_color(label_color))
                    .child(label),
            )
            .child(
                div()
                    .flex_none()
                    .text_color(colors().muted)
                    .child(item.reference.clone()),
            )
            .when(!item.author.is_empty(), |row| {
                row.child(dot()).child(person(&item.author))
            })
            .when(item.kind == WorkKind::Issue, |row| {
                row.child(dot()).map(|row| {
                    if item.assignees.is_empty() {
                        row.child("Unassigned")
                    } else {
                        row.children(item.assignees.iter().map(|name| person(name)))
                    }
                })
            })
            .when_some(item.pull.as_ref(), |row, pull| {
                let base = state
                    .and_then(|state| state.summary.data.as_ref())
                    .map(|detail| detail.base_ref.clone())
                    .filter(|base| !base.is_empty())
                    .unwrap_or_else(|| pull.base_ref.clone());
                row.child(dot())
                    .when(!base.is_empty(), |row| {
                        row.child(branch_chip(base)).child(
                            svg()
                                .path("chrome-icons/chevron-left.svg")
                                .size(px(11.0))
                                .flex_none()
                                .text_color(colors().subtle),
                        )
                    })
                    .map(|row| {
                        if self.work_inbox.show_item_actions {
                            row.child(self.inbox_branch_pill(item, cx))
                        } else {
                            row.child(branch_chip(pull.head_ref.clone()))
                        }
                    })
            })
            .child(dot())
            .child(
                div()
                    .flex_none()
                    .child(format!("Updated {}", short_time(item.updated_at))),
            )
            .children(sessions.into_iter().map(|session| {
                let pane = session.id;
                div()
                    .id(SharedString::from(format!("inbox-related-{pane}")))
                    .flex_none()
                    .max_w(px(200.0))
                    .h(px(22.0))
                    .px(px(7.0))
                    .rounded(px(11.0))
                    .flex()
                    .items_center()
                    .gap(px(5.0))
                    .bg(colors().selection)
                    .text_color(colors().accent)
                    .cursor_pointer()
                    .hover(|chip| chip.opacity(0.85))
                    .tooltip(|_, cx| sidebar_tooltip("Open the agent's terminal", cx))
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.open_pane(pane, window, cx)),
                    )
                    .child(
                        svg()
                            .path("chrome-icons/terminal.svg")
                            .size(px(11.0))
                            .flex_none()
                            .text_color(colors().accent),
                    )
                    .child(
                        div().min_w(px(0.0)).truncate().child(
                            session
                                .agent_task_title
                                .clone()
                                .unwrap_or_else(|| session.title.clone()),
                        ),
                    )
            }))
            .children(item.labels.iter().take(3).map(|label| label_chip(label)))
    }

    fn inbox_detail_tabs(
        &self,
        state: Option<&ItemState>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let checks = state.and_then(|state| state.checks.data.as_ref());
        let count = |tab: DetailTab| match tab {
            DetailTab::Code => state
                .and_then(|state| state.diff.data.as_ref())
                .map(|diff| diff.files.len()),
            DetailTab::Commits => state
                .and_then(|state| state.commits.data.as_ref())
                .map(|commits| commits.total),
            _ => None,
        };
        // The counts load independently. Reserve their room up front so
        // loading a diff or a check cannot move the next click target.
        let mut available = self.center_content_width();
        if !self.compact_inbox() {
            available -= self.inbox_list_width() + PANEL_GAP;
        }
        let show_counts = available >= 440.0;
        let widths = if show_counts {
            [108., 84., 112., 84.]
        } else {
            [108., 52., 76., 84.]
        };
        div()
            .h(px(36.0))
            .flex()
            .items_center()
            .gap(px(4.0))
            .children(DetailTab::ALL.into_iter().enumerate().map(|(index, tab)| {
                let selected = self.work_inbox.detail_tab == tab;
                let label = tab.label();
                let total = count(tab).filter(|n| *n > 0);
                let hint = match total {
                    Some(n) => format!("{label} ({n}) · {}", index + 1),
                    None => format!("{label} · {}", index + 1),
                };
                crate::ui::tab_style::lifted_tab(
                    div().id(SharedString::from(format!("inbox-detail-{label}"))),
                    selected,
                    colors().terminal,
                    26.0,
                )
                .debug_selector(move || format!("inbox-detail-{label}"))
                .w(px(widths[index]))
                .flex_none()
                .justify_center()
                .gap(px(5.0))
                .text_size(px(12.5))
                .font_weight(gpui::FontWeight::MEDIUM)
                .cursor_pointer()
                .tooltip(move |_, cx| sidebar_tooltip(hint.clone(), cx))
                .on_click(cx.listener(move |this, _, _, cx| this.select_inbox_detail_tab(tab, cx)))
                .child(label)
                .when_some(total.filter(|_| show_counts), |tab, count| {
                    let short = if count > 999 {
                        "999+".to_owned()
                    } else {
                        count.to_string()
                    };
                    tab.child(count_badge(short, selected))
                })
                .when(tab == DetailTab::Checks, |tab| {
                    tab.when_some(checks.filter(|checks| !checks.is_empty()), |tab, checks| {
                        let failed = checks.iter().any(|check| check.failed());
                        let passed = checks.iter().all(|check| check.passed());
                        tab.child(checks::check_status_icon(failed, passed, 13.0))
                    })
                })
            }))
    }

    fn inbox_summary_body(
        &self,
        item: &WorkItem,
        state: Option<&ItemState>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let detail = state.and_then(|state| state.summary.data.as_ref());
        let mut content = div().flex().flex_col().gap(px(20.0));
        if let Some(error) = state.and_then(|state| state.summary.error.as_ref()) {
            content = content.child(message(error, true));
        }
        if self.work_inbox.show_item_actions
            && let Some(merge) = self.inbox_merge_box(item, state, cx)
        {
            content = content.child(merge);
        }
        let body = detail
            .map(|detail| detail.body.as_str())
            .unwrap_or(&item.body);
        content = content.child(if body.trim().is_empty() {
            div()
                .text_size(px(13.0))
                .text_color(colors().subtle)
                .child("No description.")
                .into_any_element()
        } else {
            crate::ui::markdown::markdown_prose(&format!("inbox-body-{}", item.url), body)
                .references_from(&item.url)
                .into_any_element()
        });
        if state.is_some_and(|state| state.summary.loading) {
            content = content.child(message("Refreshing conversation…", false));
        }
        if let Some(detail) = detail {
            if !detail.comments.is_empty() {
                content = content.child(
                    div()
                        .pt(px(20.0))
                        .border_t_1()
                        .border_color(colors().border_subtle)
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_size(px(13.0))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(colors().foreground)
                                .child("Comments"),
                        )
                        .child(count_badge(detail.comments.len().to_string(), false)),
                );
            }
            for comment in &detail.comments {
                content = content.child(self.inbox_comment(&item.url, comment, cx));
            }
            if detail.truncated {
                content = content.child(message(
                    "Showing recent comments. The full conversation is on GitHub.",
                    false,
                ));
            }
        }
        content
            .when(
                self.work_inbox.show_item_actions
                    || self.work_inbox.comment_editing
                    || state.is_some_and(|state| !state.draft.is_empty() || state.reply.is_some()),
                |body| body.child(self.inbox_comment_composer(state, cx)),
            )
            .into_any_element()
    }

    fn inbox_comment_composer(
        &self,
        state: Option<&ItemState>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let draft = state.map(|state| state.draft.clone()).unwrap_or_default();
        let busy = state.is_some_and(|state| state.posting);
        let editing = self.work_inbox.comment_editing;
        div()
            .pt(px(20.0))
            .border_t_1()
            .border_color(colors().border_subtle)
            .flex()
            .flex_col()
            .gap_2()
            .when_some(
                state.and_then(|state| state.reply.as_ref()),
                |form, (_, author)| {
                    form.child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .text_size(px(12.0))
                            .text_color(colors().muted)
                            .child(format!("Replying to {author}"))
                            .child(quiet_button("inbox-cancel-reply", "Cancel").on_click(
                                cx.listener(|this, _, _, cx| {
                                    if let Some(url) = this.work_inbox.selected.clone() {
                                        this.work_inbox.details.entry(url).or_default().reply =
                                            None;
                                    }
                                    cx.notify();
                                }),
                            )),
                    )
                },
            )
            // One card: the text, then a footer with the hint and the action.
            .child(
                div()
                    .rounded(px(10.0))
                    .border_1()
                    .border_color(if editing {
                        colors().accent
                    } else {
                        colors().border_subtle
                    })
                    .bg(recessed_fill())
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .id("inbox-comment-input")
                            .min_h(px(76.0))
                            .max_h(px(200.0))
                            .overflow_y_scroll()
                            .px(px(14.0))
                            .py(px(12.0))
                            .text_size(px(13.0))
                            .line_height(px(20.0))
                            .text_color(if draft.is_empty() {
                                colors().subtle
                            } else {
                                colors().foreground
                            })
                            .cursor_text()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                if !busy {
                                    this.work_inbox.comment_editing = true;
                                    this.work_inbox.search_editing = false;
                                    this.work_inbox.composer_editing = false;
                                    this.focus_handle.focus(window);
                                    cx.notify();
                                }
                            }))
                            .child(if draft.is_empty() {
                                "Write a comment…".into()
                            } else {
                                draft.clone()
                            }),
                    )
                    .child(
                        div()
                            .h(px(42.0))
                            .pl(px(14.0))
                            .pr(px(7.0))
                            .flex()
                            .items_center()
                            .gap_2()
                            .border_t_1()
                            .border_color(foreground(0.06))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .truncate()
                                    .text_size(px(11.5))
                                    .text_color(colors().subtle)
                                    .child("Markdown · ⌘↩ to post"),
                            )
                            .child(
                                header_button(
                                    "inbox-post-comment",
                                    None,
                                    if busy { "Posting…" } else { "Comment" },
                                    !draft.trim().is_empty() && !busy,
                                )
                                .on_click(
                                    cx.listener(|this, _, _, cx| this.post_inbox_comment(cx)),
                                ),
                            ),
                    ),
            )
            .when_some(
                state.and_then(|state| state.post_error.as_ref()),
                |form, error| form.child(message(error, true)),
            )
    }

    /// One comment of the timeline with its replies.
    fn inbox_comment(
        &self,
        url: &str,
        comment: &WorkComment,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let key = url.to_owned();
        let reply = comment.reply_id.clone();
        let author = comment.author.clone();
        let link = safe_link(&comment.url).then(|| comment.url.clone());
        div()
            .flex()
            .gap(px(12.0))
            .child(avatar(&comment.author, 28.0))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .rounded(px(10.0))
                    .border_1()
                    .border_color(colors().border_subtle)
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .h(px(36.0))
                            .pl(px(14.0))
                            .pr(px(6.0))
                            .flex()
                            .items_center()
                            .gap_2()
                            .bg(foreground(0.03))
                            .border_b_1()
                            .border_color(colors().border_subtle)
                            .text_size(px(12.0))
                            .text_color(colors().subtle)
                            .child(
                                div()
                                    .flex_none()
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(colors().foreground)
                                    .child(comment.author.clone()),
                            )
                            .child(div().flex_none().child(short_time(comment.at)))
                            .when(!comment.context.is_empty(), |row| {
                                row.child(
                                    div()
                                        .min_w(px(0.0))
                                        .truncate()
                                        .font_family(crate::ui::theme::MONO_FONT)
                                        .text_size(px(11.0))
                                        .child(comment.context.clone()),
                                )
                            })
                            .child(div().flex_1())
                            .when_some(reply, |row, reply| {
                                row.child(
                                    quiet_button(
                                        SharedString::from(format!("reply-{}", comment.id)),
                                        "Reply",
                                    )
                                    .h(px(22.0))
                                    .on_click(cx.listener(
                                        move |this, _, window, cx| {
                                            this.work_inbox
                                                .details
                                                .entry(key.clone())
                                                .or_default()
                                                .reply = Some((reply.clone(), author.clone()));
                                            this.work_inbox.comment_editing = true;
                                            this.work_inbox.search_editing = false;
                                            this.work_inbox.composer_editing = false;
                                            this.focus_handle.focus(window);
                                            cx.notify();
                                        },
                                    )),
                                )
                            })
                            .when_some(link, |row, link| {
                                row.child(
                                    div()
                                        .id(SharedString::from(format!(
                                            "comment-link-{}",
                                            comment.id
                                        )))
                                        .size(px(22.0))
                                        .flex_none()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .rounded(px(5.0))
                                        .cursor_pointer()
                                        .hover(|button| {
                                            button.bg(surface_tint(
                                                colors().hover,
                                                colors().background,
                                            ))
                                        })
                                        .tooltip(|_, cx| sidebar_tooltip("View on GitHub", cx))
                                        .on_click(move |_, _, cx| cx.open_url(&link))
                                        .child(
                                            svg()
                                                .path("chrome-icons/open-external.svg")
                                                .size(px(12.0))
                                                .text_color(colors().subtle),
                                        ),
                                )
                            }),
                    )
                    .child(
                        div().px(px(14.0)).py(px(12.0)).child(
                            markdown(&format!("comment-{}", comment.id), &comment.body)
                                .references_from(url),
                        ),
                    )
                    .children(comment.replies.iter().map(|reply| {
                        div()
                            .px(px(14.0))
                            .py(px(12.0))
                            .border_t_1()
                            .border_color(colors().border_subtle)
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .text_size(px(12.0))
                                    .text_color(colors().subtle)
                                    .child(avatar(&reply.author, 18.0))
                                    .child(
                                        div()
                                            .font_weight(gpui::FontWeight::MEDIUM)
                                            .text_color(colors().foreground)
                                            .child(reply.author.clone()),
                                    )
                                    .child(short_time(reply.at)),
                            )
                            .child(
                                markdown(&format!("reply-body-{}", reply.id), &reply.body)
                                    .references_from(url),
                            )
                    })),
            )
            .into_any_element()
    }

    fn inbox_agent_panel(&self, item: &WorkItem, cx: &mut Context<Self>) -> AnyElement {
        let ask = self.work_inbox.discussion_open;
        // An open right sidebar takes its width from the detail's room.
        let room =
            self.settings.window_width - self.right_sidebar_width() * self.right_sidebar_progress;
        let mut panel = div()
            .w(px(440.0))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .border_l_1()
            .border_color(colors().border_subtle)
            .bg(surface(colors().background))
            .when(room < 1200.0, |panel| panel.absolute().inset_0().w_full())
            .child(
                div()
                    .h(px(44.0))
                    .flex_none()
                    .px_3()
                    .flex()
                    .items_center()
                    .gap_2()
                    .border_b_1()
                    .border_color(colors().border_subtle)
                    .child(
                        svg()
                            .path(if ask {
                                "chrome-icons/comment.svg"
                            } else {
                                "chrome-icons/send.svg"
                            })
                            .size(px(14.0))
                            .text_color(colors().subtle),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .truncate()
                            .text_size(px(13.0))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .child(format!(
                                "{} · {}",
                                if ask { "Ask" } else { "Send to agent" },
                                item.reference
                            )),
                    )
                    .child(
                        icon_button("inbox-close-agent", "chrome-icons/close.svg", "Close panel")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.work_inbox.discussion_open = false;
                                this.work_inbox.composer_open = false;
                                this.work_inbox.composer_editing = false;
                                this.sync_terminal_surface_visibility(cx);
                                this.focus_handle.focus(window);
                                cx.notify();
                            })),
                    ),
            )
            .when_some(self.work_inbox.action_error.as_ref(), |panel, error| {
                panel.child(div().px_3().pt_2().child(message(error, true)))
            });
        if ask && let Some(pane) = self.visible_inbox_terminal() {
            return panel
                .child(
                    div()
                        .flex_1()
                        .min_h(px(0.0))
                        .child(self.terminals[&pane].clone()),
                )
                .into_any_element();
        }
        let project = self
            .work_inbox
            .target_project
            .and_then(|id| {
                self.snapshot
                    .projects
                    .iter()
                    .find(|project| project.id == id)
            })
            .map(|project| project.name.as_str())
            .unwrap_or("Choose space");
        let editing = self.work_inbox.composer_editing;
        let note = self.work_inbox.composer_note.clone();
        panel = panel.child(
            div()
                .id("inbox-agent-form")
                .flex_1()
                .min_h(px(0.0))
                .overflow_y_scroll()
                .p_4()
                .flex()
                .flex_col()
                .gap(px(14.0))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .text_size(px(11.5))
                                .text_color(colors().subtle)
                                .child(github_icon(12.0))
                                .child(format!("{} {}", item.repository, item.reference)),
                        )
                        .child(
                            div()
                                .text_size(px(13.0))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .child(item.title.clone()),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(field_label("Run in"))
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap_2()
                                .child(
                                    picker_button("inbox-choose-project", project.to_owned())
                                        .on_click(cx.listener(|this, event, _, cx| {
                                            this.open_inbox_menu(InboxMenu::Projects, event, cx)
                                        })),
                                )
                                .child(
                                    picker_button(
                                        "inbox-choose-agent",
                                        AGENTS[self.work_inbox.agent].0.to_owned(),
                                    )
                                    .on_click(cx.listener(
                                        |this, event, _, cx| {
                                            this.open_inbox_menu(InboxMenu::Agents, event, cx)
                                        },
                                    )),
                                ),
                        ),
                )
                .when(!ask, |form| {
                    form.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(field_label("Instructions"))
                            .child(
                                div()
                                    .id("inbox-composer-note")
                                    .min_h(px(140.0))
                                    .p_3()
                                    .rounded(px(8.0))
                                    .border_1()
                                    .border_color(if editing {
                                        colors().accent
                                    } else {
                                        colors().border_subtle
                                    })
                                    .bg(surface_tint(colors().elevated, colors().background))
                                    .text_size(px(13.0))
                                    .text_color(if note.is_empty() {
                                        colors().subtle
                                    } else {
                                        colors().foreground
                                    })
                                    .cursor_text()
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.work_inbox.composer_editing = true;
                                        this.work_inbox.comment_editing = false;
                                        this.work_inbox.search_editing = false;
                                        this.focus_handle.focus(window);
                                        cx.notify();
                                    }))
                                    .child(if note.is_empty() {
                                        "Optional. Line comments from Files land here.".into()
                                    } else {
                                        note
                                    }),
                            ),
                    )
                })
                .when(ask, |form| {
                    form.child(div().text_size(px(12.0)).text_color(colors().subtle).child(
                        concat!(
                            "Opens a conversation with the agent about this task. ",
                            "It reads GitHub and does not change your files.",
                        ),
                    ))
                })
                .child(
                    div().flex().justify_end().child(
                        header_button(
                            "inbox-confirm-send",
                            Some(if ask {
                                "chrome-icons/comment.svg"
                            } else {
                                "chrome-icons/send.svg"
                            }),
                            if ask {
                                "Open conversation"
                            } else {
                                "Send · ⌘↩"
                            },
                            true,
                        )
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                if ask {
                                    this.open_inbox_discussion(window, cx);
                                } else {
                                    this.start_work_item(window, cx);
                                }
                            },
                        )),
                    ),
                ),
        );
        panel.into_any_element()
    }
}

pub(super) fn avatar(name: &str, size: f32) -> gpui::Div {
    div()
        .size(px(size))
        .flex_none()
        .rounded_full()
        .bg(surface_tint(colors().selection, colors().background))
        .border_1()
        .border_color(foreground(0.08))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px((size * 0.42).round()))
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(colors().foreground)
        .child(
            name.chars()
                .next()
                .unwrap_or('?')
                .to_uppercase()
                .to_string(),
        )
}

fn person(name: &str) -> gpui::Div {
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(5.0))
        .child(avatar(name, 16.0))
        .child(name.to_owned())
}

/// A branch the pull request merges into, set like the head branch beside it.
fn branch_chip(name: String) -> impl IntoElement {
    div()
        .flex_none()
        .max_w(px(200.0))
        .h(px(22.0))
        .px(px(7.0))
        .rounded(px(6.0))
        .flex()
        .items_center()
        .bg(foreground(0.05))
        .child(
            div()
                .min_w(px(0.0))
                .truncate()
                .font_family(crate::ui::theme::MONO_FONT)
                .text_size(px(11.5))
                .text_color(colors().muted)
                .child(name),
        )
}

fn field_label(label: &'static str) -> impl IntoElement {
    div()
        .text_size(px(11.0))
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(colors().muted)
        .child(label)
}

fn picker_button(id: &'static str, label: String) -> gpui::Stateful<gpui::Div> {
    header_button(id, None, label, false).child(
        svg()
            .path("chrome-icons/chevron-down.svg")
            .size(px(12.0))
            .text_color(colors().subtle),
    )
}

/// The one button style of the detail: filled for the main action, outlined
/// for the rest.
pub(super) fn header_button(
    id: impl Into<SharedString>,
    icon: Option<&'static str>,
    label: impl Into<SharedString>,
    primary: bool,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id.into())
        .h(px(28.0))
        .px(px(10.0))
        .flex_none()
        .flex()
        .items_center()
        .gap(px(6.0))
        .rounded(px(crate::ui::tab_style::TAB_RADIUS))
        .cursor_pointer()
        .text_size(px(12.0))
        .font_weight(gpui::FontWeight::MEDIUM)
        .when(primary, |button| {
            button
                .bg(colors().accent)
                .text_color(colors().background)
                .hover(|button| button.opacity(0.9))
        })
        .when(!primary, |button| {
            button
                .border_1()
                .border_color(colors().border_subtle)
                .text_color(colors().muted)
                .hover(|button| button.bg(card_hover()).text_color(colors().foreground))
        })
        .when_some(icon, |button, icon| {
            button.child(
                svg()
                    .path(icon)
                    .size(px(13.0))
                    .flex_none()
                    .text_color(if primary {
                        colors().background
                    } else {
                        colors().subtle
                    }),
            )
        })
        .child(label.into())
}
