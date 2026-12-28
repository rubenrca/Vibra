//! Convert an explicitly supplied bitmap into an offline reference. Decode
//! the bounded first frame, apply orientation and drop metadata and paths.
use super::MAX_BYTES;
use crate::infrastructure::images;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use image::{DynamicImage, ImageFormat, codecs::jpeg::JpegEncoder};
use std::io::Cursor;

const TEMPLATE: &str = include_str!("reference_image.html");

fn pack(image: &DynamicImage, jpeg: bool) -> Option<String> {
    let mut data = Cursor::new(Vec::new());
    let mime = if jpeg {
        JpegEncoder::new_with_quality(&mut data, 88)
            .encode_image(&image.to_rgb8())
            .ok()?;
        "jpeg"
    } else {
        image.write_to(&mut data, ImageFormat::Png).ok()?;
        "png"
    };
    let bytes = data.into_inner();
    if bytes.len().div_ceil(3) * 4 + TEMPLATE.len() > MAX_BYTES {
        return None;
    }
    Some(
        TEMPLATE
            .replace("__WIDTH__", &image.width().to_string())
            .replace("__TYPE__", mime)
            .replace("__BYTES__", &STANDARD.encode(&bytes)),
    )
}

pub fn image_fragment(bytes: &[u8]) -> Option<String> {
    let format = image::guess_format(bytes).ok()?;
    if !matches!(
        format,
        ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP
    ) {
        return None;
    }
    let mut image = images::decode(bytes, format, false)?;
    if image.width() > 2048 || image.height() > 6000 {
        image = image.thumbnail(2048, 6000);
    }
    let opaque = !image.color().has_alpha() || image.to_rgba8().pixels().all(|p| p.0[3] == 255);
    // Try a lossless copy for interface details. Use JPEG for opaque
    // photos or shrink a transparent image to fit the publication limit.
    if opaque
        && format != ImageFormat::Jpeg
        && let Some(fragment) = pack(&image, false)
    {
        return Some(fragment);
    }
    for _ in 0..6 {
        if let Some(fragment) = pack(&image, opaque) {
            return Some(fragment);
        }
        image = image.thumbnail(
            (image.width() * 2 / 3).max(1),
            (image.height() * 2 / 3).max(1),
        );
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reference_only_uses_pixels_from_a_supported_bitmap() {
        let mut png = Cursor::new(Vec::new());
        DynamicImage::new_rgba8(512, 64)
            .write_to(&mut png, ImageFormat::Png)
            .unwrap();
        let mut raw = png.into_inner();
        raw.extend_from_slice(b"PRIVATE");
        let html = image_fragment(&raw).unwrap();
        assert!(html.contains(r#"data-vibra-width="512""#));
        let payload = html
            .split_once("data:image/png;base64,")
            .unwrap()
            .1
            .split('"')
            .next()
            .unwrap();
        let packed = STANDARD.decode(payload).unwrap();
        assert!(!packed.ends_with(b"PRIVATE"));
        assert_eq!(image::load_from_memory(&packed).unwrap().height(), 64);
        for invalid in [b"<svg/>".as_slice(), &raw[..16], b"file:///tmp/example.png"] {
            assert!(image_fragment(invalid).is_none());
        }
    }
}
