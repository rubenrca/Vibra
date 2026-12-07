//! Visual previews use the same palettes that are applied to the workspace.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AnyElement, Bounds, Context, Div, DragMoveEvent, MouseButton, MouseDownEvent, Pixels,
    SharedString, Stateful, Window, canvas, div, linear_color_stop, linear_gradient, prelude::*,
    px, relative, svg,
};

use super::{
    FontSizeRow, SettingsToggleRow, WorkspaceView, foreground, settings_card, settings_row_label,
};
use crate::ui::glass::preview_rim;
use crate::ui::theme::{
    self, AppearanceMode, InterfaceStyle, Theme, ThemeFamily, ThemeTone, colors,
};

/// The width of the transparency slider, and the size of its knob.
const SLIDER_WIDTH: f32 = 160.0;
const SLIDER_KNOB: f32 = 16.0;

/// Drags the transparency slider's knob.
#[derive(Clone)]
struct TransparencyDrag;

/// Nothing follows the pointer while the knob is dragged: the knob moves.
struct NoDragPreview;

impl gpui::Render for NoDragPreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        gpui::Empty
    }
}

/// The level under `x` on a slider laid out in `bounds`: the knob's center
/// travels between the ends, inset by half the knob.
fn slider_level_at(bounds: Bounds<Pixels>, x: Pixels) -> f32 {
    let inset = px(SLIDER_KNOB / 2.0);
    let span = bounds.size.width - inset * 2.0;
    if span <= px(0.0) {
        return 0.0;
    }
    ((x - bounds.left() - inset) / span).clamp(0.0, 1.0)
}

fn preview_line(width: f32, color: gpui::Rgba) -> Div {
    div()
        .w(relative(width))
        .h(px(5.0))
        .flex_none()
        .rounded_full()
        .bg(color)
}

/// A miniature sidebar, terminal and input, painted in the selected palette.
fn workspace_preview(palette: Theme) -> Div {
    div()
        .size_full()
        .flex()
        .overflow_hidden()
        .bg(palette.background)
        .child(
            div()
                .w(relative(0.24))
                .h_full()
                .flex_none()
                .p_2()
                .bg(palette.sidebar)
                .border_r_1()
                .border_color(palette.border_subtle)
                .flex()
                .flex_col()
                .gap(px(7.0))
                .child(
                    div()
                        .h(px(10.0))
                        .w_full()
                        .rounded(px(4.0))
                        .border_1()
                        .border_color(palette.border_subtle)
                        .mb_1(),
                )
                .children(
                    [palette.selection, palette.hover, palette.panel]
                        .map(|color| div().h(px(7.0)).w_full().rounded(px(3.0)).bg(color)),
                ),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .h_full()
                .p_3()
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div().flex().justify_end().child(
                        div()
                            .w(relative(0.5))
                            .h(px(9.0))
                            .rounded_full()
                            .bg(palette.selection),
                    ),
                )
                .child(preview_line(0.8, palette.muted))
                .child(preview_line(0.58, palette.selection))
                .child(preview_line(0.7, palette.selection))
                .child(div().flex_1())
                .child(
                    div()
                        .h(px(21.0))
                        .flex_none()
                        .px_2()
                        .rounded(px(7.0))
                        .border_1()
                        .border_color(palette.border_subtle)
                        .bg(palette.panel)
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(preview_line(0.5, palette.selection))
                        .child(div().flex_1())
                        .child(div().size(px(9.0)).rounded_full().bg(palette.accent)),
                ),
        )
}

/// A choice shown as a live preview over its label, with the accent ring and
/// a check while it is the one in use.
fn preview_choice(
    id: &'static str,
    selected: bool,
    preview: Div,
    label: &'static str,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex_1()
        .min_w(px(0.0))
        .p(px(6.0))
        .rounded(px(12.0))
        .border_1()
        .border_color(if selected {
            colors().accent.into()
        } else {
            foreground(0.08)
        })
        .bg(foreground(0.025))
        .cursor_pointer()
        .when(!selected, |card| {
            card.hover(|card| card.border_color(foreground(0.22)))
        })
        .child(
            preview
                .h(px(118.0))
                .w_full()
                .rounded(px(7.0))
                .border_1()
                .border_color(colors().border_subtle)
                .overflow_hidden(),
        )
        .child(
            div()
                .h(px(34.0))
                .flex()
                .items_center()
                .justify_center()
                .gap(px(6.0))
                .text_size(px(13.0))
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(if selected {
                    colors().foreground
                } else {
                    colors().muted
                })
                .when(selected, |label| {
                    label.child(
                        svg()
                            .path("chrome-icons/check.svg")
                            .size(px(13.0))
                            .text_color(colors().accent),
                    )
                })
                .child(label),
        )
}

/// A small window over a stand-in for the desktop, in `palette`. Glass lets
/// the desktop through its frame and lights its card's edge; Classic covers
/// the desktop with dense surfaces.
fn interface_preview(style: InterfaceStyle, palette: Theme) -> Div {
    let glass = style == InterfaceStyle::Glass;
    let with_alpha = |color: gpui::Rgba, a: f32| gpui::Rgba { a, ..color };
    let (frame_alpha, card_alpha) = if glass { (0.5, 0.9) } else { (0.94, 1.0) };
    let ink = |alpha: f32| with_alpha(palette.foreground, alpha);
    let sidebar = div()
        .w(relative(0.26))
        .h_full()
        .flex_none()
        .pt(px(4.0))
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(preview_line(0.9, ink(0.32)))
        .child(preview_line(0.7, ink(0.22)))
        .child(preview_line(0.8, ink(0.22)));
    let card = div()
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .relative()
        .p(px(8.0))
        .rounded(px(7.0))
        .border_1()
        .border_color(palette.border_subtle)
        .bg(with_alpha(palette.terminal, card_alpha))
        .flex()
        .flex_col()
        .gap(px(6.0))
        .when(glass, |card| card.child(preview_rim(7.0, 1.0)))
        .child(preview_line(0.45, palette.accent))
        .child(preview_line(0.8, ink(0.38)))
        .child(preview_line(0.62, ink(0.38)))
        .child(preview_line(0.7, ink(0.38)));
    div()
        .relative()
        // The window runs off the preview's corner, over the desktop.
        .bg(linear_gradient(
            135.0,
            linear_color_stop(gpui::rgb(0x2f6bd6), 0.0),
            linear_color_stop(gpui::rgb(0xb04cc4), 1.0),
        ))
        .child(
            div()
                .absolute()
                .top(px(16.0))
                .left(px(16.0))
                .right(px(-8.0))
                .bottom(px(-8.0))
                .p(px(7.0))
                .rounded(px(10.0))
                .border_1()
                .border_color(palette.border_subtle)
                .bg(with_alpha(palette.sidebar, frame_alpha))
                .flex()
                .gap(px(7.0))
                .when(glass, |window| window.child(preview_rim(10.0, 1.0)))
                .child(sidebar)
                .child(card),
        )
}

fn theme_orb(family: &ThemeFamily, tone: ThemeTone, selected: bool) -> Div {
    let [sidebar, panel, accent] = family.preview(tone);
    let palette = family.colors(tone);
    div()
        .size(px(70.0))
        .flex_none()
        .relative()
        // GPUI paints a parent's border after its children. Keep the ring and
        // badge as siblings so the badge is painted on top of the entire ring.
        .child(
            div()
                .size_full()
                .p(px(4.0))
                .rounded_full()
                .border_2()
                .border_color(if selected {
                    colors().accent
                } else {
                    gpui::rgba(0)
                })
                .child(
                    div()
                        .size_full()
                        .rounded_full()
                        .overflow_hidden()
                        .shadow_md()
                        .bg(linear_gradient(
                            135.0,
                            linear_color_stop(panel, 0.0),
                            linear_color_stop(accent, 1.0),
                        ))
                        .child(div().size_full().rounded_full().bg(linear_gradient(
                            35.0,
                            linear_color_stop(palette.foreground, 0.0).opacity(0.12),
                            linear_color_stop(sidebar, 1.0).opacity(0.8),
                        ))),
                ),
        )
        .child(
            div()
                .absolute()
                .bottom_0()
                .right_0()
                .size(px(21.0))
                .rounded_full()
                .bg(colors().elevated)
                .border_1()
                .border_color(colors().border_subtle)
                .flex()
                .items_center()
                .justify_center()
                .child(
                    svg()
                        .path(match tone {
                            ThemeTone::Light => "chrome-icons/sun.svg",
                            ThemeTone::Dark => "chrome-icons/moon.svg",
                        })
                        .size(px(12.0))
                        .text_color(colors().muted),
                ),
        )
}

impl WorkspaceView {
    fn appearance_mode_cards(&self, cx: &mut Context<Self>) -> Div {
        let appearance = self.appearance_mode();
        let light = theme::resolve(&self.settings.theme_id, AppearanceMode::Light, false);
        let dark = theme::resolve(&self.settings.theme_id, AppearanceMode::Dark, true);
        div().flex().gap_3().children(
            [
                (
                    AppearanceMode::System,
                    "System",
                    "settings-appearance-system",
                ),
                (AppearanceMode::Light, "Light", "settings-appearance-light"),
                (AppearanceMode::Dark, "Dark", "settings-appearance-dark"),
            ]
            .into_iter()
            .map(|(mode, label, id)| {
                let selected = appearance == mode;
                let preview = div().flex();
                let preview = match mode {
                    AppearanceMode::Light => preview.child(workspace_preview(light)),
                    AppearanceMode::Dark => preview.child(workspace_preview(dark)),
                    AppearanceMode::System => preview
                        .child(
                            div().w(relative(0.5)).h_full().overflow_hidden().child(
                                div()
                                    .w(relative(2.0))
                                    .h_full()
                                    .child(workspace_preview(light)),
                            ),
                        )
                        .child(
                            div().w(relative(0.5)).h_full().overflow_hidden().child(
                                div()
                                    .w(relative(2.0))
                                    .h_full()
                                    .relative()
                                    .left(relative(-1.0))
                                    .child(workspace_preview(dark)),
                            ),
                        ),
                };
                preview_choice(id, selected, preview, label).on_click(cx.listener(
                    move |this, _, window, cx| {
                        this.set_appearance_mode(mode, window, cx);
                    },
                ))
            }),
        )
    }

    /// A slider for how much of the desktop shows through, with its value.
    fn transparency_slider(&self, cx: &mut Context<Self>) -> Div {
        let level = self.settings.transparency_level;
        // Where the track lies, for a click to find the level under it.
        let track: Rc<Cell<Option<Bounds<Pixels>>>> = Rc::default();
        let record = track.clone();
        let height = SLIDER_KNOB + 4.0;
        let slider = div()
            .id("settings-transparency-level")
            .w(px(SLIDER_WIDTH))
            .h(px(height))
            .flex_none()
            .relative()
            .cursor_pointer()
            .child(
                canvas(
                    move |bounds, _, _| record.set(Some(bounds)),
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .child(
                div()
                    .absolute()
                    .left(px(SLIDER_KNOB / 2.0))
                    .right(px(SLIDER_KNOB / 2.0))
                    .top(px((height - 4.0) / 2.0))
                    .h(px(4.0))
                    .rounded_full()
                    .bg(foreground(0.18))
                    .child(
                        div()
                            .h_full()
                            .w(relative(level))
                            .rounded_full()
                            .bg(colors().accent),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .top(px(2.0))
                    .left(px((SLIDER_WIDTH - SLIDER_KNOB) * level))
                    .size(px(SLIDER_KNOB))
                    .rounded_full()
                    .bg(gpui::rgb(0xffffff))
                    .shadow_sm(),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    if let Some(bounds) = track.get() {
                        let level = slider_level_at(bounds, event.position.x);
                        this.set_transparency_level(level, window, cx);
                    }
                    cx.stop_propagation();
                }),
            )
            .on_drag(TransparencyDrag, |_, _, _, cx| cx.new(|_| NoDragPreview))
            .on_drag_move(cx.listener(
                |this, event: &DragMoveEvent<TransparencyDrag>, window, cx| {
                    let level = slider_level_at(event.bounds, event.event.position.x);
                    this.set_transparency_level(level, window, cx);
                },
            ));
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(10.0))
            .child(slider)
            .child(
                div()
                    .w(px(36.0))
                    .flex()
                    .justify_end()
                    .text_size(px(12.0))
                    .text_color(colors().muted)
                    .child(format!("{:.0}%", level * 100.0)),
            )
    }

    fn interface_style_cards(&self, cx: &mut Context<Self>) -> Div {
        // Glass shows in dark palettes only, so both preview the dark one.
        let palette = theme::resolve(&self.settings.theme_id, AppearanceMode::Dark, true);
        let style = self.settings.interface_style;
        div().flex().gap_3().children(
            [
                (InterfaceStyle::Glass, "Glass", "settings-interface-glass"),
                (
                    InterfaceStyle::Classic,
                    "Classic",
                    "settings-interface-classic",
                ),
            ]
            .into_iter()
            .map(|(choice, label, id)| {
                preview_choice(
                    id,
                    style == choice,
                    interface_preview(choice, palette),
                    label,
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.set_interface_style(choice, window, cx);
                }))
            }),
        )
    }

    /// Why Glass, chosen, does not show: the window must let the desktop
    /// through. Says nothing while it shows.
    fn interface_style_note(&self) -> Option<&'static str> {
        if self.settings.interface_style != InterfaceStyle::Glass || theme::glass() {
            return None;
        }
        Some(if !self.settings.window_transparency {
            "Glass shows while Transparency is on."
        } else {
            "Glass shows with dark themes. Light ones keep the Classic look."
        })
    }

    fn settings_theme_grid(
        &self,
        families: &[ThemeFamily],
        preview_tone: ThemeTone,
        columns: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut grid = div().flex().flex_col().gap_3();
        for families in families.chunks(columns) {
            let row = div()
                .flex()
                .gap_3()
                .children(
                    families
                        .iter()
                        .map(|family| self.settings_theme_card(family, preview_tone, cx)),
                )
                .children((families.len()..columns).map(|_| div().flex_1().min_w(px(0.0))));
            grid = grid.child(row);
        }
        grid.into_any_element()
    }

    fn settings_theme_card(
        &self,
        family: &ThemeFamily,
        preview_tone: ThemeTone,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let selected = family.id == self.settings.theme_id;
        let theme_id = family.id.clone();
        div()
            .id(SharedString::from(format!("settings-theme-{theme_id}")))
            .flex_1()
            .min_w(px(0.0))
            .px(px(14.0))
            .pt(px(12.0))
            .pb(px(12.0))
            .rounded(px(12.0))
            .border_1()
            .border_color(if selected {
                colors().accent.into()
            } else {
                foreground(0.08)
            })
            .bg(foreground(0.025))
            .cursor_pointer()
            .when(!selected, |card| {
                card.hover(|card| card.border_color(foreground(0.22)))
            })
            .child(
                div()
                    .h(px(86.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap_3()
                    .child(theme_orb(
                        family,
                        ThemeTone::Light,
                        selected && preview_tone == ThemeTone::Light,
                    ))
                    .child(theme_orb(
                        family,
                        ThemeTone::Dark,
                        selected && preview_tone == ThemeTone::Dark,
                    )),
            )
            .child(
                div()
                    .pt(px(10.0))
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .truncate()
                            .text_size(px(13.0))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(if selected {
                                colors().foreground
                            } else {
                                colors().muted
                            })
                            .child(family.label.clone()),
                    )
                    .when(selected, |label| {
                        label.child(
                            svg()
                                .path("chrome-icons/check.svg")
                                .size(px(15.0))
                                .flex_none()
                                .text_color(colors().accent),
                        )
                    }),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                this.set_theme_id(&theme_id, window, cx);
            }))
    }

    fn settings_theme_search(&self) -> Div {
        div()
            .w(px(200.0))
            .h(px(30.0))
            .px(px(10.0))
            .rounded(px(8.0))
            .border_1()
            .border_color(colors().border_subtle)
            .bg(foreground(0.04))
            .flex()
            .items_center()
            .gap(px(7.0))
            .child(
                svg()
                    .path("chrome-icons/search.svg")
                    .size(px(13.0))
                    .flex_none()
                    .text_color(colors().subtle),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .truncate()
                    .text_size(px(12.0))
                    .text_color(if self.theme_query.is_empty() {
                        colors().subtle
                    } else {
                        colors().foreground
                    })
                    .child(if self.theme_query.is_empty() {
                        "Filter themes…".to_string()
                    } else {
                        self.theme_query.clone()
                    }),
            )
    }

    pub(super) fn appearance_settings(
        &self,
        panel: Stateful<Div>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let system_dark = ThemeTone::from_window_appearance(window.appearance()) == ThemeTone::Dark;
        let preview_tone = theme::resolve_tone(self.appearance_mode(), system_dark);
        let width: f32 = window.bounds().size.width.into();
        let columns = if width - self.left_sidebar_width() >= 760.0 {
            3
        } else {
            2
        };
        let query = self.theme_query.trim().to_ascii_lowercase();
        let matches = |family: &&ThemeFamily| {
            query.is_empty()
                || family.label.to_ascii_lowercase().contains(&query)
                || family.id.to_ascii_lowercase().contains(&query)
        };
        let bundled: Vec<_> = theme::built_in_themes()
            .iter()
            .filter(matches)
            .cloned()
            .collect();
        let user: Vec<_> = theme::user_themes()
            .iter()
            .filter(matches)
            .cloned()
            .collect();
        panel
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(self.settings_section_heading(
                        "Color scheme",
                        "Follow your Mac or choose a light or dark appearance.",
                    ))
                    .child(self.appearance_mode_cards(cx)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_3()
                            .child(div().flex_1().child(self.settings_section_heading(
                                "Themes",
                                "Colors for the workspace, terminal and code.",
                            )))
                            .child(self.settings_theme_search()),
                    )
                    .when(bundled.is_empty() && user.is_empty(), |section| {
                        section.child(
                            div()
                                .py_6()
                                .text_size(px(13.0))
                                .text_color(colors().muted)
                                .child("No matching themes."),
                        )
                    })
                    .when(!bundled.is_empty(), |section| {
                        section.child(self.settings_theme_grid(&bundled, preview_tone, columns, cx))
                    })
                    .when(!user.is_empty(), |section| {
                        section
                            .child(
                                div()
                                    .pt_2()
                                    .text_size(px(12.0))
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(colors().subtle)
                                    .child("Your themes"),
                            )
                            .child(self.settings_theme_grid(&user, preview_tone, columns, cx))
                    })
                    .child(
                        div()
                            .pt_1()
                            .text_size(px(12.0))
                            .text_color(colors().subtle)
                            .child(format!(
                                "Add Warp YAML or Ghostty themes to {}.",
                                theme::user_themes_directory()
                                    .map(|path| path.display().to_string())
                                    .unwrap_or_else(|| "~/.vibra/themes".into())
                            )),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(self.settings_section_heading(
                        "Text",
                        "Adjust readability in terminals and code reviews.",
                    ))
                    .child(
                        settings_card()
                            .overflow_hidden()
                            .child(self.settings_font_row(
                                FontSizeRow {
                                    label: "Terminal text",
                                    description: "JetBrains Mono in all terminals.",
                                    size: self.settings.terminal_font_size,
                                    default:
                                        crate::infrastructure::settings::default_terminal_font_size(
                                        ),
                                    ids: [
                                        "settings-font-down",
                                        "settings-font-reset",
                                        "settings-font-up",
                                    ],
                                },
                                false,
                                cx,
                                |this, size, cx| this.set_terminal_font_size(size, cx),
                            ))
                            .child(self.settings_font_row(
                                FontSizeRow {
                                    label: "Diff text",
                                    description: "Code in reviews, independent of the terminal.",
                                    size: self.settings.diff_font_size,
                                    default:
                                        crate::infrastructure::settings::DEFAULT_DIFF_FONT_SIZE,
                                    ids: [
                                        "settings-diff-font-down",
                                        "settings-diff-font-reset",
                                        "settings-diff-font-up",
                                    ],
                                },
                                true,
                                cx,
                                |this, size, cx| this.set_diff_font_size(size, cx),
                            )),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(self.settings_section_heading(
                        "Panes",
                        "How the panes of a split tab sit together, and which one you are in.",
                    ))
                    .child(
                        settings_card()
                            .overflow_hidden()
                            .child(self.settings_toggle_row(
                                SettingsToggleRow {
                                    label: "Highlight active pane",
                                    description: "Outline the focused pane in the theme's accent.",
                                    enabled: self.settings.highlight_active_pane,
                                    divider: true,
                                    id: "settings-highlight-active-pane",
                                },
                                cx,
                                |this, _, cx| {
                                    let enabled = !this.settings.highlight_active_pane;
                                    this.set_highlight_active_pane(enabled, cx);
                                },
                            ))
                            .child(self.settings_toggle_row(
                                SettingsToggleRow {
                                    label: "Dim inactive panes",
                                    description: "Fade the other panes so the focused one stands out.",
                                    enabled: self.settings.dim_inactive_panes,
                                    divider: true,
                                    id: "settings-dim-inactive-panes",
                                },
                                cx,
                                |this, _, cx| {
                                    let enabled = !this.settings.dim_inactive_panes;
                                    this.set_dim_inactive_panes(enabled, cx);
                                },
                            ))
                            .child(self.settings_toggle_row(
                                SettingsToggleRow {
                                    label: "Compact splits",
                                    description: "Keep a split's panes on one card, divided by thin lines.",
                                    enabled: self.settings.compact_panes,
                                    divider: false,
                                    id: "settings-compact-panes",
                                },
                                cx,
                                |this, _, cx| {
                                    let enabled = !this.settings.compact_panes;
                                    this.set_compact_panes(enabled, cx);
                                },
                            )),
                    ),
            )
            .when(cfg!(target_os = "macos"), |panel| {
                panel.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .child(self.settings_section_heading(
                            "Window",
                            concat!(
                                "Choose how Vibra blends with your desktop. Glass frosts the ",
                                "window around your panes and lights the edges of cards and menus.",
                            ),
                        ))
                        .child(self.interface_style_cards(cx))
                        .when_some(self.interface_style_note(), |section, note| {
                            section.child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(colors().subtle)
                                    .child(note),
                            )
                        })
                        .child(
                            settings_card()
                                .overflow_hidden()
                                .child(self.settings_toggle_row(
                                    SettingsToggleRow {
                                        label: "Transparency",
                                        description: concat!(
                                            "Let your desktop show through the window in ",
                                            "dark themes. Turn it off for solid backgrounds.",
                                        ),
                                        enabled: self.settings.window_transparency,
                                        divider: self.settings.window_transparency,
                                        id: "settings-window-transparency",
                                    },
                                    cx,
                                    |this, window, cx| {
                                        let enabled = !this.settings.window_transparency;
                                        this.set_window_transparency(enabled, window, cx);
                                    },
                                ))
                                .when(self.settings.window_transparency, |card| {
                                    card.child(
                                        div()
                                            .min_h(px(64.0))
                                            .px(px(16.0))
                                            .py(px(12.0))
                                            .flex()
                                            .items_center()
                                            .gap(px(16.0))
                                            .child(settings_row_label(
                                                "Amount",
                                                "How much of the desktop shows through.",
                                            ))
                                            .child(self.transparency_slider(cx)),
                                    )
                                }),
                        ),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{point, size};

    #[test]
    fn the_slider_reads_its_level_from_where_the_knob_would_sit() {
        let bounds = Bounds::new(point(px(100.0), px(0.0)), size(px(SLIDER_WIDTH), px(20.0)));
        let inset = SLIDER_KNOB / 2.0;
        assert_eq!(slider_level_at(bounds, px(100.0 + inset)), 0.0);
        assert_eq!(
            slider_level_at(bounds, px(100.0 + SLIDER_WIDTH - inset)),
            1.0
        );
        assert_eq!(slider_level_at(bounds, px(100.0 + SLIDER_WIDTH / 2.0)), 0.5);
        // Past either end the level stays in range.
        assert_eq!(slider_level_at(bounds, px(0.0)), 0.0);
        assert_eq!(slider_level_at(bounds, px(1000.0)), 1.0);
    }
}
