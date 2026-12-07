//! The light a glass edge catches. In the Glass style, cards, the selected
//! tab, menus, and dialogs carry a rim that is brightest where light from
//! above and to the left meets them, with a fainter glint on the opposite
//! corner, as glass catches light at its edges.

use gpui::{
    Bounds, Path, PathBuilder, Pixels, Rgba, Window, canvas, linear_color_stop, linear_gradient,
    point, prelude::*, px,
};

use crate::ui::theme::{colors, glass};

/// Direction light falls on the rim, as a CSS gradient angle: from the top
/// left toward the bottom right.
const LIGHT_ANGLE: f32 = 155.0;
/// The key light at its brightest, and how far along the rim it fades out.
const KEY_ALPHA: f32 = 0.14;
const KEY_REACH: f32 = 0.4;
/// The glint the light leaves on the far corner.
const GLINT_ALPHA: f32 = 0.05;
const GLINT_REACH: f32 = 0.32;
const RIM_WIDTH: f32 = 1.0;

/// A lit rim for a rounded shape with corner `radius`, in the Glass style
/// only. Make it the shape's first child: its children then paint over it
/// only inside the border, and the rim lies on the border itself (`border` is
/// the shape's border width, 0.0 without one). Nothing is drawn in Classic.
///
/// A shape with a border must take its color from [`rim_border`]: GPUI clips
/// the children of a shape that hides its overflow to the inside of a
/// visible border, which would hide the rim. In Glass the border is left
/// clear and the rim draws the outline in its place.
pub fn rim(radius: f32, border: f32) -> impl IntoElement {
    rim_when(glass(), radius, border)
}

/// The border color for a shape that carries a [`rim`]: `color` in Classic,
/// clear in Glass, where the rim draws the outline.
pub fn rim_border(color: Rgba) -> Rgba {
    if glass() {
        Rgba { a: 0.0, ..color }
    } else {
        color
    }
}

/// The Glass rim whatever the style in effect, for previews of it.
pub fn preview_rim(radius: f32, border: f32) -> impl IntoElement {
    rim_when(true, radius, border)
}

fn rim_when(lit: bool, radius: f32, border: f32) -> impl IntoElement {
    // The outline the border would have drawn, when there is one.
    let outline = (border > 0.0).then(|| colors().border_subtle);
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            if lit {
                paint_rim(bounds, px(radius), outline, window);
            }
        },
    )
    .absolute()
    .top(px(-border))
    .left(px(-border))
    .right(px(-border))
    .bottom(px(-border))
}

fn paint_rim(bounds: Bounds<Pixels>, radius: Pixels, outline: Option<Rgba>, window: &mut Window) {
    let white = |alpha: f32| Rgba {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: alpha,
    };
    if let Some(outline) = outline
        && let Some(path) = rounded_outline(bounds, radius, px(RIM_WIDTH))
    {
        window.paint_path(path, outline);
    }
    if let Some(key) = rounded_outline(bounds, radius, px(RIM_WIDTH)) {
        window.paint_path(
            key,
            linear_gradient(
                LIGHT_ANGLE,
                linear_color_stop(white(KEY_ALPHA), 0.0),
                linear_color_stop(white(0.0), KEY_REACH),
            ),
        );
    }
    if let Some(glint) = rounded_outline(bounds, radius, px(RIM_WIDTH)) {
        window.paint_path(
            glint,
            linear_gradient(
                LIGHT_ANGLE + 180.0,
                linear_color_stop(white(GLINT_ALPHA), 0.0),
                linear_color_stop(white(0.0), GLINT_REACH),
            ),
        );
    }
}

/// A `width` stroke just inside `bounds`, following corners of `radius`.
/// `None` when the shape is too small to draw.
fn rounded_outline(bounds: Bounds<Pixels>, radius: Pixels, width: Pixels) -> Option<Path<Pixels>> {
    let half = width / 2.0;
    let (left, right) = (bounds.left() + half, bounds.right() - half);
    let (top, bottom) = (bounds.top() + half, bounds.bottom() - half);
    if right - left <= width || bottom - top <= width {
        return None;
    }
    let radius = (radius - half)
        .max(px(0.0))
        .min((right - left) / 2.0)
        .min((bottom - top) / 2.0);
    let corner = point(radius, radius);
    let mut path = PathBuilder::stroke(width);
    path.move_to(point(left + radius, top));
    path.line_to(point(right - radius, top));
    path.arc_to(corner, px(0.0), false, true, point(right, top + radius));
    path.line_to(point(right, bottom - radius));
    path.arc_to(corner, px(0.0), false, true, point(right - radius, bottom));
    path.line_to(point(left + radius, bottom));
    path.arc_to(corner, px(0.0), false, true, point(left, bottom - radius));
    path.line_to(point(left, top + radius));
    path.arc_to(corner, px(0.0), false, true, point(left + radius, top));
    path.close();
    path.build().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::size;

    #[test]
    fn outlines_fit_any_shape_and_skip_empty_ones() {
        let shape = |width: f32, height: f32| {
            Bounds::new(point(px(10.0), px(20.0)), size(px(width), px(height)))
        };
        assert!(rounded_outline(shape(200.0, 120.0), px(10.0), px(1.0)).is_some());
        // A radius larger than the shape becomes a capsule instead of failing.
        assert!(rounded_outline(shape(40.0, 12.0), px(30.0), px(1.0)).is_some());
        assert!(rounded_outline(shape(40.0, 12.0), px(0.0), px(1.0)).is_some());
        assert!(rounded_outline(shape(0.0, 0.0), px(10.0), px(1.0)).is_none());
        assert!(rounded_outline(shape(1.0, 40.0), px(10.0), px(1.0)).is_none());
    }
}
