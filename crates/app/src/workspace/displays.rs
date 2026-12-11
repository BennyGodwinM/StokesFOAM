//! Desktop conventions / BAS-14: windows are restored "clamped to a visible display". The main
//! window does this through Windows' own placement API (`window_placement`); detached tool
//! windows are created by egui/winit, so their rectangles are clamped here, against the list of
//! displays Windows reports (`system_displays`) — or, in tests, any simulated set of displays.
//!
//! All rectangles are `[left, top, right, bottom]` in physical pixels, in desktop (virtual
//! screen) coordinates.

use crate::window_placement::clamp_into;

/// A rectangle in physical pixels: left, top, right, bottom.
pub type PxRect = [i32; 4];

/// One monitor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Display {
    /// The whole monitor.
    pub bounds: PxRect,
    /// The part not covered by the taskbar (where windows are placed).
    pub work: PxRect,
    /// Its native scale (1.0 = 100 %, 2.0 = 200 %).
    pub scale: f32,
}

impl Display {
    /// A display whose work area is all of it.
    pub fn new(bounds: PxRect, scale: f32) -> Self {
        Self {
            bounds,
            work: bounds,
            scale,
        }
    }
}

fn width(r: PxRect) -> i64 {
    (r[2] - r[0]).max(0) as i64
}

fn height(r: PxRect) -> i64 {
    (r[3] - r[1]).max(0) as i64
}

/// The area two rectangles share (0 if they do not overlap).
pub fn overlap_area(a: PxRect, b: PxRect) -> i64 {
    let l = a[0].max(b[0]);
    let t = a[1].max(b[1]);
    let r = a[2].min(b[2]);
    let btm = a[3].min(b[3]);
    width([l, t, r, btm]) * height([l, t, r, btm])
}

/// Squared distance between the centres of two rectangles.
fn centre_distance2(a: PxRect, b: PxRect) -> i64 {
    let ca = ((a[0] + a[2]) as i64, (a[1] + a[3]) as i64);
    let cb = ((b[0] + b[2]) as i64, (b[1] + b[3]) as i64);
    (ca.0 - cb.0).pow(2) + (ca.1 - cb.1).pow(2)
}

/// The display `rect` is on: the one it overlaps most, or — on none (its monitor was unplugged)
/// — the nearest one, as Windows' `MONITOR_DEFAULTTONEAREST` picks.
pub fn nearest_display(rect: PxRect, displays: &[Display]) -> Option<&Display> {
    let best_overlap = displays
        .iter()
        .map(|d| (overlap_area(rect, d.bounds), d))
        .filter(|(area, _)| *area > 0)
        .max_by_key(|(area, _)| *area)
        .map(|(_, d)| d);
    best_overlap.or_else(|| {
        displays
            .iter()
            .min_by_key(|d| centre_distance2(rect, d.bounds))
    })
}

/// `rect` moved (and, only if larger, shrunk) fully into the work area of its display — the
/// display it is on, or the nearest one when its own is gone. No displays known: unchanged.
pub fn clamp_to_displays(rect: PxRect, displays: &[Display]) -> PxRect {
    match nearest_display(rect, displays) {
        Some(display) => clamp_into(rect, display.work),
        None => rect,
    }
}

/// Whether at least `min_visible` pixels square of `rect`'s top band (its title bar, where it
/// is grabbed) lie on some display — a window that fails this cannot be moved by the user.
pub fn grabbable(rect: PxRect, displays: &[Display], min_visible: i32) -> bool {
    let band = [rect[0], rect[1], rect[2], rect[1] + min_visible];
    displays
        .iter()
        .any(|d| overlap_area(band, d.work) >= (min_visible as i64).pow(2))
}

/// The displays Windows reports (`EnumDisplayMonitors`), with their work areas and effective
/// DPI. `None` off Windows, where detached windows are not clamped (no display list is
/// available to the app there).
pub fn system_displays() -> Option<Vec<Display>> {
    #[cfg(windows)]
    {
        win32::displays()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

#[cfg(windows)]
mod win32 {
    use super::Display;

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
    struct MonitorInfo {
        size: u32,
        monitor: Rect,
        work: Rect,
        flags: u32,
    }

    type MonitorEnumProc = unsafe extern "system" fn(isize, isize, *mut Rect, isize) -> i32;

    #[link(name = "user32")]
    extern "system" {
        fn EnumDisplayMonitors(
            hdc: isize,
            clip: *const Rect,
            callback: MonitorEnumProc,
            data: isize,
        ) -> i32;
        fn GetMonitorInfoW(monitor: isize, info: *mut MonitorInfo) -> i32;
    }

    #[link(name = "shcore")]
    extern "system" {
        fn GetDpiForMonitor(monitor: isize, kind: i32, dpi_x: *mut u32, dpi_y: *mut u32) -> i32;
    }

    unsafe extern "system" fn collect(
        monitor: isize,
        _hdc: isize,
        _r: *mut Rect,
        data: isize,
    ) -> i32 {
        // SAFETY: `data` is the `Vec<isize>` `displays` passed in, alive for the enumeration.
        let monitors = unsafe { &mut *(data as *mut Vec<isize>) };
        monitors.push(monitor);
        1
    }

    pub(super) fn displays() -> Option<Vec<Display>> {
        let mut monitors: Vec<isize> = Vec::new();
        // SAFETY: the callback only pushes into `monitors`, which outlives the call.
        let ok = unsafe {
            EnumDisplayMonitors(
                0,
                std::ptr::null(),
                collect,
                &mut monitors as *mut Vec<isize> as isize,
            )
        };
        if ok == 0 || monitors.is_empty() {
            return None;
        }
        let mut out = Vec::with_capacity(monitors.len());
        for monitor in monitors {
            let mut info = MonitorInfo {
                size: std::mem::size_of::<MonitorInfo>() as u32,
                ..Default::default()
            };
            // SAFETY: `info` is valid for the call and `info.size` is set as required.
            if unsafe { GetMonitorInfoW(monitor, &mut info) } == 0 {
                continue;
            }
            let (mut x, mut y) = (0u32, 0u32);
            // SAFETY: both out-pointers are valid for the call.
            let dpi = if unsafe { GetDpiForMonitor(monitor, 0, &mut x, &mut y) } == 0 {
                x
            } else {
                0
            };
            let r = |r: Rect| [r.left, r.top, r.right, r.bottom];
            out.push(Display {
                bounds: r(info.monitor),
                work: r(info.work),
                scale: crate::workspace::scaling::scale_for_dpi(dpi),
            });
        }
        (!out.is_empty()).then_some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 1920 x 1080 primary at 100 % with a 40 px taskbar, and a 4K monitor at 200 % to its
    /// right.
    fn two_monitors() -> Vec<Display> {
        vec![
            Display {
                bounds: [0, 0, 1920, 1080],
                work: [0, 0, 1920, 1040],
                scale: 1.0,
            },
            Display {
                bounds: [1920, -200, 5760, 1960],
                work: [1920, -200, 5760, 1880],
                scale: 2.0,
            },
        ]
    }

    #[test]
    fn test_a_window_on_a_display_stays_where_it_is() {
        let displays = two_monitors();
        let on_primary = [100, 100, 900, 700];
        let on_4k = [3000, 0, 4600, 1200];
        assert_eq!(clamp_to_displays(on_primary, &displays), on_primary);
        assert_eq!(clamp_to_displays(on_4k, &displays), on_4k);
        assert_eq!(nearest_display(on_4k, &displays).unwrap().scale, 2.0);
    }

    /// The 4K monitor is unplugged: a window that was on it comes back fully on the primary,
    /// at its size (shrunk only if it does not fit).
    #[test]
    fn test_a_window_on_a_monitor_that_is_gone_is_pulled_onto_the_nearest() {
        let primary_only = vec![two_monitors()[0]];
        let was_on_4k = [3000, 0, 3800, 600];
        assert_eq!(
            clamp_to_displays(was_on_4k, &primary_only),
            [1120, 0, 1920, 600]
        );
        let huge = [2500, -100, 6000, 2100];
        assert_eq!(clamp_to_displays(huge, &primary_only), [0, 0, 1920, 1040]);
    }

    /// A window straddling two monitors belongs to the one with most of it, and is clamped into
    /// that one's work area (out of the taskbar too).
    #[test]
    fn test_a_straddling_window_goes_to_the_display_with_most_of_it() {
        let displays = two_monitors();
        let mostly_left = [1500, 600, 2000, 1100];
        assert_eq!(nearest_display(mostly_left, &displays).unwrap().scale, 1.0);
        assert_eq!(
            clamp_to_displays(mostly_left, &displays),
            [1420, 540, 1920, 1040]
        );
        let mostly_right = [1800, 100, 2600, 500];
        assert_eq!(nearest_display(mostly_right, &displays).unwrap().scale, 2.0);
        assert_eq!(
            clamp_to_displays(mostly_right, &displays),
            [1920, 100, 2720, 500]
        );
    }

    /// A monitor to the left of the primary (negative coordinates) and one above it.
    #[test]
    fn test_negative_coordinates_and_stacked_monitors() {
        let displays = vec![
            Display::new([-2560, 0, 0, 1440], 1.25),
            Display::new([0, 0, 1920, 1080], 1.0),
            Display::new([0, -1080, 1920, 0], 1.5),
        ];
        assert_eq!(
            clamp_to_displays([-2000, 100, -1000, 900], &displays),
            [-2000, 100, -1000, 900]
        );
        // Far above everything: the monitor above the primary is the nearest.
        assert_eq!(
            clamp_to_displays([200, -5000, 1000, -4400], &displays),
            [200, -1080, 1000, -480]
        );
        assert!(grabbable([-2000, 100, -1000, 900], &displays, 32));
        assert!(!grabbable([200, -5000, 1000, -4400], &displays, 32));
    }

    #[test]
    fn test_no_displays_known_leaves_the_rect_alone() {
        assert_eq!(clamp_to_displays([1, 2, 3, 4], &[]), [1, 2, 3, 4]);
        assert!(nearest_display([1, 2, 3, 4], &[]).is_none());
    }
}
