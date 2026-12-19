//! An empty space offers a chat or a terminal over a quiet field of
//! twinkling dots where a faint snake plays by itself. Clicking the field
//! opens it over the whole card and the faint snake becomes the player's;
//! leaving closes it again and hands the snake back. The resting field runs
//! on a slow tick and a game asks for a frame only on each step, both only
//! while in sight in the active window.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use gpui::{
    AnyElement, Context, Div, MouseButton, MouseDownEvent, Timer, Window, canvas, div, prelude::*,
    px,
};

use crate::ui::retro::snake::{Heading, SnakePhase};
use crate::ui::retro::{
    Scene, board_grid, board_offset, field_clock, field_grid, field_seed, paint_field,
};
use crate::ui::theme::colors;

use super::chrome::ease_out_cubic;
use super::{WorkspaceSection, WorkspaceView};

pub(super) struct ArcadeState {
    pub(super) snake: crate::ui::retro::snake::Snake,
    pub(super) attract: crate::ui::retro::attract::Attract,
    pub(super) bounds: Rc<Cell<gpui::Bounds<gpui::Pixels>>>,
    hovered: bool,
    pub(super) step_task: Option<gpui::Task<()>>,
    pub(super) rest_task: Option<gpui::Task<()>>,
    /// How far the field has opened into a game (0 at rest, 1 open).
    pub(super) stage: f32,
    pub(super) stage_target: f32,
    pub(super) stage_task: Option<gpui::Task<()>>,
}

impl ArcadeState {
    pub(super) fn new(best: u32) -> Self {
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(1, |elapsed| elapsed.subsec_nanos());
        Self {
            snake: crate::ui::retro::snake::Snake::new(best, seed),
            attract: crate::ui::retro::attract::Attract::new(seed.rotate_left(7)),
            bounds: Default::default(),
            hovered: false,
            step_task: None,
            rest_task: None,
            stage: 0.,
            stage_target: 0.,
            stage_task: None,
        }
    }
}

/// The resting field's twinkle and its snake are slow, so ten frames a second
/// keep them smooth at a fraction of the cost of every display refresh.
const REST_FRAME: Duration = Duration::from_millis(100);
/// The resting snake moves every other frame: five cells a second.
const ATTRACT_EVERY: u32 = 2;
/// The session picker sits just below the middle, where the field has faded.
const BUTTON_DROP: f32 = 56.0;
/// How long the field takes to open into a game, or close back.
const STAGE_DURATION: Duration = Duration::from_millis(420);
const STAGE_FRAME: Duration = Duration::from_millis(16);

impl WorkspaceView {
    /// Whether the center shows the empty space, and with it the field.
    pub(super) fn arcade_shown(&self, cx: &Context<Self>) -> bool {
        self.workspace_section == WorkspaceSection::Workspace
            && self.snapshot.selected_tab().is_none()
            && !self.review_covers_terminal(cx)
    }

    /// Runs on every render. A game out of sight or in a background window
    /// pauses, and steps come only while one runs. The resting field
    /// twinkles on a slow tick, only while it is in sight in the active window.
    pub(super) fn sync_arcade_clock(&mut self, cx: &mut Context<Self>) {
        let in_sight = self.arcade_shown(cx) && self.window_is_active;
        if !in_sight {
            self.arcade.snake.pause();
        }
        let phase = self.arcade.snake.phase();
        let stage_target = if phase == SnakePhase::Title { 0.0 } else { 1.0 };
        if self.arcade.stage_target != stage_target {
            self.open_stage(stage_target, cx);
        }
        // The snake waits for the field to finish opening.
        if phase != SnakePhase::Playing || self.arcade.stage < 0.999 {
            self.arcade.step_task = None;
        } else if self.arcade.step_task.is_none() {
            self.arcade.step_task = Some(cx.spawn(async move |this, cx| {
                loop {
                    let Ok(interval) = this.update(cx, |this, _| this.arcade.snake.interval())
                    else {
                        break;
                    };
                    Timer::after(interval).await;
                    if this.update(cx, |this, cx| this.step_snake(cx)).is_err() {
                        break;
                    }
                }
            }));
        }
        if !(in_sight && phase == SnakePhase::Title) {
            self.arcade.rest_task = None;
        } else if self.arcade.rest_task.is_none() {
            self.arcade.rest_task = Some(cx.spawn(async move |this, cx| {
                let mut frame = 0_u32;
                loop {
                    Timer::after(REST_FRAME).await;
                    frame = frame.wrapping_add(1);
                    let alive = this.update(cx, |this, cx| {
                        if frame.is_multiple_of(ATTRACT_EVERY) {
                            let bounds = this.arcade.bounds.get();
                            let (columns, rows) = field_grid(
                                f32::from(bounds.size.width),
                                f32::from(bounds.size.height),
                            );
                            this.arcade.attract.step(columns, rows);
                        }
                        cx.notify();
                    });
                    if alive.is_err() {
                        break;
                    }
                }
            }));
        }
    }

    /// Eases the field toward `to`: 1 open over the card, 0 at rest.
    fn open_stage(&mut self, to: f32, cx: &mut Context<Self>) {
        self.arcade.stage_target = to;
        let from = self.arcade.stage;
        let started = Instant::now();
        self.arcade.stage_task = Some(cx.spawn(async move |this, cx| {
            loop {
                Timer::after(STAGE_FRAME).await;
                let opening = this
                    .update(cx, |this, cx| {
                        let t = (started.elapsed().as_secs_f32() / STAGE_DURATION.as_secs_f32())
                            .min(1.0);
                        this.arcade.stage = from + (to - from) * ease_out_cubic(t);
                        cx.notify();
                        t < 1.0
                    })
                    .unwrap_or(false);
                if !opening {
                    break;
                }
            }
        }));
    }

    /// The field and board sizes, and where the board sits in the field.
    fn arcade_grids(&self) -> ((i32, i32), (i32, i32), (i32, i32)) {
        let bounds = self.arcade.bounds.get();
        let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
        let field = field_grid(width, height);
        let board = board_grid(width, height);
        (field, board, board_offset(field, board))
    }

    fn step_snake(&mut self, cx: &mut Context<Self>) {
        self.arcade.snake.step();
        if self.arcade.snake.best() > self.settings.snake_best {
            self.settings.snake_best = self.arcade.snake.best();
            self.persist_settings(cx);
        }
        cx.notify();
    }

    /// From the resting field, the faint snake becomes the player's, where
    /// it is; after a game, a fresh snake starts in the middle.
    pub(super) fn start_snake(&mut self) {
        let (_, (columns, rows), (dx, dy)) = self.arcade_grids();
        if self.arcade.snake.phase() != SnakePhase::Title {
            self.arcade.snake.start(columns, rows);
            return;
        }
        let body: Vec<(i32, i32)> = self
            .arcade
            .attract
            .body()
            .map(|(x, y)| (x - dx, y - dy))
            .collect();
        let food = self.arcade.attract.food().map(|(x, y)| (x - dx, y - dy));
        let heading = self.arcade.attract.heading();
        self.arcade
            .snake
            .start_from(columns, rows, &body, heading, food);
    }

    /// Back to the resting field, which takes the player's snake with it.
    fn leave_snake(&mut self) {
        let ((columns, rows), _, (dx, dy)) = self.arcade_grids();
        let body: Vec<(i32, i32)> = self
            .arcade
            .snake
            .body()
            .map(|(x, y)| (x + dx, y + dy))
            .collect();
        self.arcade
            .attract
            .adopt(&body, self.arcade.snake.heading(), columns, rows);
        self.arcade.snake.quit();
    }

    /// Keys for the game, while the empty space has the keyboard. Returns
    /// whether the key was the game's.
    pub(super) fn arcade_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        let phase = self.arcade.snake.phase();
        let heading = match key {
            "up" | "w" | "k" => Some(Heading::Up),
            "down" | "s" | "j" => Some(Heading::Down),
            "left" | "a" | "h" => Some(Heading::Left),
            "right" | "d" | "l" => Some(Heading::Right),
            _ => None,
        };
        match (key, phase) {
            // The resting field stays a picture until it is clicked.
            ("space" | "enter", SnakePhase::Over) => self.start_snake(),
            ("space" | "enter" | "p", SnakePhase::Paused) => self.arcade.snake.resume(),
            ("space" | "p" | "escape", SnakePhase::Playing) => self.arcade.snake.pause(),
            ("escape", SnakePhase::Paused | SnakePhase::Over) => self.leave_snake(),
            (_, SnakePhase::Playing) if heading.is_some() => {
                self.arcade.snake.turn(heading.unwrap_or(Heading::Right));
                return true;
            }
            _ => return false,
        }
        cx.notify();
        true
    }

    fn on_field_click(&mut self, _: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // The game takes its keys from the workspace itself.
        self.focus_handle.focus(window);
        match self.arcade.snake.phase() {
            SnakePhase::Title | SnakePhase::Over => self.start_snake(),
            SnakePhase::Paused => self.arcade.snake.resume(),
            SnakePhase::Playing => {}
        }
        cx.notify();
    }

    pub(super) fn empty_project_content(&self, cx: &mut Context<Self>) -> AnyElement {
        let snake = self.arcade.snake.clone();
        let attract = self.arcade.attract.clone();
        let measured = self.arcade.bounds.clone();
        let hovered = self.arcade.hovered;
        let seed = field_seed(
            self.snapshot
                .selected_project()
                .map_or("", |project| project.name.as_str()),
        );
        let ink = colors().foreground;
        let accent = colors().accent;
        let stage = self.arcade.stage;
        let phase = self.arcade.snake.phase();
        let idle = matches!(phase, SnakePhase::Title | SnakePhase::Over);
        div()
            .id("snake-field")
            .size_full()
            .relative()
            .when(idle, |field| field.cursor_pointer())
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                this.arcade.hovered = *hovered;
                cx.notify();
            }))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_field_click))
            .child(
                canvas(
                    move |bounds, _, _| measured.set(bounds),
                    move |bounds, _, window, _| {
                        let scene = Scene {
                            attract: &attract,
                            hovered,
                            accent,
                            seed,
                            time: field_clock(),
                            stage,
                        };
                        paint_field(&snake, scene, bounds, ink, window)
                    },
                )
                .absolute()
                .inset_0(),
            )
            .when(hovered && phase == SnakePhase::Title, |field| {
                field.child(
                    div()
                        .absolute()
                        .top(gpui::relative(0.26))
                        .w_full()
                        .flex()
                        .justify_center()
                        .text_size(px(12.0))
                        .text_color(ink)
                        .opacity(0.55 * (1.0 - stage))
                        .child("Click to play Snake"),
                )
            })
            // A game takes the whole card. At rest the session picker
            // sits where the field fades out, and it fades with the field.
            .when(stage < 0.999, |field| {
                field.child(self.new_session_buttons(cx).opacity(1.0 - stage))
            })
            .into_any_element()
    }

    fn new_session_buttons(&self, cx: &mut Context<Self>) -> Div {
        use super::navigation::{keycap, sidebar_action};
        use crate::domain::chat::NewSessionMode;

        let choices = self
            .settings
            .new_session_mode
            .preferred_first()
            .map(|mode| {
                let (id, icon, label, shortcut) = match mode {
                    NewSessionMode::Chat => (
                        "empty-project-new-chat",
                        "chrome-icons/comment.svg",
                        "New chat",
                        "⇧⌘T",
                    ),
                    NewSessionMode::Terminal => (
                        "empty-project-new-tab",
                        "chrome-icons/terminal.svg",
                        "New terminal",
                        "⌘T",
                    ),
                };
                sidebar_action(id, icon, label, "")
                    .debug_selector(move || id.into())
                    .h(px(36.0))
                    .text_size(px(13.0))
                    .text_color(colors().foreground)
                    .child(keycap(shortcut))
                    .on_click(cx.listener(move |this, _, window, cx| match mode {
                        NewSessionMode::Chat => this.new_chat(window, cx),
                        NewSessionMode::Terminal => this.open_terminal_tab_in_project(window, cx),
                    }))
            });
        div()
            .absolute()
            .inset_0()
            .px(px(8.0))
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .mt(px(BUTTON_DROP))
                    .w(px(218.0))
                    .min_w(px(0.0))
                    .p(px(4.0))
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .rounded(px(10.0))
                    .border_1()
                    .border_color(colors().border_subtle)
                    .bg(colors().elevated)
                    .cursor_default()
                    // Even a press in the gutter belongs to the picker.
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .children(choices),
            )
    }
}
