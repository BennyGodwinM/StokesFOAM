//! Issue #70 / TOR-01-4yTl4vG: the main window never has a client area below the declared
//! minimum (1024 x 768) — neither at first launch nor when the user drags its frame smaller.
//!
//! eframe passes the minimum to winit as an inner size before the window has a menu bar; muda
//! then attaches the native menu bar inside the window, which takes its height out of the client
//! area (20 px at 100% scale). So the first-launch window was 1024 x 748, and the minimum winit
//! enforces on a drag ignored the menu bar too. Once the menu is attached, this module:
//! - grows a window whose client area is below the minimum (`grow_to_min_client`), and
//! - subclasses the window so its WM_GETMINMAXINFO answer — the minimum Windows enforces while
//!   the user resizes — is at least the minimum client area plus the real frame, caption and
//!   menu bar at the window's current DPI (`enforce_min_client`). It runs after winit's own answer
//!   and only ever raises it.

use crate::window_placement::min_outer_size_now;

#[cfg(windows)]
mod win32 {
    pub(super) const WM_GETMINMAXINFO: u32 = 0x0024;
    /// This subclass's id among the window's subclasses.
    const SUBCLASS_ID: usize = 0x5354_4D4E; // "STMN"
    const WM_NCDESTROY: u32 = 0x0082;

    #[repr(C)]
    #[derive(Default, Clone, Copy)]
    pub(super) struct MinMaxInfo {
        pub reserved: [i32; 2],
        pub max_size: [i32; 2],
        pub max_position: [i32; 2],
        pub min_track_size: [i32; 2],
        pub max_track_size: [i32; 2],
    }

    #[repr(C)]
    #[derive(Default)]
    pub(super) struct Rect {
        pub left: i32,
        pub top: i32,
        pub right: i32,
        pub bottom: i32,
    }

    type SubclassProc = unsafe extern "system" fn(isize, u32, usize, isize, usize, usize) -> isize;

    #[link(name = "user32")]
    extern "system" {
        pub(super) fn GetWindowRect(hwnd: isize, rect: *mut Rect) -> i32;
        pub(super) fn IsZoomed(hwnd: isize) -> i32;
        pub(super) fn IsIconic(hwnd: isize) -> i32;
        pub(super) fn SetWindowPos(
            hwnd: isize,
            after: isize,
            x: i32,
            y: i32,
            w: i32,
            h: i32,
            flags: u32,
        ) -> i32;
    }

    #[link(name = "comctl32")]
    extern "system" {
        fn SetWindowSubclass(hwnd: isize, proc_: SubclassProc, id: usize, data: usize) -> i32;
        fn DefSubclassProc(hwnd: isize, msg: u32, wparam: usize, lparam: isize) -> isize;
        fn RemoveWindowSubclass(hwnd: isize, proc_: SubclassProc, id: usize) -> i32;
    }

    // The minimum client size (logical units, whole numbers) travels in the subclass data.
    const _: () = assert!(usize::BITS >= 64);

    fn pack(min_client: (f32, f32)) -> usize {
        ((min_client.0.max(0.0) as u32 as usize) << 32) | (min_client.1.max(0.0) as u32 as usize)
    }

    fn unpack(data: usize) -> (f32, f32) {
        (
            (data >> 32) as u32 as f32,
            (data & 0xFFFF_FFFF) as u32 as f32,
        )
    }

    unsafe extern "system" fn raise_min_track_size(
        hwnd: isize,
        msg: u32,
        wparam: usize,
        lparam: isize,
        id: usize,
        data: usize,
    ) -> isize {
        // winit (and the default handler) answer first; then the minimum is only ever raised.
        let result = DefSubclassProc(hwnd, msg, wparam, lparam);
        if msg == WM_GETMINMAXINFO && lparam != 0 {
            let floor = super::min_outer_size_now(hwnd, unpack(data));
            let info = &mut *(lparam as *mut MinMaxInfo);
            info.min_track_size[0] = info.min_track_size[0].max(floor.0);
            info.min_track_size[1] = info.min_track_size[1].max(floor.1);
        }
        if msg == WM_NCDESTROY {
            RemoveWindowSubclass(hwnd, raise_min_track_size, id);
        }
        result
    }

    pub(super) fn install(hwnd: isize, min_client: (f32, f32)) -> bool {
        // SAFETY: `hwnd` is a live window owned by this thread; the procedure is a plain
        // `extern "system"` function that lives for the whole program.
        unsafe { SetWindowSubclass(hwnd, raise_min_track_size, SUBCLASS_ID, pack(min_client)) != 0 }
    }
}

/// Makes Windows enforce `min_client` (logical units) as the window's minimum client area
/// while the user resizes it — the real frame, caption and menu bar at the window's DPI on top.
/// Call once, on the window's thread, after the menu bar is attached.
pub fn enforce_min_client(hwnd: isize, min_client: (f32, f32)) {
    #[cfg(windows)]
    if !win32::install(hwnd, min_client) {
        tracing::warn!("could not set the window's minimum size; it may be resized below it");
    }
    #[cfg(not(windows))]
    let _ = (hwnd, min_client);
}

/// Grows a normal (not maximized or minimized) window whose client area is below `min_client`
/// (logical units) to that minimum, keeping its top-left corner — e.g. the first-launch window
/// after the menu bar took its height out of the client area.
pub fn grow_to_min_client(hwnd: isize, min_client: (f32, f32)) {
    #[cfg(windows)]
    {
        use win32::*;
        let floor = min_outer_size_now(hwnd, min_client);
        let mut rect = Rect::default();
        // SAFETY: `rect` outlives the call; plain value arguments.
        unsafe {
            if IsZoomed(hwnd) != 0 || IsIconic(hwnd) != 0 || GetWindowRect(hwnd, &mut rect) == 0 {
                return;
            }
            let (width, height) = (rect.right - rect.left, rect.bottom - rect.top);
            if width >= floor.0 && height >= floor.1 {
                return;
            }
            const SWP_NOMOVE: u32 = 0x0002;
            const SWP_NOZORDER: u32 = 0x0004;
            const SWP_NOACTIVATE: u32 = 0x0010;
            SetWindowPos(
                hwnd,
                0,
                0,
                0,
                width.max(floor.0),
                height.max(floor.1),
                SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }
    #[cfg(not(windows))]
    let _ = (hwnd, min_client);
}

#[cfg(all(test, windows))]
mod tests {
    use super::win32::{MinMaxInfo, Rect, SetWindowPos, WM_GETMINMAXINFO};
    use super::*;
    use crate::window_placement::test_window::TestWindow;
    use crate::window_placement::BASE_DPI;

    #[link(name = "user32")]
    extern "system" {
        fn CreateMenu() -> isize;
        fn AppendMenuW(menu: isize, flags: u32, id: usize, text: *const u16) -> i32;
        fn SetMenu(hwnd: isize, menu: isize) -> i32;
        fn DrawMenuBar(hwnd: isize) -> i32;
        fn GetClientRect(hwnd: isize, rect: *mut Rect) -> i32;
        fn GetDpiForWindow(hwnd: isize) -> u32;
        fn SendMessageW(hwnd: isize, msg: u32, wparam: usize, lparam: isize) -> isize;
    }

    /// The app's declared minimum (`MIN_WINDOW_SIZE`).
    const MIN: (f32, f32) = crate::screens::geometry_workspace::MIN_WINDOW_SIZE;

    /// A real window with a real native menu bar attached after creation — as muda does to the
    /// app's window.
    fn window_with_menu_bar() -> TestWindow {
        let window = TestWindow::new();
        let labels: Vec<Vec<u16>> = ["File", "Edit", "View", "Run", "Window", "Help"]
            .iter()
            .map(|l| format!("{l}\0").encode_utf16().collect())
            .collect();
        // SAFETY: live window owned by this test; labels outlive the calls; the menu is
        // destroyed with the window.
        unsafe {
            let menu = CreateMenu();
            assert_ne!(menu, 0);
            for (i, label) in labels.iter().enumerate() {
                AppendMenuW(menu, 0, i + 1, label.as_ptr());
            }
            assert_ne!(SetMenu(window.hwnd, menu), 0);
            DrawMenuBar(window.hwnd);
        }
        window
    }

    fn client_size(window: &TestWindow) -> (i32, i32) {
        let mut r = Rect::default();
        // SAFETY: live window; `r` outlives the call.
        unsafe { GetClientRect(window.hwnd, &mut r) };
        (r.right - r.left, r.bottom - r.top)
    }

    /// The minimum client area in the window's own pixels.
    fn min_client_px(window: &TestWindow) -> (i32, i32) {
        // SAFETY: plain value argument.
        let scale = unsafe { GetDpiForWindow(window.hwnd) } as f32 / BASE_DPI as f32;
        ((MIN.0 * scale).ceil() as i32, (MIN.1 * scale).ceil() as i32)
    }

    fn resize(window: &TestWindow, size: (i32, i32)) {
        // SAFETY: live window owned by this test.
        unsafe {
            SetWindowPos(
                window.hwnd,
                0,
                0,
                0,
                size.0,
                size.1,
                0x0002 | 0x0004 | 0x0010,
            )
        };
    }

    /// Issue #70, first launch: a window created at the minimum *before* its menu bar was
    /// attached (as eframe then muda create the app's) ends with a client area short by the menu
    /// bar; growing it to the minimum restores the full 1024 x 768 client area.
    #[test]
    fn test_first_launch_window_is_grown_to_the_minimum_client_area() {
        let window = window_with_menu_bar();
        // Sized for a 1024 x 768 client area as if there were no menu bar: the menu then takes
        // its height out of the client area.
        let outer_without_menu = {
            let probe = TestWindow::new();
            let min = min_client_px(&probe);
            let (cw, ch) = client_size(&probe);
            let mut r = Rect::default();
            // SAFETY: live window; `r` outlives the call.
            unsafe { super::win32::GetWindowRect(probe.hwnd, &mut r) };
            (
                min.0 + (r.right - r.left - cw),
                min.1 + (r.bottom - r.top - ch),
            )
        };
        resize(&window, outer_without_menu);
        let min = min_client_px(&window);
        let before = client_size(&window);
        assert!(
            before.1 < min.1,
            "reproduces the bug: client {before:?} < {min:?}"
        );

        grow_to_min_client(window.hwnd, MIN);
        let after = client_size(&window);
        assert!(
            after.0 >= min.0 && after.1 >= min.1,
            "client {after:?} meets the {min:?} minimum"
        );
    }

    /// Issue #70, user resize: with the hook, the minimum size Windows enforces while the user
    /// drags the frame (WM_GETMINMAXINFO's minimum track size) is exactly the size whose client
    /// area is the 1024 x 768 minimum, menu bar included — one pixel less and the client area
    /// would be below it. Without the hook (winit's answer stands in for the default here), the
    /// enforced minimum lets the window shrink below the floor.
    #[test]
    fn test_drag_resize_minimum_includes_the_menu_bar() {
        let min_track = |window: &TestWindow| {
            let mut info = MinMaxInfo::default();
            // SAFETY: `info` outlives the synchronous call.
            unsafe {
                SendMessageW(
                    window.hwnd,
                    WM_GETMINMAXINFO,
                    0,
                    &mut info as *mut MinMaxInfo as isize,
                )
            };
            (info.min_track_size[0], info.min_track_size[1])
        };

        let unhooked = window_with_menu_bar();
        let floor_unhooked = min_track(&unhooked);
        resize(&unhooked, floor_unhooked);
        let min = min_client_px(&unhooked);
        let client = client_size(&unhooked);
        assert!(
            client.0 < min.0 || client.1 < min.1,
            "control: without the hook the drag minimum allows {client:?} < {min:?}"
        );

        let window = window_with_menu_bar();
        enforce_min_client(window.hwnd, MIN);
        let floor = min_track(&window);

        // The enforced minimum is exactly right: a menu-bar window of that size has exactly the
        // declared minimum client area, and one pixel less would be below it (measured on the
        // unhooked window, which accepts any size).
        resize(&unhooked, floor);
        assert_eq!(
            client_size(&unhooked),
            min,
            "at the drag minimum the client area is exactly the declared minimum"
        );
        resize(&unhooked, (floor.0, floor.1 - 1));
        assert!(
            client_size(&unhooked).1 < min.1,
            "one pixel less would be below it — the minimum is tight"
        );

        // And the hooked window refuses to go below it.
        resize(&window, (floor.0 - 200, floor.1 - 200));
        let client = client_size(&window);
        assert!(
            client.0 >= min.0 && client.1 >= min.1,
            "the hooked window keeps the minimum client area: {client:?} vs {min:?}"
        );
    }
}
