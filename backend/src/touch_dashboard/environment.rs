//! The WebView2 environment the dashboard is made in: the main window's own,
//! with one answer changed. Its controller options say
//! `AllowHostInputProcessing`, so touches pass through this process, where
//! `guard` can keep them from taking the focus. Wry has no setting for it, but
//! it takes a ready environment and asks that for the options.
//!
//! Only the dashboard gets this environment; the other windows stay as they are.
use std::sync::mpsc;
use std::time::Duration;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::IStream;
use windows::core::{IUnknown, Interface, PCWSTR, PWSTR, Ref, Result, implement};

const PATIENCE: Duration = Duration::from_secs(5);

/// On its way to the window's builder.
pub(super) struct Environment(pub(super) ICoreWebView2Environment);
// SAFETY: nothing is called on it where it passes through. It is made, used and let go of on the UI thread, and the one
// thing another thread may touch is the count of references of our own object below, which is atomic.
unsafe impl Send for Environment {}

/// Not from the UI thread, which answers.
pub(super) fn with_host_input(main: &tauri::WebviewWindow) -> std::result::Result<Environment, String> {
    let (tell, told) = mpsc::channel();
    main.with_webview(move |webview| {
        let made = webview.environment().cast().map(|inner| {
            let ours: ICoreWebView2Environment10 = HostInput { inner }.into();
            Environment(ours.into())
        });
        let _ = tell.send(made);
    })
    .map_err(|error| error.to_string())?;
    told.recv_timeout(PATIENCE)
        .map_err(|_| "The main window did not answer.".to_string())?
        .map_err(|error| format!("This version of WebView2 is too old: {error}"))
}

#[implement(ICoreWebView2Environment10, Agile = false)]
struct HostInput {
    inner: ICoreWebView2Environment10,
}

impl ICoreWebView2Environment10_Impl for HostInput_Impl {
    /// The one answer that is ours. An older WebView2 without the setting is
    /// an error here: a dashboard that takes the focus is worse than none.
    fn CreateCoreWebView2ControllerOptions(&self) -> Result<ICoreWebView2ControllerOptions> {
        // SAFETY: new options, which nobody else has yet.
        unsafe {
            let options = self.inner.CreateCoreWebView2ControllerOptions()?;
            options.cast::<ICoreWebView2ControllerOptions4>()?.SetAllowHostInputProcessing(true)?;
            Ok(options)
        }
    }
    fn CreateCoreWebView2ControllerWithOptions(
        &self,
        parent: HWND,
        options: Ref<ICoreWebView2ControllerOptions>,
        done: Ref<ICoreWebView2CreateCoreWebView2ControllerCompletedHandler>,
    ) -> Result<()> {
        // SAFETY: here and in everything below: the caller's own arguments, passed on as they came.
        unsafe { self.inner.CreateCoreWebView2ControllerWithOptions(parent, options.as_ref(), done.as_ref()) }
    }
    fn CreateCoreWebView2CompositionControllerWithOptions(
        &self,
        parent: HWND,
        options: Ref<ICoreWebView2ControllerOptions>,
        done: Ref<ICoreWebView2CreateCoreWebView2CompositionControllerCompletedHandler>,
    ) -> Result<()> {
        unsafe { self.inner.CreateCoreWebView2CompositionControllerWithOptions(parent, options.as_ref(), done.as_ref()) }
    }
}

impl ICoreWebView2Environment_Impl for HostInput_Impl {
    fn CreateCoreWebView2Controller(
        &self,
        parent: HWND,
        done: Ref<ICoreWebView2CreateCoreWebView2ControllerCompletedHandler>,
    ) -> Result<()> {
        unsafe { self.inner.CreateCoreWebView2Controller(parent, done.as_ref()) }
    }
    fn CreateWebResourceResponse(
        &self,
        content: Ref<IStream>,
        status: i32,
        reason: &PCWSTR,
        headers: &PCWSTR,
    ) -> Result<ICoreWebView2WebResourceResponse> {
        unsafe { self.inner.CreateWebResourceResponse(content.as_ref(), status, *reason, *headers) }
    }
    fn BrowserVersionString(&self, version: *mut PWSTR) -> Result<()> {
        unsafe { self.inner.BrowserVersionString(version) }
    }
    fn add_NewBrowserVersionAvailable(
        &self,
        handler: Ref<ICoreWebView2NewBrowserVersionAvailableEventHandler>,
        token: *mut i64,
    ) -> Result<()> {
        unsafe { self.inner.add_NewBrowserVersionAvailable(handler.as_ref(), token) }
    }
    fn remove_NewBrowserVersionAvailable(&self, token: i64) -> Result<()> {
        unsafe { self.inner.remove_NewBrowserVersionAvailable(token) }
    }
}

impl ICoreWebView2Environment2_Impl for HostInput_Impl {
    fn CreateWebResourceRequest(
        &self,
        uri: &PCWSTR,
        method: &PCWSTR,
        body: Ref<IStream>,
        headers: &PCWSTR,
    ) -> Result<ICoreWebView2WebResourceRequest> {
        unsafe { self.inner.CreateWebResourceRequest(*uri, *method, body.as_ref(), *headers) }
    }
}

impl ICoreWebView2Environment3_Impl for HostInput_Impl {
    fn CreateCoreWebView2CompositionController(
        &self,
        parent: HWND,
        done: Ref<ICoreWebView2CreateCoreWebView2CompositionControllerCompletedHandler>,
    ) -> Result<()> {
        unsafe { self.inner.CreateCoreWebView2CompositionController(parent, done.as_ref()) }
    }
    fn CreateCoreWebView2PointerInfo(&self) -> Result<ICoreWebView2PointerInfo> {
        unsafe { self.inner.CreateCoreWebView2PointerInfo() }
    }
}

impl ICoreWebView2Environment4_Impl for HostInput_Impl {
    fn GetAutomationProviderForWindow(&self, window: HWND) -> Result<IUnknown> {
        unsafe { self.inner.GetAutomationProviderForWindow(window) }
    }
}

impl ICoreWebView2Environment5_Impl for HostInput_Impl {
    fn add_BrowserProcessExited(
        &self,
        handler: Ref<ICoreWebView2BrowserProcessExitedEventHandler>,
        token: *mut i64,
    ) -> Result<()> {
        unsafe { self.inner.add_BrowserProcessExited(handler.as_ref(), token) }
    }
    fn remove_BrowserProcessExited(&self, token: i64) -> Result<()> {
        unsafe { self.inner.remove_BrowserProcessExited(token) }
    }
}

impl ICoreWebView2Environment6_Impl for HostInput_Impl {
    fn CreatePrintSettings(&self) -> Result<ICoreWebView2PrintSettings> {
        unsafe { self.inner.CreatePrintSettings() }
    }
}

impl ICoreWebView2Environment7_Impl for HostInput_Impl {
    fn UserDataFolder(&self, folder: *mut PWSTR) -> Result<()> {
        unsafe { self.inner.UserDataFolder(folder) }
    }
}

impl ICoreWebView2Environment8_Impl for HostInput_Impl {
    fn add_ProcessInfosChanged(
        &self,
        handler: Ref<ICoreWebView2ProcessInfosChangedEventHandler>,
        token: *mut i64,
    ) -> Result<()> {
        unsafe { self.inner.add_ProcessInfosChanged(handler.as_ref(), token) }
    }
    fn remove_ProcessInfosChanged(&self, token: i64) -> Result<()> {
        unsafe { self.inner.remove_ProcessInfosChanged(token) }
    }
    fn GetProcessInfos(&self) -> Result<ICoreWebView2ProcessInfoCollection> {
        unsafe { self.inner.GetProcessInfos() }
    }
}

impl ICoreWebView2Environment9_Impl for HostInput_Impl {
    fn CreateContextMenuItem(
        &self,
        label: &PCWSTR,
        icon: Ref<IStream>,
        kind: COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND,
    ) -> Result<ICoreWebView2ContextMenuItem> {
        unsafe { self.inner.CreateContextMenuItem(*label, icon.as_ref(), kind) }
    }
}
