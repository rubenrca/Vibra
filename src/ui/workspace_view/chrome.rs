use std::path::Path;

use gpui::{Div, SharedString, Stateful, div, prelude::*, px, svg};

use crate::domain::workspace::WorkspaceSplitAxis;
use crate::ui::glass::{rim, rim_border};
use crate::ui::menu::{menu_border, menu_surface};
use crate::ui::theme::{card_surface, colors, frame_hover};

/// Corner radius of the window itself on macOS 26. Whatever sits in one of its
/// corners shares the corner's center (concentric corners): its radius is
/// this minus its inset, so the gap to the window's edge stays even all the
/// way around the curve instead of pinching at the diagonal.
pub(crate) const WINDOW_CORNER_RADIUS: f32 = 16.0;
/// Room between floating cards, and between a card and the window edge.
pub(crate) const PANEL_GAP: f32 = 6.0;
/// Corner radius of the cards that hold panes and reviews, concentric with the
/// window's corners when a card reaches one.
pub(crate) const CARD_RADIUS: f32 = WINDOW_CORNER_RADIUS - PANEL_GAP;
/// Space rows, agent cards, drag previews and tabs use the same corners.
pub(crate) const SIDEBAR_ROW_RADIUS: f32 = crate::ui::theme::CONTROL_RADIUS;
/// Horizontal inset of sidebar rows inside the panel.
pub(crate) const SIDEBAR_ROW_INSET: f32 = 10.0;
pub(crate) const SIDEBAR_CONTROL_SIZE: f32 = 16.0;

/// Makes text beside a space's name give way first: it truncates down to
/// nothing before the name, which only then ends in an ellipsis, loses a letter.
pub(crate) fn yield_to_space_name(text: Div) -> Div {
    let mut text = text.min_w(px(0.0)).truncate();
    text.style().flex_shrink = Some(1000.0);
    text
}

pub(crate) fn sidebar_row_width(panel_width: f32) -> f32 {
    panel_width - 2.0 * SIDEBAR_ROW_INSET
}

pub(crate) fn icon_button(
    id: impl Into<SharedString>,
    icon: &'static str,
    size: f32,
    enabled: bool,
) -> Stateful<Div> {
    div()
        .id(id.into())
        .size(px(size))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(5.0))
        .child(svg().path(icon).size(px(14.0)).text_color(if enabled {
            colors().muted
        } else {
            colors().subtle
        }))
}

/// A card floating on the frame: rounded, outlined, and filled with `fill`.
/// Children tint relative to `fill`. In Glass its edge catches the light.
pub(crate) fn card(fill: gpui::Rgba) -> Div {
    div()
        .relative()
        .overflow_hidden()
        .rounded(px(CARD_RADIUS))
        .border_1()
        .border_color(rim_border(colors().border_subtle))
        .bg(card_surface(fill))
        .child(rim(CARD_RADIUS, 1.0))
}

/// The frame between two cards doubles as their resize target.
pub(crate) fn split_gutter(id: impl Into<SharedString>, axis: WorkspaceSplitAxis) -> Stateful<Div> {
    div()
        .id(id.into())
        .flex_none()
        .rounded(px(PANEL_GAP / 2.0))
        .hover(|divider| divider.bg(frame_hover()))
        .when(axis == WorkspaceSplitAxis::Horizontal, |divider| {
            divider.w(px(PANEL_GAP)).h_full().cursor_ew_resize()
        })
        .when(axis == WorkspaceSplitAxis::Vertical, |divider| {
            divider.h(px(PANEL_GAP)).w_full().cursor_ns_resize()
        })
}

pub(crate) fn is_generic_tab_title(title: &str) -> bool {
    let title = title.trim();
    if title.is_empty() {
        return true;
    }
    let head = title
        .split([' ', '—', '–', '-', ':'])
        .find(|part| !part.is_empty())
        .unwrap_or(title);
    matches!(
        head,
        "Terminal"
            | "terminal"
            | "zsh"
            | "bash"
            | "fish"
            | "sh"
            | "nu"
            | "dash"
            | "login"
            | "pwsh"
            | "ksh"
    )
}

pub(crate) fn title_path_suffix(title: &str) -> Option<&str> {
    let title = title.trim();
    if title.starts_with('/') || title == "~" || title.starts_with("~/") {
        return Some(title);
    }
    title
        .split_once(':')
        .filter(|(prefix, _)| prefix.contains('@') || is_generic_tab_title(prefix))
        .map(|(_, rest)| rest.trim())
        .filter(|rest| rest.starts_with('/') || rest.starts_with('~'))
}

/// Trim an OSC title without throwing away the command arguments that distinguish panes.
pub(crate) fn compact_chrome_label(label: &str, max_chars: usize) -> String {
    let label = label.split_whitespace().collect::<Vec<_>>().join(" ");
    if label.chars().count() <= max_chars {
        return label;
    }
    let visible = max_chars.saturating_sub(1);
    format!("{}…", label.chars().take(visible).collect::<String>())
}

/// A meaningful live command from OSC, excluding shell-only and prompt-path titles.
pub(crate) fn live_command_title(title: Option<&str>) -> Option<String> {
    let title = title?.trim();
    if title.is_empty() || is_generic_tab_title(title) || title_path_suffix(title).is_some() {
        return None;
    }
    Some(title.split_whitespace().collect::<Vec<_>>().join(" "))
}

/// Compact tab label: alias first, then the complete live command, then the directory.
pub(crate) fn tab_display_title(
    alias: Option<&str>,
    title: Option<&str>,
    working_directory: Option<&str>,
    index: usize,
) -> String {
    if let Some(alias) = alias.map(str::trim).filter(|alias| !alias.is_empty()) {
        return alias.to_owned();
    }
    if let Some(command) = live_command_title(title) {
        return command;
    }
    if let Some(path) = working_directory {
        let name = directory_basename(path);
        if name != "—" {
            return name;
        }
    }
    // OSC prompt titles may lag behind `cd`; the live cwd above is authoritative.
    if let Some(path) = title.and_then(title_path_suffix) {
        let name = directory_basename(path);
        if name != "—" {
            return name;
        }
    }
    format!("Terminal {}", index + 1)
}

/// Secondary pane-header label. Commands keep the cwd visible; aliases keep both command and cwd.
pub(crate) fn pane_detail_title(
    alias: Option<&str>,
    title: Option<&str>,
    working_directory: Option<&str>,
    home: Option<&Path>,
) -> Option<String> {
    let command = live_command_title(title).map(|command| compact_chrome_label(&command, 42));
    let path = working_directory
        .map(|path| format_sidebar_path(path, home))
        .filter(|path| path != "—");
    match (
        alias.map(str::trim).filter(|alias| !alias.is_empty()),
        command,
        path,
    ) {
        (Some(_), Some(command), Some(path)) => Some(format!("{command}  ·  {path}")),
        (Some(_), Some(command), None) => Some(command),
        (_, _, Some(path)) => Some(path),
        _ => None,
    }
}

/// Directory basename for chrome labels (`/Users/me/Dev/Vibra` → `Vibra`).
pub(crate) fn directory_basename(path: &str) -> String {
    let path = path.trim().trim_end_matches(['/', '\\']);
    if path.is_empty() {
        return "—".to_owned();
    }
    Path::new(path)
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| path.to_owned())
}

/// Short path for sidebar tabs: `~/…`, and collapse long intermediate segments.
pub(crate) fn format_sidebar_path(path: &str, home: Option<&Path>) -> String {
    let path = path.trim();
    if path.is_empty() {
        return "—".to_owned();
    }
    let display = if let Some(home) = home {
        let home_str = home.to_string_lossy();
        if path == home_str.as_ref() {
            "~".to_owned()
        } else if let Some(rest) = path
            .strip_prefix(home_str.as_ref())
            .and_then(|rest| rest.strip_prefix('/').or_else(|| rest.strip_prefix('\\')))
        {
            format!("~/{rest}")
        } else {
            path.to_owned()
        }
    } else {
        path.to_owned()
    };

    let components: Vec<&str> = display
        .split(['/', '\\'])
        .filter(|part| !part.is_empty())
        .collect();
    if components.len() <= 3 {
        return display;
    }
    // Keep root marker + last two segments: ~/…/src/app
    let head = components[0];
    let tail = &components[components.len() - 2..];
    if head == "~" {
        format!("~/…/{}/{}", tail[0], tail[1])
    } else if display.starts_with('/') {
        format!("/…/{}/{}", tail[0], tail[1])
    } else {
        format!("…/{}/{}", tail[0], tail[1])
    }
}

/// Smooth ease-out for sidebar width (`t` in `0.0..=1.0`).
pub(crate) fn ease_out_cubic(t: f32) -> f32 {
    let inv = 1.0 - t;
    1.0 - inv * inv * inv
}

/// Outer clip + inner full-width column so sidebar content does not reflow while animating.
/// Sidebars sit on the frame itself, so they paint no fill or separator of their own.
pub(crate) fn clipped_width_panel(width: f32, full_width: f32, content: impl IntoElement) -> Div {
    div()
        .w(px(width))
        .h_full()
        .flex_none()
        .relative()
        .overflow_hidden()
        .child(
            div()
                .w(px(full_width))
                .h_full()
                .flex()
                .flex_col()
                .overflow_hidden()
                .child(content),
        )
}

struct SidebarTooltip(SharedString);

impl gpui::Render for SidebarTooltip {
    fn render(&mut self, _: &mut gpui::Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        // "Label · ⌘K" draws the shortcut quieter than the label.
        let (label, shortcut) = match self.0.rsplit_once(" · ") {
            Some((label, shortcut)) => (label.to_owned(), Some(shortcut.to_owned())),
            None => (self.0.to_string(), None),
        };
        div()
            .max_w(px(420.0))
            .px(px(8.0))
            .py(px(5.0))
            .flex()
            .items_center()
            .gap(px(8.0))
            .rounded(px(7.0))
            .bg(menu_surface())
            .border_1()
            .border_color(menu_border())
            .shadow_md()
            .text_size(px(12.0))
            .text_color(colors().foreground)
            .child(label)
            .when_some(shortcut, |tooltip, shortcut| {
                tooltip.child(div().text_color(colors().subtle).child(shortcut))
            })
    }
}

pub(crate) fn sidebar_tooltip(label: impl Into<SharedString>, cx: &mut gpui::App) -> gpui::AnyView {
    cx.new(|_| SidebarTooltip(label.into())).into()
}

/// Repository and Activity share the inspector's underline, type and hit area.
pub(super) fn tool_header(tool: super::ToolTab, available: f32) -> Div {
    div()
        .debug_selector(|| "tool-header".into())
        .w_full()
        .flex_none()
        .h(px(crate::ui::theme::TOOL_HEADER_HEIGHT))
        .flex()
        .items_center()
        .px(px(if available < 440.0 { 8.0 } else { 14.0 }))
        .gap(px(8.0))
        .border_b_1()
        .border_color(colors().border_subtle)
        .when(available >= 556.0, |bar| {
            bar.child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .pr(px(8.0))
                    .child(
                        svg()
                            .path(tool.icon())
                            .size(px(15.0))
                            .text_color(colors().muted),
                    )
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(colors().foreground)
                            .child(tool.label()),
                    ),
            )
            .child(
                div()
                    .w(px(1.0))
                    .h(px(15.0))
                    .mr(px(7.0))
                    .bg(colors().border_subtle),
            )
        })
}

/// The border never participates in measurement. Changing the selection
/// cannot move the group or an adjacent button.
pub(super) fn navigation_tab(
    id: &'static str,
    label: &'static str,
    icon: Option<&'static str>,
    selected: bool,
) -> Stateful<Div> {
    let tint = if selected {
        colors().foreground
    } else {
        colors().muted
    };
    div()
        .id(id)
        .debug_selector(move || id.into())
        .group("navigation-tab")
        .relative()
        .h_full()
        .px(px(5.0))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.0))
        .cursor_pointer()
        .text_color(tint)
        .text_size(px(12.5))
        .font_weight(gpui::FontWeight::MEDIUM)
        .hover(|tab| tab.text_color(colors().foreground))
        .when_some(icon, |tab, icon| {
            tab.child(
                svg()
                    .path(icon)
                    .size(px(14.0))
                    .flex_none()
                    .text_color(tint)
                    .group_hover("navigation-tab", |i| i.text_color(colors().foreground)),
            )
        })
        .child(label)
        .when(selected, |tab| {
            tab.child(
                div()
                    .absolute()
                    .bottom(px(-1.0))
                    .left_0()
                    .right_0()
                    .h(px(2.0))
                    .rounded(px(1.0))
                    .bg(colors().foreground),
            )
        })
}
