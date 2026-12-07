/// Starts a native drag for the current window from the mouse-down event that
/// AppKit is dispatching. Window movement is opt-in on macOS so interactive
/// titlebar controls (notably terminal tabs) keep their own drag gestures.
pub fn start_drag() {
    #[cfg(target_os = "macos")]
    unsafe {
        vibra_start_window_drag();
    }
}

#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn vibra_start_window_drag();
    fn vibra_restore_window_frame(view: *mut std::ffi::c_void);
    fn vibra_native_glass_available() -> bool;
    fn vibra_set_window_glass(
        view: *mut std::ffi::c_void,
        enabled: bool,
        red: f64,
        green: f64,
        blue: f64,
        alpha: f64,
        corner_radius: f64,
    );
}

/// Whether this Mac draws Liquid Glass (macOS 26 and later).
pub fn native_glass_available() -> bool {
    #[cfg(target_os = "macos")]
    {
        static AVAILABLE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *AVAILABLE.get_or_init(|| unsafe { vibra_native_glass_available() })
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}

/// The Liquid Glass behind the workspace: the color it leans toward and the
/// curve of its corners.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WindowGlass {
    pub tint: gpui::Rgba,
    pub corner_radius: f32,
}

/// Puts `glass` under the window's content, or takes it away with `None`.
/// Without Liquid Glass on this Mac it does nothing.
pub fn set_glass(window: &gpui::Window, glass: Option<WindowGlass>) {
    #[cfg(target_os = "macos")]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};

        if let Ok(handle) = HasWindowHandle::window_handle(window)
            && let RawWindowHandle::AppKit(handle) = handle.as_raw()
        {
            let (tint, corner_radius) = glass.map_or((gpui::Rgba::default(), 0.0), |glass| {
                (glass.tint, glass.corner_radius)
            });
            // GPUI owns the view; it remains alive for the duration of this call.
            unsafe {
                vibra_set_window_glass(
                    handle.ns_view.as_ptr(),
                    glass.is_some(),
                    f64::from(tint.r),
                    f64::from(tint.g),
                    f64::from(tint.b),
                    f64::from(tint.a),
                    f64::from(corner_radius),
                );
            }
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (window, glass);
}

/// Restore the native frame and keep subsequent moves/resizes in AppKit's defaults.
pub fn restore_frame(window: &gpui::Window) {
    #[cfg(target_os = "macos")]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};

        if let Ok(handle) = HasWindowHandle::window_handle(window)
            && let RawWindowHandle::AppKit(handle) = handle.as_raw()
        {
            // GPUI owns the view; it remains alive for the duration of this call.
            unsafe { vibra_restore_window_frame(handle.ns_view.as_ptr()) };
        }
    }
}
