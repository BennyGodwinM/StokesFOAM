//! TOR-01-vMMxqON: the main window's size, position, and maximized state, read from and restored
//! to the real window through Windows' own placement API (`GetWindowPlacement` /
//! `SetWindowPlacement`).
//!
//! Windows keeps the *normal* (un-maximized) rectangle separately from the maximized state, even
//! while the window is maximized. Reading that pair, instead of inferring it from per-frame
//! window rectangles, has no race: a frame that reports the maximized rectangle before the
//! maximized flag, or the default creation rectangle before a restore takes effect, can never be
//! mistaken for the normal geometry.
//!
//! A window minimized from the maximized state is recorded as maximized (Windows'
//! `WPF_RESTORETOMAXIMIZED`), so it comes back maximized.
//!
//! Units: the rectangle is in physical pixels, as Windows stores placements. Restored onto a
//! display with a different scale factor than the one it was saved on, the window keeps its
//! pixel size (so it looks larger or smaller by the ratio of the two scales); position and
//! maximized state are unaffected, and the rectangle is still clamped onto the display.

use serde::{Deserialize, Serialize};

/// The window's placement as Windows reports it.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placement {
    /// The normal (restored) outer rectangle — left, top, right, bottom — in physical pixels,
    /// in Windows workspace coordinates (what `GetWindowPlacement` returns and
    /// `SetWindowPlacement` takes).
    pub normal: [i32; 4],
    pub maximized: bool,
}

/// Moves `rect` (left, top, right, bottom) so it lies inside `area`, shrinking it only when it
/// is larger than `area` — the "clamped to a visible display" half of TOR-01-vMMxqON. A rectangle
/// already inside `area` is returned unchanged.
pub fn clamp_into(rect: [i32; 4], area: [i32; 4]) -> [i32; 4] {
    let width = (rect[2] - rect[0]).min(area[2] - area[0]);
    let height = (rect[3] - rect[1]).min(area[3] - area[1]);
    let left = rect[0].clamp(area[0], area[2] - width);
    let top = rect[1].clamp(area[1], area[3] - height);
    [left, top, left + width, top + height]
}

/// Reads the window's current placement. `None` if Windows refuses (not a window) or off
/// Windows.
pub fn read(hwnd: isize) -> Option<Placement> {
    #[cfg(windows)]
    {
        win32::read(hwnd)
    }
    #[cfg(not(windows))]
    {
        let _ = hwnd;
        None
    }
}

/// Restores `placement` onto the window — first clamped onto the work area of the display
/// nearest to it, so a rectangle remembered from a display that is gone or rearranged opens
/// fully visible. Returns `false` if Windows refused.
pub fn apply(hwnd: isize, placement: Placement) -> bool {
    #[cfg(windows)]
    {
        win32::apply(hwnd, placement)
    }
    #[cfg(not(windows))]
    {
        let _ = (hwnd, placement);
        false
    }
}

#[cfg(windows)]
mod win32 {
    use super::{clamp_into, Placement};

    #[repr(C)]
    #[derive(Default, Clone, Copy)]
    struct Point {
        x: i32,
        y: i32,
    }

    #[repr(C)]
    #[derive(Default, Clone, Copy)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[repr(C)]
    #[derive(Default)]
    struct WindowPlacement {
        length: u32,
        flags: u32,
        show_cmd: u32,
        min_position: Point,
        max_position: Point,
        normal_position: Rect,
    }

    #[repr(C)]
    #[derive(Default)]
    struct MonitorInfo {
        size: u32,
        monitor: Rect,
        work: Rect,
        flags: u32,
    }

    const SW_SHOWNORMAL: u32 = 1;
    const SW_SHOWMINIMIZED: u32 = 2;
    const SW_SHOWMAXIMIZED: u32 = 3;
    const SW_MINIMIZE: u32 = 6;
    const SW_SHOWMINNOACTIVE: u32 = 7;
    const WPF_RESTORETOMAXIMIZED: u32 = 0x0002;
    const MONITOR_DEFAULTTOPRIMARY: u32 = 1;
    const MONITOR_DEFAULTTONEAREST: u32 = 2;

    #[link(name = "user32")]
    extern "system" {
        fn GetWindowPlacement(hwnd: isize, placement: *mut WindowPlacement) -> i32;
        fn SetWindowPlacement(hwnd: isize, placement: *const WindowPlacement) -> i32;
        fn MonitorFromRect(rect: *const Rect, flags: u32) -> isize;
        fn MonitorFromPoint(point: Point, flags: u32) -> isize;
        fn GetMonitorInfoW(monitor: isize, info: *mut MonitorInfo) -> i32;
    }

    /// The work area (screen coordinates) of `monitor`, if Windows reports it.
    fn work_area(monitor: isize) -> Option<[i32; 4]> {
        let mut info = MonitorInfo {
            size: std::mem::size_of::<MonitorInfo>() as u32,
            ..Default::default()
        };
        // SAFETY: `info` is valid for the call and `info.size` is set as required.
        if monitor == 0 || unsafe { GetMonitorInfoW(monitor, &mut info) } == 0 {
            return None;
        }
        Some(to_array(info.work))
    }

    fn to_array(r: Rect) -> [i32; 4] {
        [r.left, r.top, r.right, r.bottom]
    }

    fn from_array(a: [i32; 4]) -> Rect {
        Rect {
            left: a[0],
            top: a[1],
            right: a[2],
            bottom: a[3],
        }
    }

    pub(super) fn read(hwnd: isize) -> Option<Placement> {
        let mut wp = WindowPlacement {
            length: std::mem::size_of::<WindowPlacement>() as u32,
            ..Default::default()
        };
        // SAFETY: `wp` is a correctly sized, initialized WINDOWPLACEMENT that outlives the call.
        if unsafe { GetWindowPlacement(hwnd, &mut wp) } == 0 {
            return None;
        }
        Some(Placement {
            normal: to_array(wp.normal_position),
            maximized: wp.show_cmd == SW_SHOWMAXIMIZED
                || (matches!(
                    wp.show_cmd,
                    SW_SHOWMINIMIZED | SW_MINIMIZE | SW_SHOWMINNOACTIVE
                ) && wp.flags & WPF_RESTORETOMAXIMIZED != 0),
        })
    }

    /// Workspace coordinates are screen coordinates offset by the primary display's work-area
    /// origin; monitor work areas are in screen coordinates.
    fn workspace_origin() -> (i32, i32) {
        // SAFETY: plain value arguments; no pointers.
        let primary = unsafe { MonitorFromPoint(Point { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) };
        work_area(primary).map_or((0, 0), |w| (w[0], w[1]))
    }

    /// The work area of the display nearest `placement_rect` (given in placement coordinates),
    /// returned in placement coordinates — where `apply` must clamp that rectangle to.
    #[cfg(test)]
    pub(super) fn nearest_work_area(placement_rect: [i32; 4]) -> [i32; 4] {
        let (ox, oy) = workspace_origin();
        let r = placement_rect;
        let rect = from_array([r[0] + ox, r[1] + oy, r[2] + ox, r[3] + oy]);
        // SAFETY: `rect` is valid for the call.
        let nearest = unsafe { MonitorFromRect(&rect, MONITOR_DEFAULTTONEAREST) };
        let w = work_area(nearest).expect("a display");
        [w[0] - ox, w[1] - oy, w[2] - ox, w[3] - oy]
    }

    /// The primary display's work area, in screen coordinates.
    #[cfg(test)]
    pub(super) fn primary_work_area() -> [i32; 4] {
        // SAFETY: plain value arguments; no pointers.
        let primary = unsafe { MonitorFromPoint(Point { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) };
        work_area(primary).expect("a primary display")
    }

    pub(super) fn apply(hwnd: isize, placement: Placement) -> bool {
        let (ox, oy) = workspace_origin();
        let n = placement.normal;
        let screen = [n[0] + ox, n[1] + oy, n[2] + ox, n[3] + oy];
        let rect = from_array(screen);
        // SAFETY: `rect` is valid for the call.
        let nearest = unsafe { MonitorFromRect(&rect, MONITOR_DEFAULTTONEAREST) };
        let c = work_area(nearest).map_or(screen, |work| clamp_into(screen, work));
        let wp = WindowPlacement {
            length: std::mem::size_of::<WindowPlacement>() as u32,
            flags: 0,
            show_cmd: if placement.maximized {
                SW_SHOWMAXIMIZED
            } else {
                SW_SHOWNORMAL
            },
            min_position: Point { x: -1, y: -1 },
            max_position: Point { x: -1, y: -1 },
            normal_position: from_array([c[0] - ox, c[1] - oy, c[2] - ox, c[3] - oy]),
        };
        // SAFETY: `wp` is a correctly sized, initialized WINDOWPLACEMENT that outlives the call.
        unsafe { SetWindowPlacement(hwnd, &wp) != 0 }
    }
}

/// Test-only: a rectangle well inside the primary display's work area — half its size, offset by
/// an eighth — as `(screen coordinates, placement coordinates)`. Real-window tests use it so they
/// hold on any display size (CI runners have small displays, where a fixed large rectangle would
/// rightly be clamped).
#[cfg(all(test, windows))]
pub(crate) fn test_rect() -> ([i32; 4], [i32; 4]) {
    let a = win32::primary_work_area();
    let (w, h) = (a[2] - a[0], a[3] - a[1]);
    let placement = [w / 8, h / 8, w / 8 + w / 2, h / 8 + h / 2];
    let screen = [
        a[0] + placement[0],
        a[1] + placement[1],
        a[0] + placement[2],
        a[1] + placement[3],
    ];
    (screen, placement)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// TOR-01-vMMxqON: a rectangle off the display is pulled fully onto it; one already on it is
    /// untouched; one larger than the display is shrunk to fit.
    #[test]
    fn test_clamp_into_visible_area() {
        let area = [0, 0, 1920, 1040];
        assert_eq!(clamp_into([100, 100, 900, 700], area), [100, 100, 900, 700]);
        assert_eq!(
            clamp_into([-500, 5000, 300, 5600], area),
            [0, 440, 800, 1040]
        );
        assert_eq!(
            clamp_into([3000, 10, 3800, 610], area),
            [1120, 10, 1920, 610]
        );
        assert_eq!(clamp_into([-10, -10, 4000, 3000], area), area);
    }

    /// TOR-01-vMMxqON, against a real Win32 window: a maximized placement round-trips with its
    /// normal rectangle intact, un-maximizing returns exactly to that rectangle, and a placement
    /// remembered far off every display is restored onto one.
    #[cfg(windows)]
    #[test]
    fn test_placement_round_trips_on_a_real_window() {
        let window = test_window::TestWindow::new();
        let hwnd = window.hwnd;
        let (_, inside) = test_rect();
        let (width, height) = (inside[2] - inside[0], inside[3] - inside[1]);

        let wanted = Placement {
            normal: inside,
            maximized: true,
        };
        assert!(apply(hwnd, wanted));
        let read_back = read(hwnd).expect("placement");
        assert!(read_back.maximized);
        assert_eq!(
            read_back.normal, wanted.normal,
            "normal rect kept while maximized"
        );
        window.restore();
        let after = read(hwnd).expect("placement");
        assert!(!after.maximized);
        assert_eq!(after.normal, wanted.normal, "un-maximizing returns to it");

        let off_screen = Placement {
            normal: [-40000, -40000, -40000 + width, -40000 + height],
            maximized: false,
        };
        assert!(apply(hwnd, off_screen));
        let pulled = read(hwnd).expect("placement");
        let area = win32::nearest_work_area(off_screen.normal);
        assert!(
            pulled.normal[0] >= area[0]
                && pulled.normal[1] >= area[1]
                && pulled.normal[2] <= area[2]
                && pulled.normal[3] <= area[3],
            "{pulled:?} lies inside the work area {area:?}"
        );
        assert_eq!(
            pulled.normal,
            clamp_into(off_screen.normal, area),
            "moved exactly onto the nearest display's work area"
        );
        assert_eq!(pulled.normal[2] - pulled.normal[0], width, "size kept");
        assert_eq!(pulled.normal[3] - pulled.normal[1], height, "size kept");
    }

    /// TOR-01-vMMxqON: a rectangle larger than the display (as on a small CI desktop) is shrunk
    /// onto the nearest display's work area — checked against the real work area, so it holds on
    /// any display size.
    #[cfg(windows)]
    #[test]
    fn test_oversized_placement_fits_the_real_work_area() {
        let window = test_window::TestWindow::new();
        let huge = Placement {
            normal: [-100, -100, 20000, 15000],
            maximized: false,
        };
        assert!(apply(window.hwnd, huge));
        let fitted = read(window.hwnd).expect("placement");
        let area = win32::nearest_work_area(huge.normal);
        assert_eq!(fitted.normal, clamp_into(huge.normal, area), "{area:?}");
    }

    /// A window minimized from maximized is recorded as maximized (WPF_RESTORETOMAXIMIZED) —
    /// relaunched, it comes back maximized; one minimized from normal comes back normal.
    #[cfg(windows)]
    #[test]
    fn test_minimized_from_maximized_is_recorded_maximized() {
        let (screen, inside) = test_rect();
        let window = test_window::TestWindow::new();
        window.set_rect(screen);
        window.maximize();
        window.minimize();
        let p = read(window.hwnd).expect("placement");
        assert!(p.maximized, "{p:?}");
        assert_eq!(p.normal, inside);

        let normal = test_window::TestWindow::new();
        normal.set_rect(screen);
        normal.restore();
        normal.minimize();
        assert!(!read(normal.hwnd).expect("placement").maximized);
    }
}

/// A real, plain top-level Win32 window (built-in STATIC class) for tests that drive the
/// placement code — and the app's own window-state code — against the real OS. Destroyed on
/// drop.
#[cfg(all(test, windows))]
pub(crate) mod test_window {
    #[repr(C)]
    #[derive(Default)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[link(name = "user32")]
    extern "system" {
        fn CreateWindowExW(
            ex_style: u32,
            class: *const u16,
            name: *const u16,
            style: u32,
            x: i32,
            y: i32,
            w: i32,
            h: i32,
            parent: isize,
            menu: isize,
            instance: isize,
            param: *mut std::os::raw::c_void,
        ) -> isize;
        fn DestroyWindow(hwnd: isize) -> i32;
        fn ShowWindow(hwnd: isize, cmd: i32) -> i32;
        fn SetWindowPos(hwnd: isize, after: isize, x: i32, y: i32, w: i32, h: i32, f: u32) -> i32;
        fn GetWindowRect(hwnd: isize, rect: *mut Rect) -> i32;
        fn IsWindow(hwnd: isize) -> i32;
        fn PeekMessageW(msg: *mut Msg, hwnd: isize, min: u32, max: u32, remove: u32) -> i32;
        fn TranslateMessage(msg: *const Msg) -> i32;
        fn DispatchMessageW(msg: *const Msg) -> isize;
        fn SetLayeredWindowAttributes(hwnd: isize, key: u32, alpha: u8, flags: u32) -> i32;
    }

    #[repr(C)]
    #[derive(Default)]
    struct Msg {
        hwnd: isize,
        message: u32,
        wparam: usize,
        lparam: isize,
        time: u32,
        pt_x: i32,
        pt_y: i32,
        private: u32,
    }

    const PM_REMOVE: u32 = 0x0001;

    const WS_OVERLAPPEDWINDOW: u32 = 0x00CF_0000;
    /// Layered (made fully transparent below), no taskbar button, never activated by a click —
    /// so test windows never flash on screen.
    const WS_EX_INVISIBLE_TEST: u32 = 0x0008_0000 | 0x0000_0080 | 0x0800_0000;
    const LWA_ALPHA: u32 = 0x0000_0002;
    const SW_HIDE: i32 = 0;
    const SW_MINIMIZE: i32 = 6;
    const SW_SHOWMAXIMIZED: i32 = 3;
    const SW_RESTORE: i32 = 9;
    const SWP_NOZORDER_NOACTIVATE: u32 = 0x0004 | 0x0010;

    pub(crate) struct TestWindow {
        pub(crate) hwnd: isize,
    }

    impl TestWindow {
        /// A hidden, fully transparent window at (100, 100), 640 x 480.
        pub(crate) fn new() -> Self {
            let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
            let title: Vec<u16> = "StokesFOAM placement test\0".encode_utf16().collect();
            // SAFETY: both strings are NUL-terminated and outlive the call.
            let hwnd = unsafe {
                CreateWindowExW(
                    WS_EX_INVISIBLE_TEST,
                    class.as_ptr(),
                    title.as_ptr(),
                    WS_OVERLAPPEDWINDOW,
                    100,
                    100,
                    640,
                    480,
                    0,
                    0,
                    0,
                    std::ptr::null_mut(),
                )
            };
            assert_ne!(hwnd, 0, "could not create a test window");
            // SAFETY: `hwnd` is the live layered window just created.
            unsafe { SetLayeredWindowAttributes(hwnd, 0, 0, LWA_ALPHA) };
            Self { hwnd }
        }

        /// Minimizes the window, as the title bar's Minimize button does (SC_MINIMIZE →
        /// SW_MINIMIZE: the window is deactivated and the next one activated — unlike
        /// SW_SHOWMINIMIZED, which would leave the minimized window active).
        pub(crate) fn minimize(&self) {
            // SAFETY: `hwnd` is a live window owned by this test.
            unsafe { ShowWindow(self.hwnd, SW_MINIMIZE) };
        }

        /// Moves and resizes the window, as a user dragging its frame does.
        pub(crate) fn set_rect(&self, rect: [i32; 4]) {
            // SAFETY: `hwnd` is a live window owned by this test.
            unsafe {
                SetWindowPos(
                    self.hwnd,
                    0,
                    rect[0],
                    rect[1],
                    rect[2] - rect[0],
                    rect[3] - rect[1],
                    SWP_NOZORDER_NOACTIVATE,
                )
            };
        }

        /// Maximizes the window, as the title bar's Maximize button does.
        pub(crate) fn maximize(&self) {
            // SAFETY: `hwnd` is a live window owned by this test.
            unsafe { ShowWindow(self.hwnd, SW_SHOWMAXIMIZED) };
        }

        /// Un-maximizes the window, as the title bar's Restore button does.
        pub(crate) fn restore(&self) {
            // SAFETY: `hwnd` is a live window owned by this test.
            unsafe { ShowWindow(self.hwnd, SW_RESTORE) };
        }

        /// Runs this thread's message loop until no message is waiting — what a real window's
        /// event loop does with posted messages such as WM_CLOSE.
        pub(crate) fn pump_messages(&self) {
            let mut msg = Msg::default();
            // SAFETY: `msg` outlives every call; messages are dispatched to this thread's windows.
            unsafe {
                while PeekMessageW(&mut msg, 0, 0, 0, PM_REMOVE) != 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }

        /// `false` once the window has been destroyed (e.g. closed by WM_CLOSE).
        pub(crate) fn is_open(&self) -> bool {
            // SAFETY: plain value argument.
            unsafe { IsWindow(self.hwnd) != 0 }
        }

        /// The window's current outer rectangle in screen coordinates.
        pub(crate) fn rect(&self) -> [i32; 4] {
            let mut r = Rect::default();
            // SAFETY: `r` outlives the call; `hwnd` is a live window owned by this test.
            unsafe { GetWindowRect(self.hwnd, &mut r) };
            [r.left, r.top, r.right, r.bottom]
        }
    }

    impl Drop for TestWindow {
        fn drop(&mut self) {
            // SAFETY: `hwnd` is a live window owned by this test.
            unsafe {
                ShowWindow(self.hwnd, SW_HIDE);
                DestroyWindow(self.hwnd);
            }
        }
    }
}
