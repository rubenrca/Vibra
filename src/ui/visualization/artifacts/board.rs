//! The workspace owns the camera and frame positions. A board surface
//! lives only while the board is visible. The interactive preview is
//! a separate player, so clicks and drags cannot reach the design. The
//! board's own picker can pass a numeric variant choice across that boundary.
use super::*;
use gpui::WeakEntity;
use serde::Deserialize;
use serde_json::Value;
use visualize::BoardFrame;

#[derive(Default)]
pub(super) struct Board {
    layout: Value,
    generation: u64,
}

impl Board {
    pub(super) fn reload(&mut self) {
        self.generation = self.generation.wrapping_add(1);
    }
}

#[derive(Deserialize)]
struct Interaction {
    layout: Value,
    selected: u64,
    open: bool,
    variant: Option<Variant>,
}

#[derive(Deserialize)]
struct Variant {
    group: usize,
    index: u8,
}

impl Variant {
    // Only update the requested carousel. The preview resolves these indices
    // to its own labels and active controls, preserving private widget data.
    fn apply(&self, saved: &str) -> Option<String> {
        let mut state: Value = serde_json::from_str(saved).unwrap_or_default();
        if !state.is_object() {
            state = Value::Object(Default::default());
        }
        let design = &mut state["vibraDesign"];
        if !design.is_object() {
            *design = Value::Object(Default::default());
        }
        let mut picks = design["boardVariants"].take();
        if !picks.is_array() {
            picks = Value::Array(Vec::new());
        }
        let values = picks.as_array_mut()?;
        values.truncate(8);
        if values.len() <= self.group {
            values.resize(self.group + 1, Value::Null);
        }
        values[self.group] = self.index.into();
        design["boardVariants"] = picks;
        let updated = state.to_string();
        (updated.len() <= 16 * 1024).then_some(updated)
    }
}

struct Display {
    surface: Option<Surface>,
    failed: bool,
    _updates: Task<()>,
}

impl ArtifactCanvas {
    pub(super) fn add_image(&mut self, cx: &mut Context<Self>) {
        let choice = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Add reference".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(mut paths))) = choice.await else {
                return;
            };
            let Some(path) = paths.pop() else { return };
            let result = cx
                .background_spawn(async move {
                    let bytes = crate::infrastructure::images::dropped_bytes(&path)?;
                    let fragment = visualize::image_fragment(&bytes)?;
                    let name = path.file_stem()?.to_str();
                    let visual = Visual::embedded("vibra-artifact", name, &fragment)?;
                    let doc = visualize::load(visual.source.clone(), None)?;
                    Some((
                        ArtifactTarget {
                            visual,
                            thread: None,
                        },
                        doc,
                    ))
                })
                .await;
            let _ = this.update(cx, |canvas, cx| {
                let Some((target, doc)) = result else {
                    canvas.announce(
                        Notice::Message("Choose a PNG, JPEG or WebP image up to 32 MiB."),
                        cx,
                    );
                    return;
                };
                canvas.add_snapshot(target, doc, String::new(), cx);
            });
        })
        .detach();
    }

    /// Keep a reviewed version alongside the agent's evolving frame. A
    /// duplicate always references the loaded content, even for file input.
    pub(super) fn duplicate(&mut self, cx: &mut Context<Self>) {
        let Some(selected) = self.history.selected() else {
            return;
        };
        let doc = selected.document.clone();
        let mut visual = selected.target.visual.clone();
        visual.title = format!("{} · v{}", visual.title, selected.number);
        visual.canvas = true;
        if !visual.source.embedded() {
            visual.source = Source::Inline(doc.fragment.clone());
        }
        let state = self
            .memory
            .get(&format!("artifact-{}-{}", cx.entity_id(), selected.number));
        self.add_snapshot(
            ArtifactTarget {
                visual,
                thread: None,
            },
            doc,
            state,
            cx,
        );
    }

    // Local references and copies must not redirect the file watch or
    // replace a revision that the agent is currently editing.
    fn add_snapshot(
        &mut self,
        mut target: ArtifactTarget,
        doc: Arc<Document>,
        state: String,
        cx: &mut Context<Self>,
    ) {
        let name = target.visual.title.clone();
        for i in 2.. {
            if !self
                .history
                .iter()
                .any(|r| r.target.visual.title == target.visual.title)
            {
                break;
            }
            target.visual.title = format!("{name} ({i})");
        }
        self.history.publish(target, doc);
        let last = self.history.latest().unwrap().number;
        self.history.select(last);
        if !state.is_empty() {
            self.memory
                .save(&format!("artifact-{}-{last}", cx.entity_id()), state);
        }
        self.board.layout["auto"] = true.into();
        self.history_open = false;
        self.change_mode(Mode::Board, cx);
    }

    fn interact(&mut self, event: Interaction, cx: &mut Context<Self>) {
        if self.mode != Mode::Board
            || !event.layout.is_object()
            || event
                .variant
                .as_ref()
                .is_some_and(|v| v.group >= 8 || v.index >= 64)
            || !self
                .history
                .frames()
                .iter()
                .any(|r| r.number == event.selected)
        {
            return;
        }
        self.board.layout = event.layout;
        if self
            .history
            .selected()
            .is_none_or(|r| r.number != event.selected)
        {
            self.select_version(event.selected, cx);
        }
        if let Some(variant) = event.variant {
            let key = format!("artifact-{}-{}", cx.entity_id(), event.selected);
            if let Some(saved) = variant.apply(&self.memory.get(&key)) {
                self.memory.save(&key, saved);
                self.presentation.discard_preview(&key, cx);
            } else {
                self.announce(
                    Notice::Message("The saved state is too large to remember this variant."),
                    cx,
                );
            }
        }
        if event.open {
            self.change_mode(Mode::Preview, cx);
        }
    }

    pub(super) fn render_board(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let theme = palette();
        let owner = cx.weak_entity();
        let id = cx.entity_id();
        let frames = self.history.frames();
        let selected = self
            .history
            .selected()
            .expect("board has a selection")
            .frame;
        // Moving the camera or selecting a frame must not reconstruct the
        // board. A new revision, theme, or explicit reload invalidates it.
        let versions: Vec<_> = frames.iter().map(|r| r.number).collect();
        let key = SharedString::from(format!(
            "board-{id}-{}-{theme:?}-{versions:?}",
            self.board.generation
        ));
        let display = window.use_keyed_state(key, cx, |_, cx| {
            let items = frames
                .into_iter()
                .map(|r| BoardFrame {
                    id: r.frame,
                    version: r.number,
                    title: r.target.visual.title.clone(),
                    document: r.document.clone(),
                    state: self.memory.get(&format!("artifact-{id}-{}", r.number)),
                })
                .collect();
            Display::new(owner, theme, items, selected, self.board.layout.clone(), cx)
        });
        let failed = display.read(cx).failed;
        let ready = display.read(cx).surface.is_some();
        let owner = cx.weak_entity();
        div()
            .debug_selector(|| "artifact-board-surface".into())
            .relative()
            .size_full()
            .min_w(px(0.))
            .min_h(px(0.))
            .flex()
            .items_center()
            .justify_center()
            .when(failed, |d| {
                d.child(
                    action("board-retry".into(), "Reload board").on_click(move |_, _, cx| {
                        let _ = owner.update(cx, |canvas, cx| {
                            canvas.board.reload();
                            cx.notify();
                        });
                    }),
                )
            })
            .when(!failed && !ready, |d| d.child("Preparing board…"))
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, cx| {
                        let Some(surface) = display.read(cx).surface.as_ref() else {
                            return;
                        };
                        let clip = bounds.intersect(&window.content_mask().bounds);
                        if clip.size.width <= px(0.)
                            || clip.size.height <= px(0.)
                            || cx.has_active_drag()
                            || window
                                .root::<WorkspaceView>()
                                .flatten()
                                .is_some_and(|root| root.read(cx).visual_covered(window, cx))
                        {
                            surface.hide();
                        } else {
                            surface.place(window, bounds, clip, 8.);
                        }
                    },
                )
                .absolute()
                .inset_0(),
            )
    }
}

impl Display {
    fn new(
        owner: WeakEntity<ArtifactCanvas>,
        theme: Theme,
        items: Vec<BoardFrame>,
        selected: u64,
        layout: Value,
        cx: &mut Context<Self>,
    ) -> Self {
        let updates = cx.spawn(async move |this, cx| {
            if cfg!(test) {
                return;
            }
            let html = cx
                .background_spawn(
                    async move { Document::board_html(theme, items, selected, layout) },
                )
                .await;
            let (send, receive) = async_channel::bounded(16);
            if this
                .update(cx, |display, cx| {
                    display.surface = Surface::new(&html, send, false);
                    display.failed = display.surface.is_none();
                    cx.notify();
                })
                .is_err()
            {
                return;
            }
            while let Ok(signal) = receive.recv().await {
                if signal.terminated {
                    let _ = this.update(cx, |display, cx| {
                        display.surface = None;
                        display.failed = true;
                        cx.notify();
                    });
                    break;
                }
                if owner
                    .update(cx, |canvas, cx| {
                        if signal.pointer_down {
                            canvas.presentation.select_pane(cx)
                        }
                        if let Some(state) = signal.state
                            && let Ok(event) = serde_json::from_str::<Interaction>(&state)
                        {
                            canvas.interact(event, cx);
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        });
        Self {
            surface: None,
            failed: false,
            _updates: updates,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn board_picks_preserve_other_carousels_and_private_widget_data() {
        let initial = json!({
            "privateContent": {"project": 3},
            "modelContent": {"title":"Working copy"},
            "vibraDesign": {"variants":["Index"],"groups":[{"fields":[{"value":12}]}]}
        });
        let saved = Variant { group: 2, index: 1 }
            .apply(&initial.to_string())
            .unwrap();
        let saved = Variant { group: 0, index: 2 }.apply(&saved).unwrap();
        let mut state: Value = serde_json::from_str(&saved).unwrap();
        assert_eq!(
            state["vibraDesign"]
                .as_object_mut()
                .unwrap()
                .remove("boardVariants"),
            Some(json!([2, null, 1]))
        );
        assert_eq!(state, initial);
        let large = json!({"privateContent":"x".repeat(16 * 1024 - 32)}).to_string();
        assert!(Variant { group: 0, index: 1 }.apply(&large).is_none());
    }

    #[gpui::test]
    fn a_board_pick_only_replaces_the_matching_preview_and_survives_opening_it(
        cx: &mut gpui::TestAppContext,
    ) {
        let mut target = super::super::tests::target("<p>Designs</p>");
        target.visual.canvas = true;
        let board = cx.new(|cx| {
            ArtifactCanvas::new(
                target.clone(),
                Memory::default(),
                None,
                Default::default(),
                Delivery::Agent,
                cx,
            )
        });
        cx.run_until_parked();
        board.update(cx, |canvas, cx| {
            let id = format!("artifact-{}-1", cx.entity_id());
            let view = Visualization {
                id: id.clone(),
                owner: Uuid::nil(),
                visual: target.visual.clone(),
                thread: None,
                memory: canvas.memory.clone(),
                scroll: None,
                snapshot: None,
                corner_radius: 0.,
                presentation: Some(canvas.presentation.clone()),
                insert: None,
                open: None,
            };
            let first = canvas.presentation.player(&view, cx);
            let pick = |selected, group, index| {
                serde_json::from_value(json!({
                    "layout": {"z":0.75},
                    "selected": selected,
                    "open": false,
                    "variant": {"group":group,"index":index},
                }))
                .unwrap()
            };
            for invalid in [pick(4, 0, 2), pick(1, 8, 0), pick(1, 0, 64)] {
                canvas.interact(invalid, cx);
            }
            assert!(canvas.memory.get(&id).is_empty());
            assert_eq!(
                canvas.presentation.player(&view, cx).entity_id(),
                first.entity_id()
            );
            canvas.interact(pick(1, 0, 2), cx);
            assert!(canvas.mode == Mode::Board);
            assert_eq!(canvas.board.layout["z"], 0.75);
            let opening = serde_json::from_value(json!({
                "layout":{"z":0.75},"selected":1,"open":true,
            }))
            .unwrap();
            canvas.interact(opening, cx);
            assert!(canvas.mode == Mode::Preview);
            let next = canvas.presentation.player(&view, cx);
            assert_ne!(first.entity_id(), next.entity_id());
            let saved = next.read(cx).memory.get(&id);
            let state = serde_json::from_str::<Value>(&saved).unwrap();
            assert_eq!(state["vibraDesign"]["boardVariants"], json!([2]));
            canvas.interact(pick(1, 0, 0), cx);
            assert_eq!(canvas.memory.get(&id), saved);
        });
    }

    #[gpui::test]
    fn bursts_keep_each_frame_and_only_a_current_board_event_can_open_preview(
        cx: &mut gpui::TestAppContext,
    ) {
        let target = |name: &str, html: &str| {
            let mut target = super::super::tests::target(html);
            target.visual.canvas = true;
            target.visual.title = name.into();
            target
        };
        let board = cx.new(|cx| {
            ArtifactCanvas::new(
                target("Colors", "Blue"),
                Memory::default(),
                None,
                Default::default(),
                Delivery::Agent,
                cx,
            )
        });
        board.update(cx, |canvas, cx| {
            canvas.publish(target("Page", "Home"), Delivery::Agent, cx);
            canvas.publish(target("Colors", "Green"), Delivery::Agent, cx);
        });
        cx.run_until_parked();
        board.update(cx, |canvas, cx| {
            assert!(canvas.mode == Mode::Board);
            assert_eq!(canvas.history.iter().len(), 3);
            assert_eq!(canvas.history.frames().len(), 2);
            let action = |selected, open| Interaction {
                layout: json!({"z":0.4}),
                selected,
                open,
                variant: None,
            };
            canvas.interact(action(1, true), cx);
            assert!(canvas.mode == Mode::Board);
            assert!(canvas.board.layout.is_null());
            canvas.interact(action(2, false), cx);
            assert_eq!(canvas.board.layout["z"], 0.4);
            assert_eq!(
                canvas.history.selected().unwrap().target.visual.title,
                "Page"
            );
            canvas.interact(action(2, true), cx);
            assert!(canvas.mode == Mode::Preview);
            canvas.interact(action(3, true), cx);
            assert_eq!(canvas.history.selected().unwrap().number, 2);
            canvas.duplicate(cx);
            assert!(canvas.mode == Mode::Board);
            assert_eq!(canvas.history.frames().len(), 3);
            assert_eq!(
                canvas.history.selected().unwrap().target.visual.title,
                "Page · v2"
            );
            assert_eq!(canvas.target.visual.title, "Colors");
            canvas.publish(target("Page", "Edited"), Delivery::Agent, cx);
        });
        cx.run_until_parked();
        board.update(cx, |canvas, _| {
            let docs: Vec<_> = canvas
                .history
                .frames()
                .iter()
                .map(|r| r.document.fragment.as_ref())
                .collect();
            assert_eq!(docs, ["Green", "Edited", "Home"]);
        });
    }
}
