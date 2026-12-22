//! Artifact tabs use the same split tree, drag handles, drop targets and
//! keyboard navigation as the other panes. Their agent owns the document.
use super::{ReorderDrag, WorkspaceView};
use crate::domain::workspace::{PaneSplitDirection, WorkspaceTabId};
use crate::ui::visualization::ArtifactCanvas;
use gpui::{
    Context, Div, Entity, FocusHandle, MouseButton, MouseUpEvent, Subscription, WeakEntity, Window,
    prelude::*, px,
};
use std::collections::HashSet;
use uuid::Uuid;

pub(super) struct ArtifactPane {
    pub(super) focus: FocusHandle,
    canvas: WeakEntity<ArtifactCanvas>,
    _subscriptions: [Subscription; 2],
}

impl ArtifactPane {
    pub(super) fn rename(&self, name: &str, cx: &mut gpui::App) {
        let _ = self
            .canvas
            .update(cx, |canvas, _| canvas.alias = Some(name.to_owned()));
    }

    pub(super) fn content(&self, width: f32, grouped: bool, cx: &mut gpui::App) -> Div {
        let content = self.canvas.upgrade();
        if let Some(canvas) = &content {
            canvas.update(cx, |view, _| {
                view.pane_width = width;
                view.grouped = grouped;
            });
        }
        ArtifactCanvas::host(&self.canvas)
            .flex_1()
            .min_w(px(0.))
            .min_h(px(0.))
            .overflow_hidden()
            .track_focus(&self.focus)
            .key_context("ArtifactPane")
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .children(content)
    }
}

impl WorkspaceView {
    // Hooks and chat completions can arrive after the user has left the
    // originating tab. Drain once per frame, including hidden agents.
    pub(super) fn mount_pending_artifacts(&mut self, window: &Window, cx: &mut Context<Self>) {
        for owner in self.pending_artifact_tabs.drain() {
            if let Some(chat) = self.chats.get(&owner) {
                chat.artifacts.mount(owner, window, cx);
            } else if let Some(terminal) = self.terminals.get(&owner) {
                terminal.update(cx, |view, cx| view.mount_artifact(window, cx));
            }
        }
    }

    pub(in crate::ui) fn select_visible_artifact(
        &mut self,
        id: Uuid,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.artifact_panes.contains_key(&id)
            && self.visible_terminal_ids(cx).contains(&id)
            && !self.visual_covered(window, cx)
        {
            self.select_terminal(id, window, cx);
        }
    }

    pub(super) fn reveal_artifact_owner(&self, id: Uuid, cx: &mut Context<Self>) {
        if let Some(pane) = self.artifact_panes.get(&id) {
            let _ = pane.canvas.update(cx, |canvas, cx| canvas.reveal_owner(cx));
        }
    }

    pub(super) fn detach_artifact(&self, id: Uuid, at_pointer: bool, cx: &mut Context<Self>) {
        if let Some(pane) = self.artifact_panes.get(&id) {
            let _ = pane
                .canvas
                .update(cx, |canvas, cx| canvas.detach(at_pointer, cx));
        }
    }

    /// A tab containing several panes is a group. Only its individual
    /// artifact grip can be pulled out, leaving the rest of the group intact.
    pub(super) fn single_artifact(&self, tab_id: Uuid) -> Option<Uuid> {
        let tab = self
            .snapshot
            .selected_workspace()?
            .tabs
            .iter()
            .find(|t| t.id == tab_id)?;
        let [session] = tab.sessions.as_slice() else {
            return None;
        };
        session.artifact_owner.map(|_| session.id)
    }

    /// Use the normal drag-and-drop operations. The existing document, pane
    /// identity, owner and neighboring terminals all survive the transition.
    pub(in crate::ui) fn move_artifact_in_workspace(
        &mut self,
        id: Uuid,
        split: Option<PaneSplitDirection>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(tab) = self.snapshot.selected_tab() else {
            return false;
        };
        let Some(owner) = tab
            .sessions
            .iter()
            .find(|s| s.id == id)
            .and_then(|s| s.artifact_owner)
        else {
            return false;
        };
        let source = WorkspaceTabId::Terminal(tab.id);
        if let Some(direction) = split {
            if tab.sessions.len() != 1 {
                return false;
            }
            self.dock_tab_at_pane(source, owner, direction, window, cx);
            self.snapshot.selected_tab().is_some_and(|t| {
                t.layout.contains_terminal(owner) && t.layout.contains_terminal(id)
            })
        } else {
            if tab.sessions.len() == 1 {
                return true;
            }
            let before = self.snapshot.selected_workspace().and_then(|workspace| {
                let order = workspace.tab_order(self.review_has_tab(cx));
                let index = order.iter().position(|tab| *tab == source)?;
                order.get(index + 1).copied()
            });
            self.detach_pane(id, before, window, cx);
            self.snapshot
                .selected_tab()
                .is_some_and(|t| t.sessions.len() == 1 && t.sessions[0].id == id)
        }
    }

    pub(super) fn drop_outside_workspace(
        &mut self,
        event: &MouseUpEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let size = window.viewport_size();
        let p = event.position;
        if p.x >= px(0.) && p.y >= px(0.) && p.x < size.width && p.y < size.height {
            return;
        }
        if cx.has_active_drag() {
            let source = match self.reorder_drag {
                Some(ReorderDrag::Tab(WorkspaceTabId::Terminal(id))) => self.single_artifact(id),
                Some(ReorderDrag::Pane(id)) => Some(id),
                _ => None,
            };
            if let Some(id) = source {
                self.detach_artifact(id, true, cx);
            }
        }
        self.finish_pane_resize(event, window, cx);
    }

    pub(in crate::ui) fn attach_artifact(
        &mut self,
        owner: Uuid,
        canvas: &Entity<ArtifactCanvas>,
        split: Option<PaneSplitDirection>,
        from_window: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Uuid> {
        let title = &canvas.read(cx).target().visual.title;
        let reveal = from_window
            || (self
                .snapshot
                .selected_session()
                .is_some_and(|s| s.id == owner)
                && !self.visual_covered(window, cx)
                && !cx.has_active_drag());
        let id = self.snapshot.open_artifact_tab(owner, title, reveal)?;
        if let Some(alias) = &canvas.read(cx).alias {
            self.pane_names.insert(id, alias.clone());
        }
        if let Some(direction) = split
            && let Some(tab) = self.snapshot.selected_tab()
        {
            self.snapshot.merge_tab_into_pane(tab.id, owner, direction);
        }
        let title = cx.observe(canvas, move |view, canvas, cx| {
            let title = &canvas.read(cx).target().visual.title;
            if view.snapshot.update_session_title(id, title) {
                cx.notify();
            }
        });
        // A /clear, a new foreground program, or the end of a session can
        // release a canvas even if the owning terminal tab is in the background.
        let release = cx.observe_release_in(canvas, window, move |view, _, window, cx| {
            view.remove_artifact_pane(id, window, cx);
        });
        self.artifact_panes.insert(
            id,
            ArtifactPane {
                focus: cx.focus_handle(),
                canvas: canvas.downgrade(),
                _subscriptions: [title, release],
            },
        );
        if reveal {
            self.show_terminal_tab(window, cx);
        } else {
            cx.notify();
        }
        Some(id)
    }

    pub(in crate::ui) fn remove_artifact_pane(
        &mut self,
        id: Uuid,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let focused = self.snapshot.selected_session().is_some_and(|s| s.id == id);
        if self.snapshot.remove_artifacts(|pane| pane == id) {
            self.reconcile_terminal_views(cx);
            self.sync_diff_root(cx);
            self.sync_panel_visibility(cx);
            self.persist(cx);
            if focused {
                self.focus_selected_terminal(window, cx);
            }
        }
    }

    pub(super) fn reconcile_artifact_panes(&mut self, cx: &mut Context<Self>) {
        if self.artifact_panes.is_empty() {
            return;
        }
        let live: HashSet<_> = self.snapshot.terminal_sessions().map(|s| s.id).collect();
        let orphans: HashSet<_> = self
            .snapshot
            .terminal_sessions()
            .filter(|s| s.artifact_owner.is_some_and(|owner| !live.contains(&owner)))
            .map(|s| s.id)
            .collect();
        if !orphans.is_empty() {
            self.snapshot.remove_artifacts(|id| orphans.contains(&id));
        }
        self.artifact_panes.retain(|id, pane| {
            if live.contains(id) && !orphans.contains(id) {
                return true;
            }
            self.pane_names.remove(id);
            let _ = pane
                .canvas
                .update(cx, |canvas, cx| canvas.pane_closed(*id, cx));
            false
        });
    }
}
