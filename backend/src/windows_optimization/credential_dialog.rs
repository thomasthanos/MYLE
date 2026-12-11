//! The elevated Auto-Logon helper's native MYLE password window.
use std::cell::Cell;
use std::mem::size_of;
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{
    ERROR_INVALID_PARAMETER, ERROR_INVALID_WINDOW_HANDLE, GetLastError, HWND, LPARAM, RECT, WPARAM,
};
use windows_sys::Win32::Graphics::Dwm::{
    DWMWA_BORDER_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_ROUND, DwmSetWindowAttribute,
};
use windows_sys::Win32::Graphics::Gdi::{
    CreateSolidBrush, DT_CENTER, DT_SINGLELINE, DT_VCENTER, DeleteObject, DrawFocusRect, DrawTextW,
    FillRect, GetMonitorInfoW, GetStockObject, HBRUSH, HDC, MONITOR_DEFAULTTONEAREST, MONITORINFO,
    MonitorFromWindow, NULL_PEN, RoundRect, SelectObject, SetBkColor, SetBkMode, SetTextColor,
    TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::SystemServices::{SS_ENDELLIPSIS, SS_NOPREFIX};
use windows_sys::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows_sys::Win32::UI::Controls::{
    DRAWITEMSTRUCT, EM_EMPTYUNDOBUFFER, EM_SETLIMITTEXT, ODS_FOCUS, ODS_SELECTED,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    BS_DEFPUSHBUTTON, BS_OWNERDRAW, DM_SETDEFID, DS_CENTER, DS_MODALFRAME, DS_SETFONT,
    DS_SETFOREGROUND, DialogBoxIndirectParamW, ES_AUTOHSCROLL, ES_PASSWORD, EndDialog, GetDlgItem,
    GetDlgItemTextW, GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId, IDCANCEL, IDOK,
    IsIconic, SPI_GETHIGHCONTRAST, SW_SHOW, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW,
    SendDlgItemMessageW, SendMessageW, SetDlgItemTextW, SetWindowLongPtrW, SetWindowPos,
    ShowWindow, SystemParametersInfoW, WM_CLOSE, WM_COMMAND, WM_CTLCOLORDLG, WM_CTLCOLOREDIT,
    WM_CTLCOLORSTATIC, WM_DRAWITEM, WM_INITDIALOG, WS_BORDER, WS_CAPTION, WS_CHILD,
    WS_EX_CLIENTEDGE, WS_EX_DLGMODALFRAME, WS_POPUP, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE,
};
use windows_sys::w;

pub(super) const PASSWORD_CAPACITY: usize = 257;
const PASSWORD_ID: i32 = 100;
const NAME_ID: i32 = 101;
const HINT_ID: i32 = 102;
const CHANGE_NAME_ID: i32 = 103;
const DIALOG_STATE: i32 = (2 * size_of::<isize>()) as i32;
const DIALOG_ERROR: isize = 3;
const SURFACE: u32 = 0x0022_1d19;
const INPUT: u32 = 0x0034_2d26;
const TEXT: u32 = 0x00f6_f3ef;

struct DialogState<'a> {
    owner: HWND,
    show: bool,
    password: *mut u16,
    names: &'a [String],
    choice: Cell<usize>,
    colors: Option<Colors>,
}

pub(super) fn verified_owner(raw: isize, parent_pid: u32) -> HWND {
    let owner = raw as HWND;
    let mut pid = 0;
    if parent_pid != 0
        && !owner.is_null()
        && unsafe { GetWindowThreadProcessId(owner, &mut pid) } != 0
        && pid == parent_pid
    {
        owner
    } else {
        null_mut()
    }
}

/// Writes directly into the caller's wipe-on-drop buffer when submitted.
pub(super) fn request_password(
    owner: HWND,
    names: &[String],
    password_hint: &str,
    password: &mut [u16; PASSWORD_CAPACITY],
) -> Result<Option<usize>, u32> {
    if names.is_empty() {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let colors = Colors::create();
    let template = dialog_template(names, password_hint, colors.is_some());
    let mut state = DialogState {
        owner,
        show: true,
        password: password.as_mut_ptr(),
        names,
        choice: Cell::new(0),
        colors,
    };
    // The aligned template and callback data outlive the modal dialog.
    let result = unsafe {
        DialogBoxIndirectParamW(
            GetModuleHandleW(std::ptr::null()),
            template.as_ptr().cast(),
            owner,
            Some(dialog_proc),
            (&mut state as *mut DialogState<'_>) as LPARAM,
        )
    };
    match result {
        result if result == IDOK as isize => Ok(Some(state.choice.get())),
        result if result == IDCANCEL as isize => Ok(None),
        -1 => Err(unsafe { GetLastError() }),
        _ => Err(ERROR_INVALID_WINDOW_HANDLE),
    }
}

unsafe extern "system" fn dialog_proc(
    dialog: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> isize {
    if message == WM_INITDIALOG {
        let state = unsafe { &*(lparam as *const DialogState<'_>) };
        unsafe {
            SetWindowLongPtrW(dialog, DIALOG_STATE, lparam);
            let edit = GetDlgItem(dialog, PASSWORD_ID);
            if edit.is_null() {
                EndDialog(dialog, DIALOG_ERROR);
                return 1;
            }
            SendDlgItemMessageW(
                dialog,
                PASSWORD_ID,
                EM_SETLIMITTEXT,
                PASSWORD_CAPACITY - 1,
                0,
            );
            SendMessageW(dialog, DM_SETDEFID, IDOK as usize, 0);
            if state.colors.is_some() {
                let dark = 1i32;
                let rounded = DWMWCP_ROUND;
                let border = INPUT;
                DwmSetWindowAttribute(
                    dialog,
                    DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
                    (&dark as *const i32).cast(),
                    size_of::<i32>() as u32,
                );
                DwmSetWindowAttribute(
                    dialog,
                    DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                    (&rounded as *const i32).cast(),
                    size_of::<i32>() as u32,
                );
                DwmSetWindowAttribute(
                    dialog,
                    DWMWA_BORDER_COLOR as u32,
                    (&border as *const u32).cast(),
                    size_of::<u32>() as u32,
                );
            }
            if state.show {
                show_over_owner(dialog, state.owner);
            }
            SetFocus(edit);
        }
        return 0;
    }
    let state =
        unsafe { (GetWindowLongPtrW(dialog, DIALOG_STATE) as *const DialogState<'_>).as_ref() };
    let Some(state) = state else { return 0 };
    match message {
        WM_COMMAND if wparam as u16 == CHANGE_NAME_ID as u16 => unsafe {
            let next = (state.choice.get() + 1) % state.names.len();
            let label: Vec<u16> = state.names[next].encode_utf16().chain(Some(0)).collect();
            if SetDlgItemTextW(dialog, NAME_ID, label.as_ptr()) != 0 {
                state.choice.set(next);
            }
            1
        },
        WM_COMMAND if wparam as u16 == IDOK as u16 => unsafe {
            let written = GetDlgItemTextW(
                dialog,
                PASSWORD_ID,
                state.password,
                PASSWORD_CAPACITY as i32,
            );
            if written == 0 {
                SetDlgItemTextW(
                    dialog,
                    HINT_ID,
                    w!("Enter the account password to continue."),
                );
                SetFocus(GetDlgItem(dialog, PASSWORD_ID));
                return 1;
            }
            clear_password_control(dialog);
            EndDialog(dialog, IDOK as isize);
            1
        },
        WM_CLOSE => unsafe {
            clear_password_control(dialog);
            EndDialog(dialog, IDCANCEL as isize);
            1
        },
        WM_COMMAND if wparam as u16 == IDCANCEL as u16 => unsafe {
            clear_password_control(dialog);
            EndDialog(dialog, IDCANCEL as isize);
            1
        },
        _ => state
            .colors
            .as_ref()
            .map_or(0, |colors| colors.paint(message, wparam, lparam)),
    }
}

unsafe fn show_over_owner(dialog: HWND, owner: HWND) {
    let mut bounds = RECT::default();
    let mut position = RECT::default();
    let mut flags = SWP_NOSIZE | SWP_NOZORDER | SWP_SHOWWINDOW | SWP_NOMOVE;
    let (mut x, mut y) = (0, 0);
    unsafe {
        if !owner.is_null()
            && IsIconic(owner) == 0
            && GetWindowRect(owner, &mut bounds) != 0
            && GetWindowRect(dialog, &mut position) != 0
        {
            let (width, height) = (
                position.right - position.left,
                position.bottom - position.top,
            );
            x = bounds.left + (bounds.right - bounds.left - width) / 2;
            y = bounds.top + (bounds.bottom - bounds.top - height) / 2;
            let mut monitor = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(
                MonitorFromWindow(owner, MONITOR_DEFAULTTONEAREST),
                &mut monitor,
            ) != 0
            {
                let area = monitor.rcWork;
                x = x.clamp(area.left, (area.right - width).max(area.left));
                y = y.clamp(area.top, (area.bottom - height).max(area.top));
            }
            flags &= !SWP_NOMOVE;
        }
        // Consume any inherited SW_HIDE first, then show this popup explicitly.
        ShowWindow(dialog, SW_SHOW);
        SetWindowPos(dialog, null_mut(), x, y, 0, 0, flags);
    }
}

unsafe fn clear_password_control(dialog: HWND) {
    unsafe {
        SetDlgItemTextW(dialog, PASSWORD_ID, w!(""));
        SendDlgItemMessageW(dialog, PASSWORD_ID, EM_EMPTYUNDOBUFFER, 0, 0);
    }
}

struct Colors {
    surface: HBRUSH,
    input: HBRUSH,
    action: HBRUSH,
    pressed: HBRUSH,
}
impl Colors {
    fn create() -> Option<Self> {
        let mut contrast = HIGHCONTRASTW {
            cbSize: size_of::<HIGHCONTRASTW>() as u32,
            ..Default::default()
        };
        let settings_read = unsafe {
            SystemParametersInfoW(
                SPI_GETHIGHCONTRAST,
                contrast.cbSize,
                (&mut contrast as *mut HIGHCONTRASTW).cast(),
                0,
            )
        };
        if settings_read == 0 || contrast.dwFlags & HCF_HIGHCONTRASTON != 0 {
            return None;
        }
        let colors = unsafe {
            Self {
                surface: CreateSolidBrush(SURFACE),
                input: CreateSolidBrush(INPUT),
                action: CreateSolidBrush(0x00d9_6950),
                pressed: CreateSolidBrush(0x00ba_553e),
            }
        };
        [colors.surface, colors.input, colors.action, colors.pressed]
            .into_iter()
            .all(|brush| !brush.is_null())
            .then_some(colors)
    }

    fn paint(&self, message: u32, wparam: WPARAM, lparam: LPARAM) -> isize {
        match message {
            WM_CTLCOLORDLG => self.surface as isize,
            WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT => {
                let edit = message == WM_CTLCOLOREDIT;
                let dc = wparam as HDC;
                unsafe {
                    SetTextColor(dc, TEXT);
                    SetBkColor(dc, if edit { INPUT } else { SURFACE });
                }
                (if edit { self.input } else { self.surface }) as isize
            }
            WM_DRAWITEM => unsafe { self.draw_button(lparam as *const DRAWITEMSTRUCT) },
            _ => 0,
        }
    }

    unsafe fn draw_button(&self, item: *const DRAWITEMSTRUCT) -> isize {
        let Some(item) = (unsafe { item.as_ref() }) else {
            return 0;
        };
        let label = match item.CtlID as i32 {
            IDOK => w!("Verify and enable"),
            IDCANCEL => w!("Cancel"),
            CHANGE_NAME_ID => w!("Change"),
            _ => return 0,
        };
        let primary = item.CtlID == IDOK as u32;
        let fill = match (primary, item.itemState & ODS_SELECTED != 0) {
            (true, true) => self.pressed,
            (true, false) => self.action,
            (false, _) => self.input,
        };
        let mut rect = item.rcItem;
        unsafe {
            FillRect(item.hDC, &rect, self.surface);
            let brush = SelectObject(item.hDC, fill);
            let pen = SelectObject(item.hDC, GetStockObject(NULL_PEN));
            let radius = (rect.bottom - rect.top) / 2;
            RoundRect(
                item.hDC,
                rect.left,
                rect.top,
                rect.right,
                rect.bottom,
                radius,
                radius,
            );
            SelectObject(item.hDC, pen);
            SelectObject(item.hDC, brush);
            SetTextColor(item.hDC, TEXT);
            SetBkMode(item.hDC, TRANSPARENT as i32);
            DrawTextW(
                item.hDC,
                label,
                -1,
                &mut rect,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
            if item.itemState & ODS_FOCUS != 0 {
                rect.left += 3;
                rect.top += 3;
                rect.right -= 3;
                rect.bottom -= 3;
                DrawFocusRect(item.hDC, &rect);
            }
        }
        1
    }
}
impl Drop for Colors {
    fn drop(&mut self) {
        for brush in [self.surface, self.input, self.action, self.pressed] {
            if !brush.is_null() {
                unsafe { DeleteObject(brush) };
            }
        }
    }
}

const STATIC: u16 = 0x0082;
const EDIT: u16 = 0x0081;
const BUTTON: u16 = 0x0080;

fn dialog_template(names: &[String], password_hint: &str, themed: bool) -> Vec<u32> {
    let button = if themed { BS_OWNERDRAW } else { 0 } as u32;
    let default_button = if themed {
        BS_OWNERDRAW
    } else {
        BS_DEFPUSHBUTTON
    } as u32;
    let has_alternative_name = names.len() > 1;
    let mut controls = vec![
        (
            STATIC,
            0,
            SS_NOPREFIX,
            0,
            [14, 13, 236, 13],
            "Windows Auto-Logon",
        ),
        (STATIC, 0, 0, 0, [14, 37, 236, 10], "Sign-in name"),
        (
            STATIC,
            NAME_ID as u16,
            SS_NOPREFIX | SS_ENDELLIPSIS,
            0,
            [14, 51, if has_alternative_name { 174 } else { 236 }, 14],
            names[0].as_str(),
        ),
    ];
    if has_alternative_name {
        controls.push((
            BUTTON,
            CHANGE_NAME_ID as u16,
            WS_TABSTOP | button,
            0,
            [196, 46, 54, 18],
            "&Change",
        ));
    }
    controls.extend([
        (STATIC, 0, 0, 0, [14, 72, 236, 10], "&Password"),
        (
            EDIT,
            PASSWORD_ID as u16,
            WS_TABSTOP | (ES_PASSWORD | ES_AUTOHSCROLL) as u32 | if themed { WS_BORDER } else { 0 },
            if themed { 0 } else { WS_EX_CLIENTEDGE },
            [14, 84, 236, 18],
            "",
        ),
        (
            STATIC,
            HINT_ID as u16,
            SS_NOPREFIX,
            0,
            [14, 109, 236, 21],
            password_hint,
        ),
        (
            BUTTON,
            IDCANCEL as u16,
            WS_TABSTOP | button,
            0,
            [82, 138, 64, 19],
            "Cancel",
        ),
        (
            BUTTON,
            IDOK as u16,
            WS_TABSTOP | default_button,
            0,
            [154, 138, 96, 19],
            "Verify and enable",
        ),
    ]);
    let mut words = Vec::new();
    let frame = if themed {
        WS_BORDER
    } else {
        WS_CAPTION | WS_SYSMENU | DS_MODALFRAME as u32
    };
    push_dword(
        &mut words,
        WS_POPUP | frame | (DS_SETFONT | DS_CENTER | DS_SETFOREGROUND) as u32,
    );
    push_dword(&mut words, if themed { 0 } else { WS_EX_DLGMODALFRAME });
    words.extend([controls.len() as u16, 0, 0, 264, 170, 0, 0]);
    push_text(&mut words, "MYLE | Windows Auto-Logon");
    words.push(10);
    push_text(&mut words, "Segoe UI");

    for (class, id, style, extra_style, position, label) in controls {
        align_dword(&mut words);
        push_dword(&mut words, WS_CHILD | WS_VISIBLE | style);
        push_dword(&mut words, extra_style);
        words.extend(position);
        words.extend([id, 0xffff, class]);
        push_text(&mut words, label);
        words.push(0);
    }
    align_dword(&mut words);
    words
        .chunks_exact(2)
        .map(|pair| u32::from(pair[0]) | (u32::from(pair[1]) << 16))
        .collect()
}

fn align_dword(words: &mut Vec<u16>) {
    if !words.len().is_multiple_of(2) {
        words.push(0);
    }
}

fn push_dword(words: &mut Vec<u16>, value: u32) {
    words.extend([value as u16, (value >> 16) as u16]);
}

fn push_text(words: &mut Vec<u16>, value: &str) {
    words.extend(value.encode_utf16().take_while(|word| *word != 0));
    words.push(0);
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateDialogIndirectParamW, DestroyWindow, GWL_STYLE, GetWindowLongW, IsWindowVisible,
    };

    #[test]
    fn password_popup_masks_the_input_and_switches_the_displayed_name() {
        let names = [
            "Microsoft account email (user@example.test)".into(),
            "WORKSTATION\\User".into(),
        ];
        let hint = "Use your Microsoft account password.";
        let mut template = dialog_template(&names, hint, true);
        // Validate the real controls without popping up a window during tests.
        template[0] &= !(DS_SETFOREGROUND as u32);
        let mut buffer = [0; PASSWORD_CAPACITY];
        let mut state = DialogState {
            owner: null_mut(),
            show: false,
            password: buffer.as_mut_ptr(),
            names: &names,
            choice: Cell::new(0),
            colors: None,
        };
        unsafe {
            let dialog = CreateDialogIndirectParamW(
                GetModuleHandleW(std::ptr::null()),
                template.as_ptr().cast(),
                null_mut(),
                Some(dialog_proc),
                (&mut state as *mut DialogState<'_>) as LPARAM,
            );
            assert!(!dialog.is_null(), "Windows rejected the dialog template");
            let edit = GetDlgItem(dialog, PASSWORD_ID);
            let visible = IsWindowVisible(dialog);
            let style = GetWindowLongW(edit, GWL_STYLE);
            assert_eq!(verified_owner(dialog as isize, std::process::id()), dialog);
            assert!(verified_owner(dialog as isize, 0).is_null());
            SendMessageW(dialog, WM_COMMAND, CHANGE_NAME_ID as usize, 0);
            let mut selected = [0u16; 128];
            let selected_len = GetDlgItemTextW(
                dialog,
                NAME_ID,
                selected.as_mut_ptr(),
                selected.len() as i32,
            );
            let mut hint_buffer = [0u16; 128];
            let hint_len = GetDlgItemTextW(
                dialog,
                HINT_ID,
                hint_buffer.as_mut_ptr(),
                hint_buffer.len() as i32,
            );
            DestroyWindow(dialog);
            assert_eq!(visible, 0);
            assert!(!edit.is_null());
            assert_eq!(style & ES_PASSWORD, ES_PASSWORD);
            assert_eq!(state.choice.get(), 1);
            assert_eq!(
                String::from_utf16_lossy(&selected[..selected_len as usize]),
                names[1]
            );
            assert_eq!(
                String::from_utf16_lossy(&hint_buffer[..hint_len as usize]),
                hint
            );
        }
    }
}
