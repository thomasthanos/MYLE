//! How much the main window's web view does: all it needs while it is on
//! screen; while it waits in the tray or minimized, nothing is drawn, no
//! animation runs and little stays in memory (trimmed caches, less GPU
//! memory). Its timers go on, slower: the automatic backups are theirs.
use std::sync::atomic::{AtomicBool, Ordering};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
    ICoreWebView2_19,
};
use windows::core::Interface;
/// Whether the web view was last told that nobody sees it.
static HIDDEN: AtomicBool = AtomicBool::new(false);
/// Only a change is passed on: resizing calls this all the time.
pub(crate) fn set_hidden(window: &tauri::WebviewWindow, hidden: bool) {
    if HIDDEN.swap(hidden, Ordering::SeqCst) != hidden {
        rest(window, hidden);
    }
}
/// Any window's web view, asleep or awake.
pub(crate) fn rest(window: &tauri::WebviewWindow, hidden: bool) {
    let _ = window.with_webview(move |webview| {
        let level = if hidden { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW } else { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL };
        let controller = webview.controller();
        // SAFETY: Tauri runs this callback on the web view's UI thread. An older WebView2 without the memory setting keeps its normal memory.
        unsafe {
            let _ = controller.SetIsVisible(!hidden);
            let _ = controller
                .CoreWebView2()
                .and_then(|view| view.cast::<ICoreWebView2_19>())
                .and_then(|view| view.SetMemoryUsageTargetLevel(level));
        }
    });
}
