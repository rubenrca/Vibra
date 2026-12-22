//! Shared WebKit host for chat cards and the artifact canvas.
//! Native surfaces yield to GPUI overlays. A live artifact keeps its current
//! preview while switching tabs. Inline cards release WebKit when hidden.
mod artifacts;
pub(in crate::ui) use artifacts::ArtifactCanvas;
mod detached;
mod session;
pub(crate) use session::ArtifactSession;

#[cfg(test)]
pub(crate) fn artifact_window(cx: &gpui::TestAppContext) -> gpui::VisualTestContext {
    let mut windows = cx
        .windows()
        .into_iter()
        .filter(|h| h.downcast::<detached::ArtifactWindow>().is_some());
    let window = windows.next().expect("expected a standalone artifact");
    assert!(
        windows.next().is_none(),
        "unexpected duplicate artifact window"
    );
    gpui::VisualTestContext::from_window(window, cx)
}

use std::{cell::RefCell, collections::VecDeque, rc::Rc, sync::Arc};

use gpui::{
    App, Bounds, Context, Div, Entity, Pixels, RenderOnce, SharedString, Stateful, Task, Window,
    canvas, div, prelude::*, px, svg,
};
use uuid::Uuid;

use crate::{
    domain::chat::visualize::{Source, Visual},
    infrastructure::chat::visualize::{self, Document, FollowUp, Signal, Surface, Theme},
    ui::{
        theme::{CONTROL_RADIUS, MONO_FONT, PANEL_RADIUS, colors, frame_hover},
        workspace_view::{ChatScroll, WorkspaceView, icon_button, sidebar_tooltip},
    },
};

// Retain a small amount of local UI state across tab switches. Neither
// privateContent nor modelContent is injected into conversations.
#[derive(Default, Clone)]
pub(crate) struct Memory {
    states: Rc<RefCell<VecDeque<(String, String)>>>,
    #[cfg(test)]
    player: Rc<RefCell<Option<gpui::WeakEntity<Player>>>>,
}

impl Memory {
    #[cfg(test)]
    pub(crate) fn player_id(&self) -> gpui::EntityId {
        self.player
            .borrow()
            .as_ref()
            .unwrap()
            .upgrade()
            .unwrap()
            .entity_id()
    }

    #[cfg(test)]
    pub(crate) fn simulate_pointer_down(&self, cx: &mut App) {
        let player = self.player.borrow().as_ref().unwrap().upgrade().unwrap();
        player.update(cx, |player, cx| {
            player.signal(
                Signal {
                    pointer_down: true,
                    ..Default::default()
                },
                cx,
            );
        });
    }

    #[cfg(test)]
    pub(crate) fn simulate_follow_up(&self, prompt: &str, cx: &mut App) -> String {
        let player = self.player.borrow().as_ref().unwrap().upgrade().unwrap();
        player.update(cx, |player, cx| {
            player.signal(
                Signal {
                    follow_up: Some(FollowUp {
                        prompt: prompt.into(),
                        title: None,
                    }),
                    ..Default::default()
                },
                cx,
            );
            player.id.clone()
        })
    }

    #[cfg(test)]
    pub(crate) fn simulate_suspend(&self, cx: &mut App) {
        let player = self.player.borrow().as_ref().unwrap().upgrade().unwrap();
        player.update(cx, |player, cx| {
            player.suspend();
            cx.notify();
        });
    }

    fn save(&self, id: &str, json: String) {
        let mut states = self.states.borrow_mut();
        states.retain(|(key, _)| key != id);
        states.push_front((id.to_owned(), json));
        states.truncate(16);
    }

    fn get(&self, id: &str) -> String {
        self.states
            .borrow()
            .iter()
            .find(|(key, _)| key == id)
            .map(|(_, value)| value.clone())
            .unwrap_or_default()
    }
}

type WindowAction = Rc<dyn Fn(&mut Window, &mut App)>;
pub(super) type InsertDraft = Rc<dyn Fn(&str, &mut Window, &mut App) -> bool>;

#[derive(IntoElement)]
pub(crate) struct Visualization {
    id: String,
    visual: Visual,
    thread: Option<Uuid>,
    memory: Memory,
    scroll: Option<ChatScroll>,
    snapshot: Option<Arc<Document>>,
    corner_radius: f32,
    presentation: Option<Rc<detached::Presentation>>,
    insert: Option<InsertDraft>,
    open: Option<WindowAction>,
}

impl Visualization {
    pub(crate) fn chat(
        id: String,
        visual: Visual,
        thread: Option<Uuid>,
        memory: Memory,
        scroll: ChatScroll,
        insert: InsertDraft,
        open: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            id,
            visual,
            thread,
            memory,
            scroll: Some(scroll),
            snapshot: None,
            corner_radius: 0.,
            presentation: None,
            insert: Some(insert),
            open: Some(Rc::new(open)),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Status {
    Idle,
    Loading,
    Ready,
    Missing,
    Failed,
}

struct Player {
    id: String,
    presentation: Option<std::rc::Weak<detached::Presentation>>,
    lease: Option<gpui::EntityId>,
    source: Source,
    thread: Option<Uuid>,
    scroll: Option<ChatScroll>,
    memory: Memory,
    status: Status,
    height: f32,
    show_source: bool,
    allow_libraries: bool,
    content_error: bool,
    follow_up: Option<FollowUp>,
    theme: Theme,
    document: Option<Arc<Document>>,
    surface: Option<Surface>,
    task: Option<Task<()>>,
}

fn palette() -> Theme {
    let colors = colors();
    Theme {
        dark: colors.is_dark(),
        background: u32::from(colors.terminal) >> 8,
        foreground: u32::from(colors.foreground) >> 8,
        accent: u32::from(colors.accent) >> 8,
    }
}

impl Player {
    fn new(view: &Visualization) -> Self {
        Self {
            id: view.id.clone(),
            presentation: view.presentation.as_ref().map(Rc::downgrade),
            lease: None,
            source: view.visual.source.clone(),
            thread: view.thread,
            memory: view.memory.clone(),
            scroll: view.scroll.clone(),
            status: Status::Idle,
            height: 280.,
            show_source: false,
            allow_libraries: false,
            content_error: false,
            follow_up: None,
            theme: palette(),
            document: view.snapshot.clone(),
            surface: None,
            task: None,
        }
    }

    // A theme or viewport change only stops the renderer. Keep a pending
    // question until it is used, dismissed, or its document is replaced.
    fn suspend(&mut self) {
        self.surface = None;
        self.task = None;
        self.status = Status::Idle;
        self.content_error = false;
    }

    fn follow_latest(&self) {
        if let Some(scroll) = &self.scroll {
            scroll.follow_latest();
        }
    }

    fn signal(&mut self, signal: Signal, cx: &mut Context<Self>) {
        if signal.pointer_down
            && self.lease.is_some()
            && let Some(presentation) = self.presentation.as_ref().and_then(std::rc::Weak::upgrade)
        {
            presentation.select_pane(cx);
        }
        if let Some(request) = signal.follow_up
            && self.follow_up.is_none()
        {
            self.follow_up = Some(request);
            cx.notify();
        }
        if let Some(json) = signal.state {
            self.memory.save(&self.id, json);
        }
        let height = signal.height.clamp(72., 560.);
        if self.scroll.is_some() && signal.height > 0. && self.height != height {
            self.follow_latest();
            self.height = height;
            cx.notify();
        }
        if signal.content_error && !self.content_error {
            self.content_error = true;
            cx.notify();
        }
        if signal.terminated {
            self.surface = None;
            self.status = Status::Failed;
            cx.notify();
        }
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        self.status = Status::Loading;
        let theme = self.theme;
        let allow = self.allow_libraries;
        let canvas = self.scroll.is_none();
        let thread = self.thread;
        let saved = self.memory.get(&self.id);
        let previous = self.document.clone();
        let source = self.source.clone();
        self.task = Some(cx.spawn(async move |this, cx| {
            let loaded = cx
                .background_spawn(async move {
                    let document = previous.or_else(|| visualize::load(source, thread))?;
                    let html = if canvas {
                        document.canvas_html(theme, allow, &saved)
                    } else {
                        document.html(theme, allow, &saved)
                    };
                    Some((document, html))
                })
                .await;
            let (sender, receiver) = async_channel::bounded(16);
            let started = this.update(cx, |player, cx| {
                cx.notify();
                let Some((document, html)) = loaded else {
                    player.follow_latest();
                    player.status = Status::Missing;
                    return false;
                };
                player.document = Some(document);
                if !cfg!(test) {
                    player.surface = Surface::new(&html, sender, player.scroll.is_some());
                    if player.surface.is_none() {
                        player.status = Status::Failed;
                        return false;
                    }
                }
                player.status = Status::Ready;
                true
            });
            if !matches!(started, Ok(true)) {
                return;
            }
            while let Ok(signal) = receiver.recv().await {
                if this
                    .update(cx, |player, cx| player.signal(signal, cx))
                    .is_err()
                {
                    break;
                }
            }
        }));
    }

    fn place(
        &mut self,
        full: Bounds<Pixels>,
        radius: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let clip = full.intersect(&window.content_mask().bounds);
        if clip.size.width <= px(0.) || clip.size.height <= px(0.) {
            if matches!(self.status, Status::Ready | Status::Loading) {
                self.suspend();
            }
            return;
        }
        let covered = cx.has_active_drag()
            || window
                .root::<WorkspaceView>()
                .flatten()
                .is_some_and(|root| root.read(cx).visual_covered(window, cx));
        if covered {
            if let Some(surface) = &self.surface {
                surface.hide();
            }
            return;
        }
        let current = palette();
        if self.theme != current {
            self.theme = current;
            self.suspend();
        }
        if self.status == Status::Idle {
            self.start(cx);
        }
        if let Some(surface) = &self.surface {
            surface.place(window, full, clip, radius);
        }
    }
}

fn action(id: String, label: impl Into<SharedString>) -> Stateful<Div> {
    div()
        .id(SharedString::from(id.clone()))
        .debug_selector(move || id)
        .h(px(24.))
        .px(px(6.))
        .flex_none()
        .flex()
        .items_center()
        .cursor_pointer()
        .text_size(px(11.5))
        .line_height(px(16.))
        .rounded(px(CONTROL_RADIUS))
        .hover(|button| button.bg(frame_hover()).text_color(colors().foreground))
        .child(label.into())
}

fn tool(id: String, label: &'static str, path: &'static str) -> Stateful<Div> {
    icon_button(id.clone(), path, 24., true)
        .debug_selector(move || id)
        .cursor_pointer()
        .hover(|s| s.bg(frame_hover()))
        .tooltip(move |_, cx| sidebar_tooltip(label, cx))
}

fn toolbar(view: &Visualization, player: &Entity<Player>, cx: &App) -> Div {
    let status = player.read(cx).status;
    let source = player.read(cx).show_source;
    let id = &view.id;
    let mut bar = div()
        .w_full()
        .flex_none()
        .h(px(36.))
        .px(px(7.))
        .pl(px(11.))
        .flex()
        .items_center()
        .gap(px(3.))
        .border_b_1()
        .border_color(colors().border_subtle)
        .bg(colors().panel)
        .text_size(px(12.))
        .line_height(px(16.))
        .child(
            svg()
                .path("chrome-icons/sparkles.svg")
                .size(px(13.))
                .flex_none(),
        )
        .child(
            div()
                .min_w(px(0.))
                .flex_1()
                .pl(px(4.))
                .truncate()
                .child(view.visual.title.clone()),
        );
    if let Some(doc) = &player.read(cx).document {
        if source {
            let doc = doc.clone();
            bar = bar.child(
                tool(format!("{id}-copy"), "Copy HTML", "chrome-icons/copy.svg").on_click(
                    move |_, _, cx| {
                        cx.stop_propagation();
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                            doc.fragment.to_string(),
                        ));
                    },
                ),
            );
        }
        let target = player.clone();
        bar = bar.child(
            action(
                format!("{id}-source"),
                if source { "Preview" } else { "Source" },
            )
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                target.update(cx, |player, cx| {
                    player.show_source = !player.show_source;
                    if player.show_source {
                        player.suspend();
                    }
                    cx.notify();
                });
            }),
        );
    }
    if !source {
        let target = player.clone();
        bar = bar.child(
            tool(
                format!("{id}-reload"),
                "Reload visualization",
                "chrome-icons/refresh.svg",
            )
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                target.update(cx, |player, cx| {
                    player.suspend();
                    player.document = None;
                    player.follow_up = None;
                    player.allow_libraries = false;
                    cx.notify();
                });
            }),
        );
        if status == Status::Ready {
            let target = player.clone();
            let wide = view.visual.wide;
            bar = bar.child(
                tool(
                    format!("{id}-expand"),
                    "Expand visualization",
                    "chrome-icons/maximize.svg",
                )
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    if let Some(surface) = &target.read(cx).surface {
                        surface.expand(wide);
                    }
                }),
            );
        }
    }
    if let Some(open) = view.open.clone() {
        bar = bar.child(
            tool(
                format!("{id}-canvas"),
                "Open in canvas",
                "chrome-icons/artifact.svg",
            )
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                open(window, cx);
            }),
        );
    }
    bar
}

/// A document can suggest text. Only a click on a native control may
/// copy that exact text or append it to the original chat's unsent draft.
fn review(view: &Visualization, player: &Entity<Player>, request: &FollowUp) -> Div {
    let id = &view.id;
    let accept = player.clone();
    let cancel = player.clone();
    let insert = view.insert.clone();
    let prompt = request.prompt.clone();
    div()
        .w_full()
        .flex_none()
        .flex()
        .flex_col()
        .px(px(10.))
        .py(px(7.))
        .gap(px(4.))
        .border_b_1()
        .border_color(colors().border_subtle)
        .bg(colors().panel)
        .child(
            div().truncate().child(
                request
                    .title
                    .clone()
                    .unwrap_or_else(|| "Suggested follow-up".into()),
            ),
        )
        .child(
            div()
                .id(SharedString::from(format!("{id}-question")))
                .max_h(px(86.))
                .overflow_y_scroll()
                .text_color(colors().foreground)
                .child(prompt.clone()),
        )
        .child(
            div()
                .flex()
                .justify_end()
                .gap(px(4.))
                .child(
                    action(format!("{id}-dismiss"), "Dismiss").on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        cancel.update(cx, |p, cx| {
                            p.follow_up = None;
                            cx.notify();
                        });
                    }),
                )
                .child(
                    action(
                        format!("{id}-use"),
                        if insert.is_some() {
                            "Add to draft"
                        } else {
                            "Copy prompt"
                        },
                    )
                    .text_color(colors().accent)
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        if let Some(insert) = &insert {
                            if !insert(&prompt, window, cx) {
                                return;
                            }
                        } else {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(prompt.clone()));
                        }
                        accept.update(cx, |p, cx| {
                            p.follow_up = None;
                            cx.notify();
                        });
                    }),
                ),
        )
}

impl RenderOnce for Visualization {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let key = SharedString::from(self.id.clone());
        let player = if let Some(presentation) = &self.presentation {
            // The session owns the active document. Each visible location
            // leases its native surface until it leaves the GPUI element tree.
            window
                .use_keyed_state(key, cx, |_, cx| {
                    let player = presentation.player(&self, cx);
                    let lease = cx.entity_id();
                    player.update(cx, |p, _| p.lease = Some(lease));
                    cx.on_release(move |player: &mut Entity<Player>, cx| {
                        player.update(cx, |p, _| {
                            // An old location can be released after a move.
                            if p.lease == Some(lease) {
                                p.lease = None;
                                if let Some(surface) = &p.surface {
                                    surface.hide();
                                }
                            }
                        });
                    })
                    .detach();
                    cx.observe(&player, |_, _, cx| cx.notify()).detach();
                    player
                })
                .read(cx)
                .clone()
        } else {
            window.use_keyed_state(key, cx, |_, _| Player::new(&self))
        };
        #[cfg(test)]
        self.memory.player.replace(Some(player.downgrade()));
        if player.read(cx).thread != self.thread || player.read(cx).source != self.visual.source {
            player.update(cx, |player, _| *player = Player::new(&self));
        }
        let id = &self.id;
        let selector = id.clone();
        let current = player.read(cx);
        let mut card = div()
            .debug_selector(move || selector)
            .w_full()
            .min_w(px(0.))
            .min_h(px(0.))
            .flex_none()
            .flex()
            .flex_col()
            .when(self.snapshot.is_some(), |d| {
                d.h_full().rounded(px(self.corner_radius))
            })
            .overflow_hidden()
            .when(self.snapshot.is_none(), |d| {
                d.border_1()
                    .border_color(colors().border_subtle)
                    .rounded(px(PANEL_RADIUS))
            })
            .bg(colors().terminal)
            .font_family(".SystemUIFont")
            .font_weight(gpui::FontWeight::NORMAL)
            .text_color(colors().muted)
            .text_size(px(12.))
            .line_height(px(18.))
            .when(self.snapshot.is_none(), |d| {
                d.child(toolbar(&self, &player, cx))
            })
            .when_some(current.follow_up.as_ref(), |card, request| {
                card.child(review(&self, &player, request))
            });
        let main = div()
            .relative()
            .min_h(px(0.))
            .min_w(px(0.))
            .w_full()
            .when(self.snapshot.is_some(), |d| d.flex_1())
            .when(self.snapshot.is_none(), |d| {
                d.h(px(
                    if matches!(current.status, Status::Missing | Status::Failed)
                        && !current.show_source
                    {
                        74.
                    } else {
                        current.height
                    },
                ))
            });
        if current.show_source
            && let Some(doc) = &current.document
        {
            let selector = format!("{id}-html");
            return card.child(
                main.id(SharedString::from(selector.clone()))
                    .debug_selector(move || selector)
                    .overflow_y_scroll()
                    .p(px(12.))
                    .font_family(MONO_FONT)
                    .text_size(px(11.5))
                    .line_height(px(18.))
                    .text_color(colors().foreground)
                    .child(doc.fragment.to_string()),
            );
        }
        if let Some(doc) = &current.document
            && doc.uses_libraries
            && current.status == Status::Ready
        {
            let target = player.clone();
            let online = current.allow_libraries;
            card = card.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(6.))
                    .border_b_1()
                    .border_color(colors().border_subtle)
                    .py(px(4.))
                    .px(px(10.))
                    .text_size(px(11.5))
                    .child(div().flex_1().min_w(px(0.)).child(if online {
                        "External libraries enabled for this preview."
                    } else {
                        "This preview uses external libraries."
                    }))
                    .child(
                        action(
                            format!("{id}-libraries"),
                            if online {
                                "Go offline"
                            } else {
                                "Allow libraries"
                            },
                        )
                        .text_color(colors().accent)
                        .tooltip(|_, cx| {
                            sidebar_tooltip(
                                "Allow scripts, fonts and styles from supported Visualize CDNs",
                                cx,
                            )
                        })
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            target.update(cx, |player, cx| {
                                player.suspend();
                                player.allow_libraries = !online;
                                cx.notify();
                            });
                        }),
                    ),
            );
        }
        if current.content_error
            && (current.allow_libraries
                || !current
                    .document
                    .as_ref()
                    .is_some_and(|doc| doc.uses_libraries))
        {
            card = card.child(
                div()
                    .px(px(12.))
                    .py(px(5.))
                    .text_color(colors().warning)
                    .child(if self.snapshot.is_some() {
                        "Part of this artifact could not load."
                    } else {
                        "Part of this visualization could not load."
                    }),
            );
        }
        let message = match current.status {
            Status::Ready => None,
            Status::Idle | Status::Loading if self.snapshot.is_some() => Some("Loading preview…"),
            Status::Idle | Status::Loading => Some("Loading visualization…"),
            Status::Missing if matches!(current.source, Source::Selected(_)) => {
                Some("Could not read this file. Choose an original .html fragment under 1 MB.")
            }
            Status::Missing => Some("This visualization is unavailable for this conversation."),
            Status::Failed => Some("The preview stopped. Reload it to try again."),
        };
        card.child(
            main.flex()
                .items_center()
                .justify_center()
                .when_some(message, |d, text| d.child(div().px(px(12.)).child(text)))
                .child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, _, window, cx| {
                            player.update(cx, |player, cx| {
                                player.place(bounds, self.corner_radius, window, cx)
                            });
                        },
                    )
                    .absolute()
                    .inset_0(),
                ),
        )
    }
}
