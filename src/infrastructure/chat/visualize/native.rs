//! The main thread owns the NSView for exactly the lifetime of a visible
//! visualization. WebKit callbacks cannot run actions or re-enter GPUI.
use std::{ffi::c_void, ptr::NonNull};

use async_channel::Sender;
use gpui::{Bounds, Pixels, Window};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
pub struct FollowUp {
    pub prompt: String,
    pub title: Option<String>,
}

impl FollowUp {
    fn from_json(json: &str) -> Option<Self> {
        let mut value = serde_json::from_str::<Self>(json).ok()?;
        // The text may be copied into a terminal later. Reject control
        // sequences and directional overrides, including inside a title.
        let forbidden = |c: char| {
            (c.is_control() && !matches!(c, '\n' | '\t'))
                || matches!(c,'\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        };
        if value.prompt.chars().count() > 4096
            || value.prompt.trim().is_empty()
            || value.prompt.chars().any(forbidden)
        {
            return None;
        }
        value.title = value.title.filter(|s| {
            !s.trim().is_empty()
                && s.chars().count() <= 250
                && !s.chars().any(|c| c.is_control() || forbidden(c))
        });
        Some(value)
    }
}

#[derive(Debug, Default, PartialEq)]
pub struct Signal {
    pub height: f32,
    pub state: Option<String>,
    pub follow_up: Option<FollowUp>,
    pub content_error: bool,
    pub terminated: bool,
    pub pointer_down: bool,
}

#[repr(C)]
struct Rect {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

impl From<Bounds<Pixels>> for Rect {
    fn from(bounds: Bounds<Pixels>) -> Self {
        Self {
            x: f32::from(bounds.origin.x).into(),
            y: f32::from(bounds.origin.y).into(),
            width: f32::from(bounds.size.width).into(),
            height: f32::from(bounds.size.height).into(),
        }
    }
}

type Callback = unsafe extern "C" fn(*mut c_void, f64, *const u8, usize, i32);

unsafe extern "C" {
    fn vibra_visual_create(
        bytes: *const u8,
        len: usize,
        context: *mut c_void,
        report: Callback,
        inline_chat: bool,
    ) -> *mut c_void;
    fn vibra_visual_place(
        view: *mut c_void,
        parent: *mut c_void,
        full: Rect,
        clip: Rect,
        radius: f64,
    );
    fn vibra_artifact_menu(
        parent: *mut c_void,
        anchor: Rect,
        entries: *const u8,
        len: usize,
        context: *mut c_void,
        done: unsafe extern "C" fn(*mut c_void, i32),
    );
    fn vibra_visual_hide(view: *mut c_void);
    fn vibra_visual_expand(view: *mut c_void, wide: bool);
    fn vibra_visual_destroy(view: *mut c_void);
}

#[derive(serde::Serialize)]
pub(crate) struct MenuEntry {
    pub title: &'static str,
    pub symbol: &'static str,
    /// Command shortcut, uppercase for Command-Shift. Empty for none.
    pub key: &'static str,
}

pub(crate) fn artifact_menu(
    window: &Window,
    anchor: Bounds<Pixels>,
    entries: &[MenuEntry],
) -> Option<async_channel::Receiver<usize>> {
    unsafe extern "C" fn finish(context: *mut c_void, index: i32) {
        // AppKit calls once, even for cancellation or a closed window.
        let sender = unsafe { Box::from_raw(context.cast::<Sender<usize>>()) };
        if let Ok(index) = usize::try_from(index) {
            let _ = sender.try_send(index);
        }
    }
    let RawWindowHandle::AppKit(handle) = HasWindowHandle::window_handle(window).ok()?.as_raw()
    else {
        return None;
    };
    let json = serde_json::to_vec(entries).ok()?;
    let (send, receive) = async_channel::bounded::<usize>(1);
    // The bridge copies the entries synchronously and owns the sender until
    // the native menu is dismissed. Neither side holds a GPUI context.
    unsafe {
        vibra_artifact_menu(
            handle.ns_view.as_ptr(),
            anchor.into(),
            json.as_ptr(),
            json.len(),
            Box::into_raw(Box::new(send)).cast(),
            finish,
        );
    }
    Some(receive)
}

unsafe extern "C" fn report(
    context: *mut c_void,
    height: f64,
    bytes: *const u8,
    len: usize,
    status: i32,
) {
    // Both the receiver registration and its removal are on the main thread.
    let sender = unsafe { &*context.cast::<Sender<Signal>>() };
    let json = if (1..=16384).contains(&len) && !bytes.is_null() {
        let data = unsafe { std::slice::from_raw_parts(bytes, len) };
        std::str::from_utf8(data).ok()
    } else {
        None
    };
    let (state, follow_up) = if status == 3 {
        (None, json.and_then(FollowUp::from_json))
    } else {
        (
            json.filter(|s| {
                serde_json::from_str::<serde_json::Value>(s).is_ok_and(|v| v.is_object())
            })
            .map(str::to_owned),
            None,
        )
    };
    let _ = sender.try_send(Signal {
        height: if height.is_finite() {
            height.clamp(0., 100000.) as f32
        } else {
            0.
        },
        state,
        follow_up,
        content_error: status == 1,
        terminated: status == 2,
        pointer_down: status == 4,
    });
}

pub struct Surface {
    view: NonNull<c_void>,
    // The address passed to AppKit must remain stable if the Surface moves.
    _sender: Box<Sender<Signal>>,
}

impl Surface {
    pub fn new(html: &str, sender: Sender<Signal>, inline_chat: bool) -> Option<Self> {
        let mut sender = Box::new(sender);
        let view = NonNull::new(unsafe {
            vibra_visual_create(
                html.as_ptr(),
                html.len(),
                (&mut *sender as *mut Sender<Signal>).cast(),
                report,
                inline_chat,
            )
        })?;
        Some(Self {
            view,
            _sender: sender,
        })
    }

    pub fn place(&self, window: &Window, full: Bounds<Pixels>, clip: Bounds<Pixels>, radius: f32) {
        if let Ok(handle) = HasWindowHandle::window_handle(window)
            && let RawWindowHandle::AppKit(handle) = handle.as_raw()
        {
            unsafe {
                vibra_visual_place(
                    self.view.as_ptr(),
                    handle.ns_view.as_ptr(),
                    full.into(),
                    clip.into(),
                    radius.into(),
                )
            }
        } else {
            self.hide();
        }
    }

    pub fn hide(&self) {
        unsafe { vibra_visual_hide(self.view.as_ptr()) }
    }

    pub fn expand(&self, wide: bool) {
        unsafe { vibra_visual_expand(self.view.as_ptr(), wide) }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        // The bridge clears its callback before the boxed sender is freed.
        unsafe { vibra_visual_destroy(self.view.as_ptr()) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn review_text_is_bounded_and_rejects_terminal_control_sequences() {
        let sample =
            |prompt: &str| serde_json::json!({"prompt":prompt,"title":"Review"}).to_string();
        for text in [
            "",
            "\n\t",
            "a\r",
            "a\x1b[2J",
            "a\0b",
            "\u{202e}b",
            &"a".repeat(4097),
        ] {
            assert!(FollowUp::from_json(&sample(text)).is_none());
        }
        let prompt = "How did A compare to B?";
        let result = FollowUp::from_json(&sample(prompt)).unwrap();
        assert_eq!(result.prompt, prompt);
        assert_eq!(result.title.as_deref(), Some("Review"));
        assert!(FollowUp::from_json(r#"{"privateContent":"ignore"}"#).is_none());
    }
}
