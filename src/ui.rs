#![allow(unsafe_op_in_unsafe_fn)]
use std::{
    mem::{size_of, zeroed},
    ptr::{null, null_mut},
};
use windows_sys::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            HiDpi::*,
            Input::{Ime::*, KeyboardAndMouse::*},
            Shell::*,
            WindowsAndMessaging::*,
        },
    },
    core::w,
};
const TRAY: u32 = WM_APP + 1;
const EDIT: i32 = 100;
unsafe fn show(h: HWND) {
    let mut p = zeroed();
    GetCursorPos(&mut p);
    let monitor = MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST);
    let mut info: MONITORINFO = zeroed();
    info.cbSize = size_of::<MONITORINFO>() as _;
    GetMonitorInfoW(monitor, &mut info);
    let r = info.rcWork;
    let (mut x, mut y) = (96, 96);
    GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y);
    let width = (crate::core::WIDTH * x as i32 / 96).min(r.right - r.left);
    let height = crate::panel::height(y as i32);
    SetWindowPos(
        h,
        HWND_TOPMOST,
        (r.left + r.right - width) / 2,
        r.top + (r.bottom - r.top - height) / 4,
        width,
        height,
        SWP_SHOWWINDOW,
    );
    let edit = GetDlgItem(h, EDIT);
    SetForegroundWindow(h);
    SetFocus(edit);
    crate::panel::changed(h);
    match crate::panel::config().0.mode {
        1 => {
            SendMessageW(edit, 0xb1, GetWindowTextLengthW(edit) as usize, -1);
        }
        2 => {
            SetWindowTextW(edit, w!(""));
        }
        _ => {
            SendMessageW(edit, 0xb1, 0, -1);
        }
    }
}
unsafe fn tray(h: HWND, action: u32) -> bool {
    let mut data: NOTIFYICONDATAW = zeroed();
    data.cbSize = size_of::<NOTIFYICONDATAW>() as _;
    data.hWnd = h;
    data.uID = 1;
    data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    data.uCallbackMessage = TRAY;
    data.hIcon = LoadIconW(null_mut(), IDI_APPLICATION);
    for (dst, c) in data
        .szTip
        .iter_mut()
        .zip("Wox Rust · F1 Settings".encode_utf16())
    {
        *dst = c;
    }
    Shell_NotifyIconW(action, &data) != 0
}
unsafe extern "system" fn proc(h: HWND, m: u32, a: usize, b: isize) -> isize {
    match m {
        WM_SHOWWINDOW if a == 0 => crate::panel::cancel(),
        WM_RBUTTONUP => crate::panel::menu(h, Some(b)),
        WM_LBUTTONUP => crate::panel::click(h, b),
        crate::panel::READY => crate::panel::ready(h),
        WM_COMMAND if a >> 16 == 0x300 => crate::panel::changed(h),
        n if n == WM_APP + 3 => crate::settings::show(h),
        WM_HOTKEY => {
            if IsWindowVisible(h) != 0 {
                ShowWindow(h, SW_HIDE);
            } else {
                show(h)
            }
        }
        WM_ACTIVATE if a & 0xffff == 0 => {
            ShowWindow(h, SW_HIDE);
        }
        WM_SIZE => {
            let d = GetDpiForWindow(h) as i32;
            let mut r: RECT = zeroed();
            GetClientRect(h, &mut r);
            let margin = 14 * d / 96;
            MoveWindow(
                GetDlgItem(h, EDIT),
                margin,
                margin,
                r.right - 2 * margin,
                42 * d / 96,
                1,
            );
            let font = CreateFontW(
                -28 * d / 96,
                0,
                0,
                0,
                400,
                0,
                0,
                0,
                1,
                0,
                0,
                5,
                0,
                w!("Segoe UI"),
            );
            let prev = SetWindowLongPtrW(h, GWLP_USERDATA, font as _);
            SendMessageW(GetDlgItem(h, EDIT), WM_SETFONT, font as _, 1);
            if prev != 0 {
                DeleteObject(prev as _);
            }
        }
        WM_CTLCOLOREDIT => {
            SetTextColor(a as _, 0xffffff);
            SetBkColor(a as _, 0x424242);
            return GetClassLongPtrW(h, GCLP_HBRBACKGROUND) as _;
        }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = zeroed();
            let dc = BeginPaint(h, &mut ps);
            crate::panel::paint(h, dc);
            EndPaint(h, &ps);
        }
        TRAY if b as u32 == WM_LBUTTONUP => show(h),
        TRAY if b as u32 == WM_RBUTTONUP => {
            let menu = CreatePopupMenu();
            AppendMenuW(menu, MF_STRING, 1, w!("Show Wox Rust"));
            AppendMenuW(menu, MF_STRING, 3, w!("设置 / Settings"));
            AppendMenuW(menu, MF_STRING, 2, w!("Exit"));
            let mut p: POINT = zeroed();
            GetCursorPos(&mut p);
            SetForegroundWindow(h);
            let id = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                p.x,
                p.y,
                0,
                h,
                null(),
            );
            DestroyMenu(menu);
            match id {
                1 => show(h),
                3 => crate::settings::show(h),
                2 => {
                    DestroyWindow(h);
                }
                _ => (),
            }
        }
        WM_DESTROY => {
            crate::settings::unbind(h);
            tray(h, NIM_DELETE);
            DeleteObject(GetWindowLongPtrW(h, GWLP_USERDATA) as _);
            PostQuitMessage(0);
        }
        _ => return DefWindowProcW(h, m, a, b),
    }
    0
}
unsafe fn composing(edit: HWND) -> bool {
    let im = ImmGetContext(edit);
    if im.is_null() {
        return false;
    }
    let len = ImmGetCompositionStringW(im, GCS_COMPSTR, null_mut(), 0);
    ImmReleaseContext(edit, im);
    len > 0
}
pub fn run() {
    unsafe {
        windows_sys::Win32::System::Com::CoInitializeEx(null(), 2);
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let mutex =
            windows_sys::Win32::System::Threading::CreateMutexW(null(), 0, w!("Local\\WoxRust.M0"));
        if mutex.is_null() || GetLastError() == ERROR_ALREADY_EXISTS {
            std::process::exit(3)
        }
        let class = w!("WoxRustM0");
        let instance = GetModuleHandleW(null());
        let brush = CreateSolidBrush(0x424242);
        let wc = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: instance,
            lpszClassName: class,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: brush,
            ..zeroed()
        };
        assert_ne!(RegisterClassW(&wc), 0);
        let h = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class,
            w!("Wox Rust"),
            WS_POPUP | WS_CLIPCHILDREN,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        assert!(!h.is_null());
        let edit = CreateWindowExW(
            0,
            w!("EDIT"),
            null(),
            WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL as u32,
            0,
            0,
            0,
            0,
            h,
            EDIT as _,
            instance,
            null(),
        );
        assert!(!edit.is_null());
        SendMessageW(edit, 0xc5, 1024, 0);
        crate::panel::init(h);
        if !tray(h, NIM_ADD) {
            DestroyWindow(h);
            crate::panel::shutdown();
            std::process::exit(4)
        }
        let ok = crate::settings::bind(h);
        if std::env::args().any(|a| a == "--smoke") {
            SendMessageW(h, WM_HOTKEY, 1, 0);
            SetWindowTextW(edit, w!("中文 test"));
            assert!(IsWindowVisible(h) != 0 && GetWindowTextLengthW(edit) == 7);
            SendMessageW(h, WM_ACTIVATE, 0, 0);
            assert_eq!(IsWindowVisible(h), 0);
            DestroyWindow(h);
            crate::panel::shutdown();
            std::process::exit(if ok { 0 } else { 2 })
        }
        if !ok {
            MessageBoxW(
                h,
                w!("Shortcut is busy. Click the tray icon to open."),
                w!("Wox Rust"),
                MB_OK,
            );
        }
        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if crate::settings::dialog(&msg) {
                continue;
            }
            if msg.message == WM_KEYDOWN && msg.wParam == VK_ESCAPE as usize && !composing(edit) {
                if !crate::panel::back(h) {
                    ShowWindow(h, SW_HIDE);
                }
                continue;
            }
            if msg.hwnd == edit
                && matches!(msg.message, WM_SYSKEYDOWN | WM_KEYDOWN)
                && !composing(edit)
                && crate::panel::key(h, msg.wParam as u16, msg.message == WM_SYSKEYDOWN)
            {
                continue;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        crate::panel::shutdown();
        CloseHandle(mutex);
    }
}
