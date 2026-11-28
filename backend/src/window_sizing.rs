//! Centers the main window on the selected display and sizes it in physical pixels.
use tauri::{LogicalSize, Manager, Monitor, PhysicalSize, Runtime, WebviewWindow};

use crate::window_placement::{cursor_monitor, place_on_monitor};

pub const SPLASH_SIZE: LogicalSize<f64> = LogicalSize::new(300.0, 380.0);
/// Never cover more than this share of the work area (taskbar excluded).
const MAX_WORK_AREA_PERCENT: u32 = 95;
/// Screens below 1080p get this share of their work area.
const SMALL_SCREEN_PERCENT: u32 = 90;
/// The smallest the main window may be, in logical pixels (`min_inner_size`).
pub const MIN_WIDTH: f64 = 800.0;
pub const MIN_HEIGHT: f64 = 500.0;
/// The size the window really takes: `target` (already within the work
/// area), but never below its minimum in physical pixels, which Windows
/// would enlarge it to anyway, even past the work area.
pub fn fitted_size(target: (u32, u32), minimum: (u32, u32)) -> (u32, u32) {
    (target.0.max(minimum.0), target.1.max(minimum.1))
}
/// Window size for a monitor, in physical pixels.
///
/// The monitor's short side determines the size tier. Above the small-screen
/// tier, displays with an aspect ratio of 2:1 or wider use it to set the width.
pub fn target_size(monitor: (u32, u32), work_area: (u32, u32)) -> (u32, u32) {
    let short_side = monitor.0.min(monitor.1);
    let (width, height) = match short_side {
        2160.. => (2560, 1440),
        1440.. => (1920, 1080),
        1080.. => (1280, 720),
        _ => (
            percent(work_area.0, SMALL_SCREEN_PERCENT),
            percent(work_area.1, SMALL_SCREEN_PERCENT),
        ),
    };
    let height = height.min(percent(work_area.1, MAX_WORK_AREA_PERCENT));
    let width = if short_side >= 1080 && monitor.0 / 2 >= monitor.1 {
        (u64::from(monitor.0) * u64::from(height) / u64::from(monitor.1)) as u32
    } else {
        width
    };
    (width.min(percent(work_area.0, MAX_WORK_AREA_PERCENT)), height)
}
fn percent(value: u32, pct: u32) -> u32 {
    value * pct / 100
}
/// Places the hidden splash on the display under the pointer before it opens.
pub fn center_splash<R: Runtime>(
    window: &WebviewWindow<R>,
    monitor: Option<Monitor>,
) -> tauri::Result<()> {
    let Some(monitor) = monitor else {
        return window.center();
    };
    place_on_monitor(window, &monitor, SPLASH_SIZE.to_physical(monitor.scale_factor()))
}

/// Fits the main window to the splash's display, or to the cursor's display
/// when the splash is unavailable.
pub fn fit_to_screen<R: Runtime>(
    window: &WebviewWindow<R>,
    splash_monitor: Option<Monitor>,
) -> tauri::Result<()> {
    let Some(monitor) = splash_monitor.or_else(|| cursor_monitor(window.app_handle())) else {
        return window.center();
    };
    let screen = monitor.size();
    let work = monitor.work_area();
    let scale = monitor.scale_factor();
    let minimum = ((MIN_WIDTH * scale).round() as u32, (MIN_HEIGHT * scale).round() as u32);
    let (width, height) = fitted_size(
        target_size((screen.width, screen.height), (work.size.width, work.size.height)),
        minimum,
    );
    place_on_monitor(window, &monitor, PhysicalSize::new(width, height))
}

#[cfg(test)]
mod tests {
    use super::{SPLASH_SIZE, fitted_size, target_size};
    use crate::window_placement::centered_position;
    use tauri::{PhysicalPosition, PhysicalSize};

    #[test]
    fn splash_centers_on_a_secondary_display_at_its_dpi() {
        let splash = SPLASH_SIZE.to_physical(1.5);
        assert_eq!(splash, PhysicalSize::new(450, 570));
        let position = centered_position(
            PhysicalPosition::new(-1920, -300),
            PhysicalSize::new(1920, 1032),
            splash,
        );
        assert_eq!(position, PhysicalPosition::new(-1185, -69));
    }

    #[test]
    fn an_oversized_window_keeps_its_edges_on_the_selected_display() {
        let origin = PhysicalPosition::new(3840, 260);
        let position = centered_position(
            origin,
            PhysicalSize::new(1024, 552),
            PhysicalSize::new(1200, 750),
        );
        assert_eq!(position, origin);
    }

    #[test]
    fn the_minimum_size_counts_at_high_scaling() {
        // 1080p at 200%: the 800x500 minimum is 1600x1000 physical pixels.
        let target = target_size((1920, 1080), (1920, 1032));
        assert_eq!(fitted_size(target, (1600, 1000)), (1600, 1000));
        // 720p at 150%: the minimum (1200x750) is larger than the screen; the window takes it all the same.
        assert_eq!(fitted_size((1094, 619), (1200, 750)), (1200, 750));
        // At 100% nothing changes.
        assert_eq!(fitted_size(target, (800, 500)), target);
    }
    // Work areas assume a 48px taskbar at 100% scaling.
    #[test]
    fn uhd_4k_opens_at_1440p() {
        assert_eq!(target_size((3840, 2160), (3840, 2112)), (2560, 1440));
    }
    #[test]
    fn qhd_2k_opens_at_1080p() {
        assert_eq!(target_size((2560, 1440), (2560, 1392)), (1920, 1080));
    }
    #[test]
    fn full_hd_opens_at_720p() {
        assert_eq!(target_size((1920, 1080), (1920, 1032)), (1280, 720));
    }
    #[test]
    fn ultrawide_uses_its_height_class_and_aspect_ratio() {
        for (monitor, expected) in [
            ((2560, 1080), (1706, 720)),
            ((3440, 1440), (2580, 1080)),
            ((3840, 1600), (2592, 1080)),
            ((5120, 2160), (3413, 1440)),
            ((3840, 1080), (2560, 720)),
            ((5120, 1440), (3840, 1080)),
            ((7680, 2160), (5120, 1440)),
        ] {
            let work_area = (monitor.0, monitor.1 - 48);
            assert_eq!(target_size(monitor, work_area), expected, "{monitor:?}");
        }
    }
    #[test]
    fn ultrawide_accounts_for_a_reduced_work_area() {
        assert_eq!(target_size((3440, 1440), (3440, 960)), (2178, 912));
        assert_eq!(target_size((3440, 1440), (2400, 1392)), (2280, 1080));
    }
    #[test]
    fn portrait_screen_is_clamped_to_its_width() {
        assert_eq!(target_size((1440, 2560), (1440, 2512)), (1368, 1080));
    }
    #[test]
    fn small_screens_use_most_of_the_work_area() {
        assert_eq!(target_size((1366, 768), (1366, 720)), (1229, 648));
        assert_eq!(target_size((1024, 600), (1024, 552)), (921, 496));
    }
    #[test]
    fn never_exceeds_the_work_area() {
        // 4K panel with a huge taskbar and 1440p would not fit vertically.
        let (w, h) = target_size((3840, 2160), (3840, 1400));
        assert_eq!((w, h), (2560, 1330));
    }
}
