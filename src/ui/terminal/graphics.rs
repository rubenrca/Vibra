//! Paint terminal images in the same coordinate system and order as cells.
//! Keep one texture per generation regardless of the number of placements.
use super::*;
use crate::ports::terminal::TerminalImage;
use gpui::{ContentMask, Corners, RenderImage, point, size};

#[derive(Clone, Default)]
pub(super) struct Textures {
    loaded: HashMap<u64, Arc<RenderImage>>,
    regions: Vec<(Bounds<Pixels>, u64)>,
}

pub(super) struct Placed {
    image: Arc<RenderImage>,
    layer: u32,
    full: Bounds<Pixels>,
    clip: Bounds<Pixels>,
}

#[derive(Default)]
pub(super) struct Images {
    placements: Vec<Placed>,
    retired: Vec<Arc<RenderImage>>,
}

fn geometry(
    image: &TerminalImage,
    bounds: Bounds<Pixels>,
    cell: Pixels,
    line: Pixels,
) -> Option<(Bounds<Pixels>, Bounds<Pixels>)> {
    // The PTY works with integer pixels per cell. The live window and drag
    // thumbnails can use fractional points, with a different scale per axis.
    let sx = cell / image.cell[0].max(1) as f32;
    let sy = line / image.cell[1].max(1) as f32;
    let left = bounds.left() + cell * image.column as f32 + sx * image.offset[0] as f32;
    let top = bounds.top() + line * image.row as f32 + sy * image.offset[1] as f32;
    let width = sx * image.size[0] as f32;
    let height = sy * image.size[1] as f32;
    let clip = bounds.intersect(&Bounds::new(point(left, top), size(width, height)));
    if clip.size.width <= px(0.) || clip.size.height <= px(0.) {
        return None;
    }
    let [x, y, w, h] = image.source;
    let dx = width / w.max(1) as f32;
    let dy = height / h.max(1) as f32;
    let size = size(
        dx * image.bitmap.width as f32,
        dy * image.bitmap.height as f32,
    );
    // Do not submit extreme geometry to Metal for degenerate escape sequences.
    if size.width > px(1_000_000.) || size.height > px(1_000_000.) {
        return None;
    }
    let origin = point(left - dx * x as f32, top - dy * y as f32);
    Some((Bounds::new(origin, size), clip))
}

impl Textures {
    pub(super) fn at(&self, point: gpui::Point<Pixels>) -> Option<Arc<RenderImage>> {
        let (_, id) = self
            .regions
            .iter()
            .rev()
            .find(|(clip, _)| clip.contains(&point))?;
        self.loaded.get(id).cloned()
    }

    pub(super) fn generations(&self) -> Vec<u64> {
        self.loaded.keys().copied().collect()
    }

    pub(super) fn for_frame(
        &mut self,
        snapshot: &TerminalSnapshot,
        bounds: Bounds<Pixels>,
        cell: Pixels,
        line: Pixels,
    ) -> Images {
        if snapshot.images.is_empty() && self.loaded.is_empty() {
            return Images::default();
        }
        self.regions.clear();
        let mut old = std::mem::take(&mut self.loaded);
        let mut placements = Vec::new();
        for image in &snapshot.images {
            let Some((full, clip)) = geometry(image, bounds, cell, line) else {
                continue;
            };
            let bitmap = &image.bitmap;
            let texture = self.loaded.entry(bitmap.generation).or_insert_with(|| {
                old.remove(&bitmap.generation).unwrap_or_else(|| {
                    let bgra = image::RgbaImage::from_raw(
                        bitmap.width,
                        bitmap.height,
                        bitmap.pixels.clone(),
                    )
                    .expect("terminal bitmap validated during decoding");
                    Arc::new(RenderImage::new([image::Frame::new(bgra)]))
                })
            });
            self.regions.push((clip, bitmap.generation));
            placements.push(Placed {
                image: texture.clone(),
                layer: image.layer,
                full,
                clip,
            });
        }
        Images {
            placements,
            retired: old.into_values().collect(),
        }
    }

    pub(super) fn release(&mut self, cx: &mut App) {
        for (_, image) in self.loaded.drain() {
            cx.drop_image(image, None);
        }
    }
}

impl Images {
    pub(super) fn paint(&self, layer: u32, window: &mut Window) {
        for placement in &self.placements {
            if placement.layer == layer {
                window.with_content_mask(
                    Some(ContentMask {
                        bounds: placement.clip,
                    }),
                    |window| {
                        let _ = window.paint_image(
                            placement.full,
                            Corners::default(),
                            placement.image.clone(),
                            0,
                            false,
                        );
                    },
                );
            }
        }
    }

    pub(super) fn retire(&mut self, window: &mut Window, cx: &mut App) {
        for image in self.retired.drain(..) {
            cx.drop_image(image, Some(window));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::terminal::TerminalBitmap;

    fn placement() -> TerminalImage {
        TerminalImage {
            bitmap: Arc::new(TerminalBitmap {
                generation: 1,
                width: 16,
                height: 8,
                pixels: vec![0; 16 * 8 * 4],
            }),
            layer: 2,
            z: 0,
            column: 3,
            row: -1,
            offset: [2, 0],
            size: [32, 36],
            cell: [8, 18],
            source: [4, 2, 8, 4],
        }
    }

    #[test]
    fn a_partially_scrolled_crop_is_clipped_in_pane_coordinates() {
        let mut placement = placement();
        let bounds = Bounds::new(point(px(12.), px(6.)), size(px(100.), px(60.)));
        let (full, clip) = geometry(&placement, bounds, px(4.), px(9.)).unwrap();
        assert_eq!(clip.origin, point(px(25.), px(6.)));
        assert_eq!(clip.size, size(px(16.), px(9.)));
        assert_eq!(full.origin, point(px(17.), px(-12.)));
        assert_eq!(full.size, size(px(32.), px(36.)));
        placement.column = 60;
        assert!(geometry(&placement, bounds, px(4.), px(9.)).is_none());
    }

    #[test]
    fn repeated_placements_reuse_one_texture_and_retire_it_once() {
        let mut images = Textures::default();
        let mut frame = TerminalSnapshot {
            images: vec![placement(), placement()],
            ..Default::default()
        };
        let bounds = Bounds::new(point(px(12.), px(6.)), size(px(100.), px(60.)));
        let first = images.for_frame(&frame, bounds, px(4.), px(9.));
        assert_eq!(first.placements.len(), 2);
        let second = images.for_frame(&frame, bounds, px(8.), px(18.));
        assert!(Arc::ptr_eq(
            &first.placements[0].image,
            &second.placements[1].image
        ));
        assert!(second.retired.is_empty());
        frame.images.clear();
        let erased = images.for_frame(&frame, bounds, px(8.), px(18.));
        assert_eq!(erased.retired.len(), 1);
    }
}
