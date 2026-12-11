//! The elevated Auto-Logon helper's native MYLE password window.
use std::cell::Cell;
use std::mem::size_of;
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{
    ERROR_INVALID_PARAMETER, ERROR_INVALID_WINDOW_HANDLE, GetLastError, HWND, LPARAM, WPARAM,
};
use windows_sys::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows_sys::Win32::Graphics::Gdi::{
    CreateSolidBrush, DT_CENTER, DT_SINGLELINE, DT_VCENTER, DeleteObject, DrawFocusRect, DrawTextW,
    FillRect, HBRUSH, HDC, SetBkColor, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::SystemServices::{SS_ENDELLIPSIS, SS_NOPREFIX};
use windows_sys::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows_sys::Win32::UI::Controls::{
    DRAWITEMSTRUCT, EM_EMPTYUNDOBUFFER, EM_SETLIMITTEXT, ODS_FOCUS, ODS_SELECTED,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    BS_DEFPUSHBUTTON, BS_OWNERDRAW, CB_ADDSTRING, CB_GETCURSEL, CB_SETCURSEL, CBS_DROPDOWNLIST,
    DM_SETDEFID, DS_CENTER, DS_MODALFRAME, DS_SETFONT, DS_SETFOREGROUND, DialogBoxIndirectParamW,
    ES_AUTOHSCROLL, ES_PASSWORD, EndDialog, GetDlgItem, GetDlgItemTextW, GetWindowLongPtrW,
    IDCANCEL, IDOK, SPI_GETHIGHCONTRAST, SendDlgItemMessageW, SendMessageW, SetDlgItemTextW,
    SetWindowLongPtrW, SystemParametersInfoW, WM_CLOSE, WM_COMMAND, WM_CTLCOLORDLG,
    WM_CTLCOLOREDIT, WM_CTLCOLORLISTBOX, WM_CTLCOLORSTATIC, WM_DRAWITEM, WM_INITDIALOG, WS_CAPTION,
    WS_CHILD, WS_EX_CLIENTEDGE, WS_EX_DLGMODALFRAME, WS_POPUP, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE,
    WS_VSCROLL,
};
use windows_sys::w;

pub(super) const PASSWORD_CAPACITY: usize = 257;
const PASSWORD_ID: i32 = 100;
const NAME_ID: i32 = 101;
const HINT_ID: i32 = 102;
const DIALOG_STATE: i32 = (2 * size_of::<isize>()) as i32;
const DIALOG_ERROR: isize = 3;
const SURFACE: u32 = 0x0025_211e;
const INPUT: u32 = 0x0038_3029;
const TEXT: u32 = 0x00f6_f3ef;

struct DialogState<'a> {
    password: *mut u16,
    names: &'a [String],
    choice: Cell<usize>,
    colors: Option<Colors>,
}

/// Writes directly into the caller's wipe-on-drop buffer when submitted.
pub(super) fn request_password(
    account: &str,
    names: &[String],
    password: &mut [u16; PASSWORD_CAPACITY],
) -> Result<Option<usize>, u32> {
    if names.is_empty() {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let colors = Colors::create();
    let template = dialog_template(account, names, colors.is_some());
    let mut state = DialogState {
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
            null_mut(),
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
            if edit.is_null() || !populate_names(dialog, state.names) {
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
                DwmSetWindowAttribute(
                    dialog,
                    DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
                    (&dark as *const i32).cast(),
                    size_of::<i32>() as u32,
                );
            }
            SetFocus(edit);
        }
        return 0;
    }
    let state =
        unsafe { (GetWindowLongPtrW(dialog, DIALOG_STATE) as *const DialogState<'_>).as_ref() };
    let Some(state) = state else { return 0 };
    match message {
        WM_COMMAND if wparam as u16 == IDOK as u16 => unsafe {
            let selected = if state.names.len() > 1 {
                SendDlgItemMessageW(dialog, NAME_ID, CB_GETCURSEL, 0, 0)
            } else {
                0
            };
            let Ok(choice) = usize::try_from(selected) else {
                return 1;
            };
            if choice >= state.names.len() {
                return 1;
            }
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
                    w!("Enter your Windows account password to continue."),
                );
                SetFocus(GetDlgItem(dialog, PASSWORD_ID));
                return 1;
            }
            state.choice.set(choice);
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

unsafe fn populate_names(dialog: HWND, names: &[String]) -> bool {
    if names.len() < 2 {
        return true;
    }
    for name in names {
        let wide: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
        if unsafe { SendDlgItemMessageW(dialog, NAME_ID, CB_ADDSTRING, 0, wide.as_ptr() as LPARAM) }
            < 0
        {
            return false;
        }
    }
    unsafe { SendDlgItemMessageW(dialog, NAME_ID, CB_SETCURSEL, 0, 0) >= 0 }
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
                action: CreateSolidBrush(0x00d7_6949),
                pressed: CreateSolidBrush(0x00b8_563c),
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
            WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
                let edit = message != WM_CTLCOLORSTATIC;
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
        let primary = item.CtlID == IDOK as u32;
        if !primary && item.CtlID != IDCANCEL as u32 {
            return 0;
        }
        let label = if primary {
            w!("Verify and enable")
        } else {
            w!("Cancel")
        };
        let fill = match (primary, item.itemState & ODS_SELECTED != 0) {
            (true, true) => self.pressed,
            (true, false) => self.action,
            (false, _) => self.input,
        };
        let mut rect = item.rcItem;
        unsafe {
            FillRect(item.hDC, &rect, fill);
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
const COMBOBOX: u16 = 0x0085;

fn dialog_template(account: &str, names: &[String], themed: bool) -> Vec<u32> {
    let button = if themed { BS_OWNERDRAW } else { 0 } as u32;
    let default_button = if themed {
        BS_OWNERDRAW
    } else {
        BS_DEFPUSHBUTTON
    } as u32;
    let controls = [
        (
            STATIC,
            0,
            SS_NOPREFIX,
            0,
            [14, 12, 236, 12],
            "Windows Auto-Logon",
        ),
        (
            STATIC,
            0,
            SS_NOPREFIX | SS_ENDELLIPSIS,
            0,
            [14, 29, 236, 12],
            account,
        ),
        (STATIC, 0, 0, 0, [14, 47, 236, 10], "&Sign-in name"),
        if names.len() > 1 {
            (
                COMBOBOX,
                NAME_ID as u16,
                WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST as u32,
                0,
                [14, 59, 236, 42],
                "",
            )
        } else {
            (
                STATIC,
                NAME_ID as u16,
                SS_NOPREFIX | SS_ENDELLIPSIS,
                0,
                [14, 59, 236, 14],
                names[0].as_str(),
            )
        },
        (STATIC, 0, 0, 0, [14, 83, 236, 10], "&Password"),
        (
            EDIT,
            PASSWORD_ID as u16,
            WS_TABSTOP | (ES_PASSWORD | ES_AUTOHSCROLL) as u32,
            WS_EX_CLIENTEDGE,
            [14, 95, 236, 16],
            "",
        ),
        (
            STATIC,
            HINT_ID as u16,
            SS_NOPREFIX,
            0,
            [14, 118, 236, 21],
            "Use your Windows account password. Windows Hello uses a separate PIN.",
        ),
        (
            BUTTON,
            IDCANCEL as u16,
            WS_TABSTOP | button,
            0,
            [84, 145, 68, 18],
            "Cancel",
        ),
        (
            BUTTON,
            IDOK as u16,
            WS_TABSTOP | default_button,
            0,
            [158, 145, 92, 18],
            "Verify and enable",
        ),
    ];
    let mut words = Vec::new();
    push_dword(
        &mut words,
        WS_POPUP
            | WS_CAPTION
            | WS_SYSMENU
            | (DS_SETFONT | DS_MODALFRAME | DS_CENTER | DS_SETFOREGROUND) as u32,
    );
    push_dword(&mut words, WS_EX_DLGMODALFRAME);
    words.extend([controls.len() as u16, 0, 0, 264, 175, 0, 0]);
    push_text(&mut words, "MYLE | Windows Auto-Logon");
    words.push(9);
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
        CB_GETCOUNT, CreateDialogIndirectParamW, DestroyWindow, GWL_STYLE, GetWindowLongW,
        IsWindowVisible,
    };

    #[test]
    fn windows_loads_the_dialog_template_with_a_masked_password_control() {
        let names = [
            "WORKSTATION\\User".into(),
            "MicrosoftAccount\\user@example.test".into(),
        ];
        let mut template = dialog_template("user@example.test", &names, true);
        // Validate the real controls without popping up a window during tests.
        template[0] &= !(DS_SETFOREGROUND as u32);
        let mut buffer = [0; PASSWORD_CAPACITY];
        let mut state = DialogState {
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
            let option_count = SendDlgItemMessageW(dialog, NAME_ID, CB_GETCOUNT, 0, 0);
            let selection = SendDlgItemMessageW(dialog, NAME_ID, CB_GETCURSEL, 0, 0);
            DestroyWindow(dialog);
            assert_eq!(visible, 0);
            assert!(!edit.is_null());
            assert_eq!(style & ES_PASSWORD, ES_PASSWORD);
            assert_eq!(option_count, 2);
            assert_eq!(selection, 0);
        }
    }
}
