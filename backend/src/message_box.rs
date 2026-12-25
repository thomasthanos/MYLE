//! Windows' own message box, for the moments MYLE has no window to say it in:
//! it could not open one, or its page does not answer.
use windows_sys::Win32::UI::WindowsAndMessaging::{
    IDYES, MB_DEFBUTTON2, MB_ICONERROR, MB_ICONWARNING, MB_OK, MB_SETFOREGROUND, MB_YESNO, MESSAGEBOX_STYLE, MessageBoxW,
};

fn show(title: &str, text: &str, style: MESSAGEBOX_STYLE) -> i32 {
    let wide = |text: &str| text.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let (title, text) = (wide(title), wide(text));
    // SAFETY: both strings are NUL-terminated and outlive the call, which returns once the box is closed.
    unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), style | MB_SETFOREGROUND) }
}
/// Something went wrong and there is nothing to choose.
pub(crate) fn tell(title: &str, text: &str) {
    show(title, text, MB_OK | MB_ICONERROR);
}
/// Yes or no; No unless the user says otherwise.
pub(crate) fn ask(title: &str, text: &str) -> bool {
    show(title, text, MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2) == IDYES
}
