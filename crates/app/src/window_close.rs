//! Issue #66 / TOR-01-pjmjYL8: every way of closing the main window works while it is minimized.
//!
//! eframe 0.28 finishes a close in its next frame, and skips frames while the window is
//! minimized — so a close arriving then (the taskbar thumbnail's Close, Alt+F4 on the taskbar
//! button, or any WM_CLOSE) waited until the user restored the window. Every one of those paths
//! ends in WM_CLOSE (WM_SYSCOMMAND SC_CLOSE becomes WM_CLOSE in the default handler; File > Close
//! and File > Quit post it). This module subclasses the window so that a WM_CLOSE reaching a
//! minimized window first restores it *without activating it* (no focus steal), then passes the
//! close on unchanged: eframe's next frame now runs and takes the normal clean exit — `on_exit`
//! flushes the state file and releases the project lock.

#[cfg(windows)]
mod win32 {
    pub(super) const WM_CLOSE: u32 = 0x0010;
    const SW_SHOWNOACTIVATE: i32 = 4;
    /// This subclass's id among the window's subclasses (muda installs its own).
    const SUBCLASS_ID: usize = 0x5354_4F4B; // "STOK"

    pub(super) type SubclassProc =
        unsafe extern "system" fn(isize, u32, usize, isize, usize, usize) -> isize;

    #[link(name = "user32")]
    extern "system" {
        fn IsIconic(hwnd: isize) -> i32;
        fn ShowWindow(hwnd: isize, cmd: i32) -> i32;
        fn PostMessageW(hwnd: isize, msg: u32, wparam: usize, lparam: isize) -> i32;
    }

    #[link(name = "comctl32")]
    extern "system" {
        pub(super) fn SetWindowSubclass(
            hwnd: isize,
            proc_: SubclassProc,
            id: usize,
            data: usize,
        ) -> i32;
        pub(super) fn DefSubclassProc(hwnd: isize, msg: u32, wparam: usize, lparam: isize)
            -> isize;
    }

    unsafe extern "system" fn restore_before_close(
        hwnd: isize,
        msg: u32,
        wparam: usize,
        lparam: isize,
        _id: usize,
        _data: usize,
    ) -> isize {
        if msg == WM_CLOSE && IsIconic(hwnd) != 0 {
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
        DefSubclassProc(hwnd, msg, wparam, lparam)
    }

    pub(super) fn install(hwnd: isize) -> bool {
        // SAFETY: `hwnd` is a live window owned by this thread; the procedure is a plain
        // `extern "system"` function that lives for the whole program.
        unsafe { SetWindowSubclass(hwnd, restore_before_close, SUBCLASS_ID, 0) != 0 }
    }

    pub(super) fn post_close(hwnd: isize) -> bool {
        // SAFETY: plain value arguments; posting to a window that is gone just fails.
        unsafe { PostMessageW(hwnd, WM_CLOSE, 0, 0) != 0 }
    }
}

/// Makes every close of `hwnd` work while it is minimized (see the module docs). Call once,
/// on the thread that owns the window, once it exists.
pub fn restore_minimized_on_close(hwnd: isize) {
    #[cfg(windows)]
    if !win32::install(hwnd) {
        tracing::warn!("could not hook window closing; closing while minimized may wait");
    }
    #[cfg(not(windows))]
    let _ = hwnd;
}

/// Asks `hwnd` to close — what File > Close (muda's predefined Close Window) sends.
pub fn post_close(hwnd: isize) {
    #[cfg(windows)]
    if !win32::post_close(hwnd) {
        tracing::warn!("could not ask the window to close");
    }
    #[cfg(not(windows))]
    let _ = hwnd;
}

#[cfg(all(test, windows))]
mod tests {
    use super::win32::{DefSubclassProc, SetWindowSubclass, WM_CLOSE};
    use super::*;
    use crate::window_placement::test_window::TestWindow;
    use std::sync::atomic::{AtomicI32, Ordering};

    #[link(name = "user32")]
    extern "system" {
        fn IsIconic(hwnd: isize) -> i32;
        fn PostMessageW(hwnd: isize, msg: u32, wparam: usize, lparam: isize) -> i32;
    }

    /// Stands in for eframe's handler: records in `*data` (an `AtomicI32`) whether the window
    /// was still minimized when the close reached it — 0 restored, 1 minimized — then lets the
    /// close proceed (the STATIC class destroys the window).
    unsafe extern "system" fn record_close(
        hwnd: isize,
        msg: u32,
        wparam: usize,
        lparam: isize,
        _id: usize,
        data: usize,
    ) -> isize {
        if msg == WM_CLOSE {
            let seen = &*(data as *const AtomicI32);
            seen.store((IsIconic(hwnd) != 0) as i32, Ordering::SeqCst);
        }
        DefSubclassProc(hwnd, msg, wparam, lparam)
    }

    /// A minimized real window whose WM_CLOSE handler reports into `seen` (-1 until it runs).
    fn minimized_window(seen: &AtomicI32, with_hook: bool) -> TestWindow {
        let window = TestWindow::new();
        // Installed first so it runs last — after the app's hook, like eframe's handler.
        // SAFETY: live window owned by this thread; `seen` outlives the window (the caller
        // keeps both until the window is destroyed).
        let ok = unsafe {
            SetWindowSubclass(
                window.hwnd,
                record_close,
                1,
                seen as *const AtomicI32 as usize,
            )
        };
        assert_ne!(ok, 0);
        if with_hook {
            restore_minimized_on_close(window.hwnd);
        }
        window.minimize();
        // SAFETY: plain value argument.
        assert_ne!(unsafe { IsIconic(window.hwnd) }, 0, "minimized first");
        window
    }

    /// Issue #66: on a real minimized Win32 window, a taskbar Close (WM_SYSCOMMAND SC_CLOSE,
    /// which the default handler turns into WM_CLOSE — also what Alt+F4 sends) and a posted
    /// WM_CLOSE (File > Close, File > Quit) both reach the window's handler with the window
    /// already restored, and the close goes through (the window is destroyed).
    #[test]
    fn test_close_reaches_handler_restored_when_minimized() {
        const WM_SYSCOMMAND: u32 = 0x0112;
        const SC_CLOSE: usize = 0xF060;
        let closes: [(&str, u32, usize); 2] = [
            ("taskbar Close / Alt+F4", WM_SYSCOMMAND, SC_CLOSE),
            ("WM_CLOSE", WM_CLOSE, 0),
        ];
        for (how, msg, wparam) in closes {
            let seen = AtomicI32::new(-1);
            let window = minimized_window(&seen, true);
            // SAFETY: plain value arguments.
            unsafe { PostMessageW(window.hwnd, msg, wparam, 0) };
            window.pump_messages();
            assert_eq!(
                seen.load(Ordering::SeqCst),
                0,
                "{how}: the close reached the handler with the window restored"
            );
            assert!(!window.is_open(), "{how}: the close went through");
        }
    }

    /// Without the hook the same close reaches the handler while the window is still
    /// minimized — what eframe 0.28 then sits on. Guards the test above against passing for the
    /// wrong reason.
    #[test]
    fn test_without_the_hook_the_close_arrives_minimized() {
        let seen = AtomicI32::new(-1);
        let window = minimized_window(&seen, false);
        post_close(window.hwnd);
        window.pump_messages();
        assert_eq!(seen.load(Ordering::SeqCst), 1);
        assert!(!window.is_open());
    }
}
