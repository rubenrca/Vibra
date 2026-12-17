//! Flat, rounded tabs. Selection uses a quiet fill and a hairline so it
//! stays distinct from hover without a shadow on every control.

use gpui::{Div, Hsla, Rgba, Stateful, div, prelude::*, px};

use crate::ui::glass::{rim, rim_border};
use crate::ui::theme::{HOVER_LIFT, colors, floating_surface, lift, mix, surface_tint};

/// Radius for the smaller controls that also use the tab styling.
pub const TAB_RADIUS: f32 = crate::ui::theme::CONTROL_RADIUS;

/// The selected tab's fill over `surface`.
pub fn selected_fill(surface: Rgba) -> Hsla {
    floating_surface(lift(surface, 1.0))
}

/// An unselected tab under the pointer, partway to the lifted one.
fn hover_fill(surface: Rgba) -> Rgba {
    surface_tint(lift(surface, HOVER_LIFT), surface)
}

/// Gives `tab` the look for its state over `surface`, the color it sits
/// on. Callers keep its size in the strip, padding, and cursor.
pub fn lifted_tab(tab: Stateful<Div>, selected: bool, surface: Rgba, height: f32) -> Stateful<Div> {
    let radius = if height < 28.0 {
        crate::ui::theme::SMALL_CONTROL_RADIUS
    } else {
        TAB_RADIUS
    };
    let tab = tab
        .h(px(height))
        .flex()
        .items_center()
        .rounded(px(radius))
        .border_1()
        .border_color(gpui::transparent_black());
    if selected {
        tab.relative()
            .bg(selected_fill(surface))
            .border_color(rim_border(colors().border_subtle))
            .text_color(colors().foreground)
            // In Glass the lifted tab's edge catches the light.
            .child(rim(radius, 1.0))
    } else {
        let hover = hover_fill(surface);
        tab.text_color(colors().muted)
            .hover(move |tab| tab.bg(hover).text_color(colors().foreground))
    }
}

/// The recessed track that holds a segmented control's tabs.
pub fn track(surface: Rgba) -> Div {
    div()
        .flex_none()
        .flex()
        .items_center()
        .p(px(2.0))
        .gap(px(2.0))
        .rounded(px(TAB_RADIUS))
        .bg(surface_tint(
            mix(surface, colors().foreground, 0.05),
            surface,
        ))
}
