//! One document per agent session, shared by its window and workspace pane.
use super::{
    InsertDraft, Memory, artifacts::ArtifactCanvas, detached::Presentation,
    visualize::ArtifactTarget,
};
use gpui::{App, Context, Entity, Window, prelude::*};
use std::rc::Rc;
use uuid::Uuid;

/// Only an immutable inline card can hand off its local interaction state.
/// A file may have been replaced since the user last saw it.
pub(crate) enum Delivery {
    Agent,
    Open,
    Inline(String),
}

impl Delivery {
    pub(super) fn manual(&self) -> bool {
        !matches!(self, Self::Agent)
    }

    pub(super) fn state(self) -> Option<String> {
        match self {
            Self::Inline(json) if !json.is_empty() => Some(json),
            _ => None,
        }
    }
}

#[derive(Default)]
pub(crate) struct ArtifactSession {
    canvas: Option<Entity<ArtifactCanvas>>,
    presentation: Rc<Presentation>,
    pub(crate) memory: Memory,
}

impl ArtifactSession {
    pub(crate) fn open(&self) -> bool {
        self.canvas.is_some() && self.presentation.visible()
    }

    pub(crate) fn mount<T: 'static>(&self, owner: Uuid, window: &Window, cx: &mut Context<T>) {
        if let Some(canvas) = &self.canvas {
            self.presentation.mount(owner, canvas, window, cx);
        }
    }

    pub(crate) fn collapse(&self, cx: &mut App) {
        self.presentation.hide(cx);
    }

    pub(crate) fn reveal(&self, cx: &mut App) {
        self.presentation.show(true, cx);
    }

    pub(crate) fn target<'a>(&self, cx: &'a App) -> Option<&'a ArtifactTarget> {
        self.canvas.as_ref().map(|canvas| canvas.read(cx).target())
    }

    /// Materialize the board only when opened or when the agent publishes
    /// another frame. A new revision supersedes the stored copy of its title.
    pub(crate) fn restore(
        &mut self,
        saved: &mut Vec<ArtifactTarget>,
        replacing: Option<&str>,
        insert: Option<InsertDraft>,
        cx: &mut App,
    ) {
        for mut frame in std::mem::take(saved) {
            if Some(frame.visual.title.as_str()) == replacing {
                continue;
            }
            frame.visual.canvas = true;
            self.present(frame, Delivery::Open, insert.clone(), cx);
        }
    }

    pub(crate) fn present(
        &mut self,
        target: ArtifactTarget,
        delivery: Delivery,
        insert: Option<InsertDraft>,
        cx: &mut App,
    ) {
        let manual = delivery.manual();
        if let Some(canvas) = &self.canvas {
            let last = canvas.read(cx).target();
            if manual || !last.same_file(&target) || last.visual.title != target.visual.title {
                self.presentation.show(manual, cx);
            }
            canvas.update(cx, |canvas, cx| canvas.publish(target, delivery, cx));
        } else {
            let presentation = self.presentation.clone();
            let memory = self.memory.clone();
            let insert = insert.map(|add| {
                let host = presentation.clone();
                Rc::new(move |text: &str, window: &mut Window, cx: &mut App| {
                    host.with_host(window, cx, |owner, cx| add(text, owner, cx))
                }) as InsertDraft
            });
            self.canvas =
                Some(cx.new(|cx| {
                    ArtifactCanvas::new(target, memory, insert, presentation, delivery, cx)
                }));
            self.presentation.show(manual, cx);
        }
    }
}
