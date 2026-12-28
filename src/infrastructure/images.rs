//! Decode only a bounded first frame. A terminal preview must never expand
//! an animated file into an unbounded set of GPU textures.
use std::{
    fs::OpenOptions,
    io::{Cursor, Read},
    os::unix::fs::OpenOptionsExt,
    path::Path,
};

use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits, RgbaImage};

pub const MAX_FILE_BYTES: usize = 32 * 1024 * 1024;
const PREVIEW_EDGE: u32 = 1024;

pub(super) fn decode(
    bytes: &[u8],
    format: ImageFormat,
    for_terminal: bool,
) -> Option<DynamicImage> {
    if bytes.len() > MAX_FILE_BYTES {
        return None;
    }
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = Limits::default();
    let edge = if for_terminal { 8192 } else { 16384 };
    limits.max_image_width = Some(edge);
    limits.max_image_height = Some(edge);
    let max = if for_terminal { 32 } else { 128 } * 1024 * 1024;
    limits.max_alloc = Some(max);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().ok()?;
    let (width, height) = decoder.dimensions();
    if width == 0
        || height == 0
        || u64::from(width) * u64::from(height) * 4 > max
        || decoder.total_bytes() > max
    {
        return None;
    }
    let orientation = (!for_terminal)
        .then(|| decoder.orientation().ok())
        .flatten();
    let mut image = DynamicImage::from_decoder(decoder).ok()?;
    if let Some(orientation) = orientation {
        image.apply_orientation(orientation);
    }
    Some(image)
}

pub(super) fn terminal_png(bytes: &[u8]) -> Option<RgbaImage> {
    decode(bytes, ImageFormat::Png, true).map(DynamicImage::into_rgba8)
}

pub fn preview_path(path: &Path) -> bool {
    matches!(
        ImageFormat::from_path(path),
        Ok(ImageFormat::Png
            | ImageFormat::Jpeg
            | ImageFormat::Tiff
            | ImageFormat::Gif
            | ImageFormat::WebP
            | ImageFormat::Bmp)
    )
}

/// Called only for an explicit drag from the Finder or Explorer. Never
/// interpret a filename printed by a process as permission to read it.
pub fn dropped_bytes(path: &Path) -> Option<Vec<u8>> {
    if !preview_path(path) {
        return None;
    }
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
        .open(path)
        .ok()?;
    let metadata = file.metadata().ok()?;
    if !metadata.is_file() || metadata.len() > MAX_FILE_BYTES as u64 {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(MAX_FILE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() <= MAX_FILE_BYTES).then_some(bytes)
}

pub fn preview(bytes: &[u8]) -> Option<RgbaImage> {
    let format = image::guess_format(bytes).ok()?;
    if !matches!(
        format,
        ImageFormat::Png
            | ImageFormat::Jpeg
            | ImageFormat::Tiff
            | ImageFormat::Gif
            | ImageFormat::WebP
            | ImageFormat::Bmp
    ) {
        return None;
    }
    let image = decode(bytes, format, false)?;
    let mut pixels = if image.width().max(image.height()) > PREVIEW_EDGE {
        image.thumbnail(PREVIEW_EDGE, PREVIEW_EDGE)
    } else {
        image
    }
    .into_rgba8();
    // GPUI's render images use BGRA.
    for pixel in pixels.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Some(pixels)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example(width: u32, height: u32, format: ImageFormat) -> Vec<u8> {
        let mut bytes = Cursor::new(Vec::new());
        RgbaImage::from_pixel(width, height, image::Rgba([240, 31, 71, 255]))
            .write_to(&mut bytes, format)
            .unwrap();
        bytes.into_inner()
    }

    #[test]
    fn clipboard_tiff_and_png_have_the_same_colors_and_stay_within_bounds() {
        for format in [ImageFormat::Tiff, ImageFormat::Png] {
            let bytes = example(2, 3, format);
            let image = preview(&bytes).unwrap();
            assert_eq!(image.dimensions(), (2, 3));
            assert_eq!(image.get_pixel(0, 0).0, [71, 31, 240, 255]);
            if format == ImageFormat::Png {
                let pixels = terminal_png(&bytes).unwrap();
                assert_eq!(pixels.get_pixel(0, 0).0, [240, 31, 71, 255]);
            }
        }
        let large = example(2048, 512, ImageFormat::Png);
        assert_eq!(preview(&large).unwrap().dimensions(), (1024, 256));
    }

    #[test]
    fn invalid_or_oversize_images_do_not_replace_terminal_input() {
        let bytes = example(16385, 1, ImageFormat::Png);
        assert!(preview(&bytes).is_none());
        assert!(terminal_png(&bytes).is_none());
        for bad in [b"".as_slice(), b"<svg/>", &bytes[..18], b"not an image"] {
            assert!(preview(bad).is_none());
            assert!(terminal_png(bad).is_none());
        }
    }

    #[test]
    fn file_preview_requires_a_bounded_regular_image_and_never_follows_links() {
        use std::{fs, os::unix::fs::symlink};
        let dir = std::env::temp_dir().join(format!("vibra-input-{}.png", uuid::Uuid::new_v4()));
        fs::create_dir(&dir).unwrap();
        let image = dir.join("some picture.PNG");
        let bytes = example(2, 2, ImageFormat::Png);
        fs::write(&image, &bytes).unwrap();
        let link = dir.join("shortcut.png");
        symlink(&image, &link).unwrap();
        assert_eq!(dropped_bytes(&image).as_ref(), Some(&bytes));
        assert!(dropped_bytes(&dir).is_none());
        assert!(dropped_bytes(&link).is_none());
        assert!(dropped_bytes(&dir.join("gone.gif")).is_none());
        fs::File::create(&image)
            .unwrap()
            .set_len(MAX_FILE_BYTES as u64 + 1)
            .unwrap();
        assert!(dropped_bytes(&image).is_none());
        fs::remove_dir_all(dir).unwrap();
    }
}
