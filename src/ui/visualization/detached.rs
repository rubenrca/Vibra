//! Artifacts start in workspace tabs. Only a deliberate tear-off or
//! "Move to separate window" creates an additional macOS window.
use super::{
    Player, Visualization, WorkspaceView,
    artifacts::{ArtifactCanvas, Notice},
};
use crate::domain::workspace::PaneSplitDirection;
use gpui::{
    AnyWindowHandle, App, Bounds, Context, DisplayId, Entity, EntityId, FocusHandle, Pixels,
    Render, Size, TitlebarOptions, WeakEntity, Window, WindowBounds, WindowHandle, WindowOptions,
    point, prelude::*, px, size,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
use uuid::Uuid;

#[derive(Clone, Copy)]
struct Host {
    window: AnyWindowHandle,
    view: EntityId,
    owner: Uuid,
}

#[derive(Clone, Copy)]
pub(super) enum Destination {
    Window { at_pointer: bool },
    Tab,
    Split(PaneSplitDirection),
}

#[derive(Clone, Copy)]
struct Frame {
    display: DisplayId,
    bounds: Bounds<Pixels>,
}

// A window handle is non-owning. The only strong owner of the canvas between
// frames is the agent session. The window root references the canvas weakly.
#[derive(Default)]
pub(super) struct Presentation {
    host: Cell<Option<Host>>,
    window: Cell<Option<WindowHandle<ArtifactWindow>>>,
    frame: Cell<Option<Frame>>,
    pane: Cell<Option<Uuid>>,
    // Only the current preview is live. Other revisions retain HTML only.
    live: RefCell<Option<Entity<Player>>>,
    collapsed: Cell<bool>,
}

impl Presentation {
    pub(super) fn owner(&self) -> Option<Uuid> {
        self.host.get().map(|host| host.owner)
    }

    pub(super) fn player(&self, view: &Visualization, cx: &mut App) -> Entity<Player> {
        if let Some(player) = self.live.borrow().as_ref()
            && player.read(cx).id == view.id
        {
            return player.clone();
        }
        let player = cx.new(|_| Player::new(view));
        self.live.replace(Some(player.clone()));
        player
    }

    pub(super) fn visible(&self) -> bool {
        !self.collapsed.get()
    }

    // A preview retained behind Board would otherwise reopen on its old
    // variant. Leave other frames and their live content alone.
    pub(super) fn discard_preview(&self, id: &str, cx: &App) {
        self.live
            .borrow_mut()
            .take_if(|player| player.read(cx).id == id);
    }

    pub(super) fn reload_preview(&self, cx: &mut App) {
        if let Some(player) = self.live.borrow().as_ref() {
            player.update(cx, |player, cx| {
                player.suspend();
                player.follow_up = None;
                player.allow_libraries = false;
                cx.notify();
            });
        }
    }

    pub(super) fn show(&self, manual: bool, cx: &mut App) {
        self.collapsed.set(false);
        // Automatic updates never steal focus or undo a minimize.
        if !manual {
            return;
        }
        if let Some(id) = self.pane.get() {
            self.reveal(id, cx);
        } else if self.window.get().is_none_or(|handle| {
            handle
                .update(cx, |_, window, _| window.activate_window())
                .is_err()
        }) {
            self.window.set(None);
        }
    }

    pub(super) fn reveal_owner(&self, cx: &mut App) {
        if let Some(host) = self.host.get() {
            self.reveal(host.owner, cx);
        }
    }

    // Unlike an explicit reveal, a late WebKit click must never switch tabs.
    pub(super) fn select_pane(&self, cx: &mut App) {
        let (Some(id), Some(workspace)) = (self.pane.get(), self.workspace()) else {
            return;
        };
        cx.defer(move |cx| {
            let _ = workspace.update(cx, |view, window, cx| {
                view.select_visible_artifact(id, window, cx);
            });
        });
    }

    fn reveal(&self, id: Uuid, cx: &mut App) {
        let Some(workspace) = self.workspace() else {
            return;
        };
        cx.defer(move |cx| {
            let _ = workspace.update(cx, |view, window, cx| {
                view.open_pane(id, window, cx);
                window.activate_window();
            });
        });
    }

    fn workspace(&self) -> Option<WindowHandle<WorkspaceView>> {
        self.host.get()?.window.downcast::<WorkspaceView>()
    }

    pub(super) fn pane_closed(&self, id: Uuid, cx: &mut App) {
        if self.pane.get() == Some(id) {
            self.pane.set(None);
            self.closed(cx);
        }
    }

    fn closed(&self, cx: &mut App) {
        self.live.take();
        self.collapsed.set(true);
        if let Some(host) = self.host.get() {
            cx.notify(host.view);
        }
    }

    pub(super) fn hide(&self, cx: &mut App) {
        self.closed(cx);
        if let Some(handle) = self.window.take() {
            let _ = handle.update(cx, |_, window, _| window.remove_window());
        }
        if let Some(id) = self.pane.take()
            && let Some(workspace) = self.workspace()
        {
            cx.defer(move |cx| {
                let _ = workspace.update(cx, |view, window, cx| {
                    view.remove_artifact_pane(id, window, cx);
                });
            });
        }
    }

    /// Finish the toolbar event before accessing either root. Set up the
    /// destination first so a failed move never loses the source document.
    pub(super) fn move_to(
        self: &Rc<Self>,
        canvas: WeakEntity<ArtifactCanvas>,
        destination: Destination,
        cx: &mut App,
    ) {
        let Some(workspace) = self.workspace() else {
            return;
        };
        let state = self.clone();
        let from = self.pane.get();
        if from.is_none()
            && (self.window.get().is_none() || matches!(destination, Destination::Window { .. }))
        {
            return;
        }
        cx.defer(move |cx| {
            let Some(canvas) = canvas.upgrade() else {
                return;
            };
            if !state.visible() || state.pane.get() != from {
                return;
            }
            let moved = workspace
                .update(cx, |view, owner, cx| {
                    let split = match destination {
                        Destination::Split(direction) => Some(direction),
                        _ => None,
                    };
                    if let Some(id) = from
                        && !matches!(destination, Destination::Window { .. })
                    {
                        return view.move_artifact_in_workspace(id, split, owner, cx);
                    }
                    if let Some(player) = state.live.borrow().as_ref()
                        && let Some(surface) = &player.read(cx).surface
                    {
                        surface.hide();
                    }
                    if let (Some(id), Destination::Window { at_pointer }) = (from, destination) {
                        if !state.open_window(&canvas, owner, at_pointer, cx) {
                            return false;
                        }
                        state.pane.set(None);
                        view.remove_artifact_pane(id, owner, cx);
                    } else {
                        if !state.attach(&canvas, split, view, owner, cx) {
                            return false;
                        }
                        // Disarm the close listener before removing the source.
                        if let Some(handle) = state.window.take() {
                            let _ = handle.update(cx, |_, window, _| window.remove_window());
                        }
                        owner.activate_window();
                    }
                    true
                })
                .unwrap_or(false);
            if !moved {
                canvas.update(cx, |canvas, cx| {
                    canvas.announce(
                        Notice::Message("Could not move the artifact. Try again."),
                        cx,
                    )
                });
            }
        });
    }

    fn attach(
        &self,
        canvas: &Entity<ArtifactCanvas>,
        split: Option<PaneSplitDirection>,
        view: &mut WorkspaceView,
        window: &mut Window,
        cx: &mut Context<WorkspaceView>,
    ) -> bool {
        let Some(host) = self.host.get() else {
            return false;
        };
        let Some(id) = view.attach_artifact(
            host.owner,
            canvas,
            split,
            self.window.get().is_some(),
            window,
            cx,
        ) else {
            return false;
        };
        self.pane.set(Some(id));
        App::notify(cx, host.view);
        true
    }

    /// Always route draft edits to the originating workspace, even when a
    /// different Vibra window is now key.
    pub(super) fn with_host(
        &self,
        current: &mut Window,
        cx: &mut App,
        f: impl FnOnce(&mut Window, &mut App) -> bool,
    ) -> bool {
        let Some(host) = self.host.get() else {
            return false;
        };
        if host.window == current.window_handle() {
            return f(current, cx);
        }
        host.window
            .update(cx, |_, owner, cx| {
                if f(owner, cx) {
                    owner.activate_window();
                    true
                } else {
                    false
                }
            })
            .unwrap_or(false)
    }

    pub(super) fn mount<T: 'static>(
        self: &Rc<Self>,
        id: Uuid,
        canvas: &Entity<ArtifactCanvas>,
        window: &Window,
        cx: &mut Context<T>,
    ) {
        let host = Host {
            window: window.window_handle(),
            view: cx.entity_id(),
            owner: id,
        };
        self.host.set(Some(host));
        if !self.needs_tab() {
            return;
        }
        // Finish the workspace frame before changing its selected tab.
        // A close or a second publication can happen during that frame.
        let canvas = canvas.downgrade();
        let state = self.clone();
        window.defer(cx, move |owner, cx| {
            if !state.needs_tab() {
                return;
            }
            let Some(canvas) = canvas.upgrade() else {
                return;
            };
            let attached = owner.root::<WorkspaceView>().flatten().is_some_and(|view| {
                view.update(cx, |view, cx| state.attach(&canvas, None, view, owner, cx))
            });
            if !attached {
                state.closed(cx);
            }
        });
    }

    fn open_window(
        self: &Rc<Self>,
        canvas: &Entity<ArtifactCanvas>,
        owner: &Window,
        at_pointer: bool,
        cx: &mut App,
    ) -> bool {
        let options = self.options(owner, cx);
        let Ok(handle) = cx.open_window(options, |window, cx| {
            if at_pointer {
                crate::infrastructure::window::position_torn_window(window);
            }
            cx.new(|cx| ArtifactWindow::new(canvas, self.clone(), window, cx))
        }) else {
            return false;
        };
        self.window.set(Some(handle));
        true
    }

    fn needs_tab(&self) -> bool {
        self.visible() && self.pane.get().is_none() && self.window.get().is_none()
    }

    fn options(&self, owner: &Window, cx: &App) -> WindowOptions {
        let saved = self.frame.get();
        let display = saved
            .and_then(|frame| cx.displays().into_iter().find(|d| d.id() == frame.display))
            .or_else(|| owner.display(cx))
            .or_else(|| cx.primary_display());
        let bounds = display.as_ref().map(|display| {
            let previous = saved
                .filter(|f| f.display == display.id())
                .map(|f| f.bounds);
            WindowBounds::Windowed(place(display.bounds().size, owner.bounds(), previous))
        });
        WindowOptions {
            window_bounds: bounds,
            display_id: display.map(|d| d.id()),
            window_min_size: Some(size(px(400.), px(300.))),
            focus: true,
            titlebar: Some(TitlebarOptions {
                title: Some("Vibra Artifacts".into()),
                appears_transparent: true,
                traffic_light_position: Some(point(px(14.), px(19.))),
            }),
            // The title area opts into drags, leaving the controls clickable.
            is_movable: !cfg!(target_os = "macos"),
            ..Default::default()
        }
    }
}

/// GPUI uses display-local points on macOS. Prefer free space to the right
/// of the workspace, then the left, then the right part of the display.
fn place(
    display: Size<Pixels>,
    owner: Bounds<Pixels>,
    saved: Option<Bounds<Pixels>>,
) -> Bounds<Pixels> {
    let w = f32::from(display.width);
    let h = f32::from(display.height);
    let max_width = (w - 32.).max(400.);
    let max_height = (h - 112.).max(300.);
    let fit = |x: f32, y: f32, width: f32, height: f32| {
        let width = width.clamp(400., max_width);
        let height = height.clamp(300., max_height);
        Bounds::new(
            point(
                px(x.clamp(16., (w - width - 16.).max(16.))),
                px(y.clamp(40., (h - height - 72.).max(40.))),
            ),
            size(px(width), px(height)),
        )
    };
    if let Some(saved) = saved {
        return fit(
            saved.left().into(),
            saved.top().into(),
            saved.size.width.into(),
            saved.size.height.into(),
        );
    }
    let preferred = (w * 0.48).clamp(640., 1000.).min(max_width);
    let right = f32::from(owner.right()) + 12.;
    let left = f32::from(owner.left()) - 12.;
    let (x, width) = if w - right - 16. >= 480. {
        (right, preferred.min(w - right - 16.))
    } else if left - 16. >= 480. {
        let width = preferred.min(left - 16.);
        (left - width, width)
    } else {
        (w - preferred - 24., preferred)
    };
    let height = (h * 0.84).clamp(600., 980.).min(max_height);
    fit(x, owner.top().into(), width, height)
}

pub(super) struct ArtifactWindow {
    canvas: WeakEntity<ArtifactCanvas>,
    focus: FocusHandle,
    _owner_release: gpui::Subscription,
}

pub(super) fn is_artifact_window(window: &Window) -> bool {
    window
        .window_handle()
        .downcast::<ArtifactWindow>()
        .is_some()
}

impl ArtifactWindow {
    fn split(&self, direction: PaneSplitDirection, cx: &mut App) {
        cx.stop_propagation();
        let _ = self
            .canvas
            .update(cx, |canvas, cx| canvas.split_with_agent(direction, cx));
    }

    fn new(
        canvas: &Entity<ArtifactCanvas>,
        state: Rc<Presentation>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window);
        let handle = window.window_handle();
        let position = state.clone();
        cx.observe_window_bounds(window, move |_, window, cx| {
            if let WindowBounds::Windowed(bounds) = window.window_bounds()
                && let Some(display) = window.display(cx)
            {
                position.frame.set(Some(Frame {
                    display: display.id(),
                    bounds,
                }));
            }
        })
        .detach();
        let owner_release =
            cx.observe_release_in(canvas, window, |_, _, window, _| window.remove_window());
        // Handles both the native red button and Cmd-W. A late close from
        // a previous window cannot collapse a newly opened one.
        cx.on_release(move |_, cx| {
            if state.window.get().map(AnyWindowHandle::from) == Some(handle) {
                state.window.set(None);
                state.closed(cx);
            }
        })
        .detach();
        Self {
            canvas: canvas.downgrade(),
            focus,
            _owner_release: owner_release,
        }
    }
}

impl Render for ArtifactWindow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        ArtifactCanvas::host(&self.canvas)
            .size_full()
            .track_focus(&self.focus)
            .key_context("ArtifactWindow")
            .on_action(cx.listener(|this, _: &crate::SplitPaneRight, _, cx| {
                this.split(PaneSplitDirection::Right, cx);
            }))
            .on_action(cx.listener(|this, _: &crate::SplitPaneDown, _, cx| {
                this.split(PaneSplitDirection::Down, cx);
            }))
            .on_action(|_: &crate::CloseTerminal, window, cx| {
                cx.stop_propagation();
                window.remove_window();
            })
            .children(self.canvas.upgrade())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn artifact_placement_uses_free_space_and_clamps_a_restored_frame() {
        let display = size(px(1728.), px(1117.));
        let frame = |x| Bounds::new(point(px(x), px(80.)), size(px(970.), px(900.)));
        let left = frame(20.);
        let right = frame(725.);
        let beside = place(display, left, None);
        assert!(beside.left() >= left.right() + px(12.));
        assert!(place(display, right, None).right() <= right.left() - px(12.));
        assert_eq!(place(display, right, Some(beside)), beside);
        let smaller = size(px(1024.), px(768.));
        let moved = place(smaller, left, Some(beside));
        assert!(moved.left() >= px(0.) && moved.right() < smaller.width);
        assert!(moved.top() >= px(0.) && moved.bottom() < smaller.height);
        assert!(moved.size.width >= px(400.) && moved.size.height >= px(300.));
    }
}
