//! Kitty graphics are decoded by libghostty-vt. Its render state resolves
//! scrollback, placement ids, source crops and Unicode placeholders for us.
use super::engine::Engine;
use crate::ports::terminal::{TerminalBitmap, TerminalImage};
use std::{
    collections::HashMap,
    ffi::c_void,
    sync::{Arc, Once},
};

#[repr(C)]
struct Image {
    generation: u64,
    layer: u32,
    z: i32,
    column: i32,
    row: i32,
    offset: [u32; 2],
    size: [u32; 2],
    source: [u32; 4],
    width: u32,
    height: u32,
    format: u32,
}

unsafe extern "C" {
    fn vg_install_png_decoder(decoder: unsafe extern "C" fn(*const u8, usize, *mut c_void) -> bool);
    fn vg_png_pixels(
        target: *mut c_void,
        width: u32,
        height: u32,
        pixels: *const u8,
        len: usize,
    ) -> bool;
    fn vg_images(
        terminal: *mut c_void,
        callback: unsafe extern "C" fn(*mut c_void, *const Image, *const u8, usize),
        userdata: *mut c_void,
    );
}

pub(super) fn install_decoder() {
    static INSTALL: Once = Once::new();
    // The sys interface is process-wide. Never replace it while another
    // terminal could be in a VT write.
    INSTALL.call_once(|| unsafe { vg_install_png_decoder(decode_png) });
}

unsafe extern "C" fn decode_png(bytes: *const u8, len: usize, out: *mut c_void) -> bool {
    if bytes.is_null() || out.is_null() || len > crate::infrastructure::images::MAX_FILE_BYTES {
        return false;
    }
    // libghostty owns the input until this call returns, and requires
    // ownership of the exact allocation from its supplied allocator.
    let source = unsafe { std::slice::from_raw_parts(bytes, len) };
    let Ok(Some(image)) =
        std::panic::catch_unwind(|| crate::infrastructure::images::terminal_png(source))
    else {
        return false;
    };
    unsafe {
        vg_png_pixels(
            out,
            image.width(),
            image.height(),
            image.as_raw().as_ptr(),
            image.as_raw().len(),
        )
    }
}

struct Frame {
    cache: HashMap<u64, Arc<TerminalBitmap>>,
    images: Vec<TerminalImage>,
    cell: [u32; 2],
    remaining: usize,
}

fn bitmap(info: &Image, data: &[u8], remaining: &mut usize) -> Option<Arc<TerminalBitmap>> {
    let channels = match info.format {
        0 => 3, // RGB
        1 => 4, // RGBA
        3 => 2, // gray with alpha
        4 => 1, // gray
        _ => return None,
    };
    let count = (info.width as usize).checked_mul(info.height as usize)?;
    if count.checked_mul(channels)? != data.len() || count > *remaining / 4 {
        return None;
    }
    *remaining -= count * 4;
    let mut pixels = Vec::with_capacity(count * 4);
    for pixel in data.chunks_exact(channels) {
        pixels.extend_from_slice(&match *pixel {
            [r, g, b] => [b, g, r, 255],
            [r, g, b, a] => [b, g, r, a],
            [gray, a] => [gray, gray, gray, a],
            [gray] => [gray, gray, gray, 255],
            _ => return None,
        });
    }
    Some(Arc::new(TerminalBitmap {
        generation: info.generation,
        width: info.width,
        height: info.height,
        pixels,
    }))
}

unsafe extern "C" fn collect(
    userdata: *mut c_void,
    info: *const Image,
    ptr: *const u8,
    len: usize,
) {
    // All pointers are borrowed for this callback only, under the engine lock.
    let frame = unsafe { &mut *userdata.cast::<Frame>() };
    let info = unsafe { &*info };
    let [x, y, w, h] = info.source;
    if w == 0
        || h == 0
        || info.size.contains(&0)
        || info.width > 8192
        || info.height > 8192
        || info.width.saturating_sub(x) < w
        || info.height.saturating_sub(y) < h
        || len > 32 * 1024 * 1024
    {
        return;
    }
    let pixels = if let Some(pixels) = frame.cache.get(&info.generation) {
        pixels.clone()
    } else {
        let data = unsafe { std::slice::from_raw_parts(ptr, len) };
        let Some(pixels) = bitmap(info, data, &mut frame.remaining) else {
            return;
        };
        frame.cache.insert(info.generation, pixels.clone());
        pixels
    };
    frame.images.push(TerminalImage {
        bitmap: pixels,
        layer: info.layer,
        z: info.z,
        column: info.column,
        row: info.row,
        offset: info.offset,
        size: info.size,
        cell: frame.cell,
        source: info.source,
    });
}

pub(super) fn placements(engine: &Engine) -> Vec<TerminalImage> {
    let mut frame = Frame {
        cache: HashMap::new(),
        images: Vec::new(),
        cell: [
            engine.size.cell_width.max(1.) as u32,
            engine.size.cell_height.max(1.) as u32,
        ],
        remaining: 32 * 1024 * 1024,
    };
    if let Some(old) = &engine.cache {
        for image in &old.images {
            frame
                .cache
                .insert(image.bitmap.generation, image.bitmap.clone());
        }
    }
    unsafe { vg_images(engine.p(), collect, (&mut frame as *mut Frame).cast()) };
    frame.images.sort_by_key(|image| (image.layer, image.z));
    frame.images
}
