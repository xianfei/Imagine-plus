use objc2::MainThreadMarker;
use objc2_app_kit::{NSWindow, NSWindowButton, NSWindowStyleMask};
use tauri::LogicalPosition;

/// Match the 50 pt action bar in ActionBar.less using this Mac's AppKit metrics.
pub fn traffic_light_position() -> Option<LogicalPosition<f64>> {
    const TOOLBAR_HEIGHT: f64 = 50.0;
    let main_thread = MainThreadMarker::new()?;
    let style = NSWindowStyleMask::Titled
        | NSWindowStyleMask::Closable
        | NSWindowStyleMask::Miniaturizable
        | NSWindowStyleMask::Resizable;
    // A zero-height content rect with a normal title bar gives just the bar height.
    let title_bar =
        NSWindow::frameRectForContentRect_styleMask(Default::default(), style, main_thread);
    let close = NSWindow::standardWindowButton_forStyleMask(
        NSWindowButton::CloseButton,
        style,
        main_thread,
    )?;

    // Wry sizes the title-bar container to button height + inset, keeping
    // the button center half a native title-bar height above its bottom.
    let inset_y = (TOOLBAR_HEIGHT + title_bar.size.height) / 2.0 - close.frame().size.height;
    Some(LogicalPosition::new(15.0, inset_y))
}
