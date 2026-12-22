//! Whole-window opacity, through each system's own call. softbuffer cannot
//! draw see-through pixels, so the window is faded as a whole, text included.
//!
//! Windows: a layered window. macOS: the window's alpha value. Linux on X11:
//! the `_NET_WM_WINDOW_OPACITY` hint, which a compositor applies. Wayland has
//! no standard way to do this, so there the setting does nothing.

use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

/// Make `window` this opaque, in percent (100 is fully opaque).
pub fn set(window: &Window, percent: u8) {
    let Ok(handle) = window.window_handle() else {
        return;
    };
    let percent = percent.clamp(nib_core::config::MIN_OPACITY, 100);
    platform::set(handle.as_raw(), percent);
}

/// Call after anything that makes winit rewrite the window's style. On
/// Windows it does so when the window is maximised, restored, made full
/// screen or put on top, which turns the fading off; this turns it back on.
/// Other systems keep it.
pub fn after_style_change(window: &Window, percent: u8) {
    if cfg!(windows) && percent < 100 {
        set(window, percent);
    }
}

#[cfg(windows)]
mod platform {
    use super::RawWindowHandle;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetWindowLongW(hwnd: isize, index: i32) -> i32;
        fn SetWindowLongW(hwnd: isize, index: i32, value: i32) -> i32;
        fn SetLayeredWindowAttributes(hwnd: isize, key: u32, alpha: u8, flags: u32) -> i32;
    }
    const GWL_EXSTYLE: i32 = -20;
    const WS_EX_LAYERED: i32 = 0x0008_0000;
    const LWA_ALPHA: u32 = 2;

    pub fn set(handle: RawWindowHandle, percent: u8) {
        let RawWindowHandle::Win32(h) = handle else {
            return;
        };
        let hwnd = h.hwnd.get();
        // SAFETY: `hwnd` is this process's live window, from winit. These
        // calls only change its style and alpha, and fail harmlessly.
        unsafe {
            let style = GetWindowLongW(hwnd, GWL_EXSTYLE);
            if percent >= 100 {
                // An opaque window is not layered: layered windows draw slower.
                if style & WS_EX_LAYERED != 0 {
                    SetWindowLongW(hwnd, GWL_EXSTYLE, style & !WS_EX_LAYERED);
                }
                return;
            }
            if style & WS_EX_LAYERED == 0 {
                SetWindowLongW(hwnd, GWL_EXSTYLE, style | WS_EX_LAYERED);
            }
            let alpha = (percent as u32 * 255 / 100) as u8;
            SetLayeredWindowAttributes(hwnd, 0, alpha, LWA_ALPHA);
        }
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use super::RawWindowHandle;
    use objc2::msg_send;
    use objc2::runtime::AnyObject;

    pub fn set(handle: RawWindowHandle, percent: u8) {
        let RawWindowHandle::AppKit(h) = handle else {
            return;
        };
        let alpha = percent as f64 / 100.0;
        // SAFETY: `ns_view` is the live NSView winit made for this window, on
        // the main thread. `window` and `setAlphaValue:` are NSView and
        // NSWindow methods with these types.
        unsafe {
            let view: &AnyObject = h.ns_view.cast::<AnyObject>().as_ref();
            let window: *mut AnyObject = msg_send![view, window];
            if let Some(window) = window.as_ref() {
                let _: () = msg_send![window, setAlphaValue: alpha];
            }
        }
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod platform {
    use super::RawWindowHandle;
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _, PropMode};
    use x11rb::wrapper::ConnectionExt as _;

    pub fn set(handle: RawWindowHandle, percent: u8) {
        let window = match handle {
            RawWindowHandle::Xlib(h) => h.window as u32,
            RawWindowHandle::Xcb(h) => h.window.get(),
            // Wayland has no standard way to fade a window.
            _ => return,
        };
        if let Err(e) = set_x11(window, percent) {
            eprintln!(
                "{}: could not set the window opacity: {e}",
                nib_core::APP_NAME
            );
        }
    }

    fn set_x11(window: u32, percent: u8) -> Result<(), Box<dyn std::error::Error>> {
        // A connection of our own to the same display: the hint is a property
        // on the window, so whichever connection sets it does not matter.
        let (conn, _) = x11rb::connect(None)?;
        let atom = conn
            .intern_atom(false, b"_NET_WM_WINDOW_OPACITY")?
            .reply()?
            .atom;
        if percent >= 100 {
            conn.delete_property(window, atom)?;
        } else {
            let value = (u32::MAX as u64 * percent as u64 / 100) as u32;
            conn.change_property32(
                PropMode::REPLACE,
                window,
                atom,
                AtomEnum::CARDINAL,
                &[value],
            )?;
        }
        conn.flush()?;
        Ok(())
    }
}

#[cfg(not(any(windows, unix)))]
mod platform {
    pub fn set(_: super::RawWindowHandle, _: u8) {}
}
