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
#[derive(Clone, Copy)]
pub struct Colors {
    pub input: u32,
    pub query: u32,
    pub active: u32,
    pub highlight: u32,
    pub blur: bool,
    pub bg: u32,
    pub side: u32,
    pub edge: u32,
    pub text: u32,
    pub muted: u32,
    pub subtitle: u32,
    pub selection: u32,
    pub accent: u32,
}
pub const DARK: Colors = Colors {
    input: 0x281f19,
    query: 0xfffaf8,
    active: 0xfffaf8,
    highlight: 0xffd193,
    blur: false,
    bg: 0x281f19,
    side: 0x332922,
    edge: 0x524337,
    text: 0xfffaf8,
    muted: 0xdacdc4,
    subtitle: 0xc6b5a6,
    selection: 0x60432a,
    accent: 0xffd193,
};
pub const LIGHT: Colors = Colors {
    input: 0xfffefd,
    query: 0x30241a,
    active: 0x30241a,
    highlight: 0xb55108,
    blur: false,
    bg: 0xfffefd,
    side: 0xfbf6f1,
    edge: 0xe9e0d7,
    text: 0x30241a,
    muted: 0x695342,
    subtitle: 0x7e6b5d,
    selection: 0xffeddb,
    accent: 0xb55108,
};
thread_local! {static COLORS:std::cell::Cell<Colors>=const{std::cell::Cell::new(DARK)};}
pub fn colors() -> Colors {
    COLORS.get()
}
pub fn palette(mode: u8) -> Colors {
    use winreg::{RegKey, enums::*};
    if let Some(c) = crate::themes::palette(mode) {
        return c;
    }

    let light = mode == 1
        || (mode == 0
            && RegKey::predef(HKEY_CURRENT_USER)
                .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
                .and_then(|k| k.get_value::<u32, _>("AppsUseLightTheme"))
                .unwrap_or(0)
                != 0);
    if light { LIGHT } else { DARK }
}
pub unsafe fn frame(h: HWND, c: Colors) {
    use windows_sys::Win32::Graphics::Dwm::*;
    let dark = crate::themes::dark(c.bg) as u32;
    for (attr, value) in [
        (DWMWA_USE_IMMERSIVE_DARK_MODE, dark),
        (DWMWA_BORDER_COLOR, c.edge),
    ] {
        DwmSetWindowAttribute(h, attr as _, (&value as *const u32).cast(), 4);
    }
}
// Prefer DWM corners and its shadow. Layered windows and legacy DWM
// need a client region. Windows owns the region after a successful call.
thread_local! {
    // DWM corner preferences are per HWND, not per frame.
    static NATIVE_CORNERS:std::cell::Cell<Option<(HWND,i32,bool,bool)>>=const{std::cell::Cell::new(None)};
}
unsafe fn corners(h: HWND) {
    use windows_sys::Win32::Graphics::Dwm::*;
    let radius = crate::panel::appearance(|cfg| cfg.radius);
    let layered = GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_LAYERED != 0;
    // Cache the unsupported result too. On older Windows each resize otherwise
    // sends another synchronous request to the desktop compositor.
    let use_native = if let Some((_, _, _, native)) = NATIVE_CORNERS
        .get()
        .filter(|&(window, r, alpha, _)| window == h && r == radius && alpha == layered)
    {
        native
    } else {
        let corner = if radius == 8 {
            DWMWCP_ROUND
        } else {
            DWMWCP_DONOTROUND
        };
        let native = DwmSetWindowAttribute(
            h,
            DWMWA_WINDOW_CORNER_PREFERENCE as _,
            (&corner as *const i32).cast(),
            4,
        ) >= 0;
        let enabled = radius == 8 && native && !layered;
        NATIVE_CORNERS.set(Some((h, radius, layered, enabled)));
        if enabled && GetWindowRgnBox(h, &mut zeroed()) != 0 {
            SetWindowRgn(h, null_mut(), 1);
        }
        enabled
    };
    if use_native {
        return;
    }
    let mut r: RECT = zeroed();
    if GetClientRect(h, &mut r) == 0 || r.right <= 0 || r.bottom <= 0 {
        return;
    }
    let diameter = 2 * radius * GetDpiForWindow(h) as i32 / 96;
    let region = CreateRoundRectRgn(0, 0, r.right + 1, r.bottom + 1, diameter, diameter);
    if !region.is_null() && SetWindowRgn(h, region, 0) == 0 {
        DeleteObject(region);
    } else {
        InvalidateRect(h, null(), 0);
    }
}
unsafe fn contrast_palette() -> Option<Colors> {
    use windows_sys::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
    let mut state: HIGHCONTRASTW = zeroed();
    state.cbSize = size_of::<HIGHCONTRASTW>() as u32;
    if SystemParametersInfoW(
        SPI_GETHIGHCONTRAST,
        state.cbSize,
        (&mut state as *mut HIGHCONTRASTW).cast(),
        0,
    ) == 0
        || state.dwFlags & HCF_HIGHCONTRASTON == 0
    {
        return None;
    }
    let bg = GetSysColor(COLOR_WINDOW);
    let text = GetSysColor(COLOR_WINDOWTEXT);
    let selection = GetSysColor(COLOR_HIGHLIGHT);
    let active = GetSysColor(COLOR_HIGHLIGHTTEXT);
    Some(Colors {
        bg,
        input: bg,
        side: bg,
        text,
        query: text,
        edge: text,
        muted: text,
        subtitle: text,
        accent: text,
        selection,
        active,
        highlight: active,
        blur: false,
    })
}
pub(crate) unsafe fn update_theme(h: HWND) {
    NATIVE_CORNERS.set(None);
    use windows_sys::Win32::Graphics::Dwm::*;
    let contrast = contrast_palette();
    apply_opacity(h, contrast.is_some());
    let mut c = contrast.unwrap_or_else(|| {
        crate::panel::appearance(|cfg| {
            crate::themes::preview(palette(cfg.theme), &cfg.colors, 100, 0)
        })
    });
    // Layered windows use the user's whole-window opacity instead of a backdrop.
    let blur = c.blur && crate::panel::appearance(|cfg| cfg.opacity == 100);
    let backdrop = if blur {
        DWMSBT_TRANSIENTWINDOW
    } else {
        DWMSBT_NONE
    };
    let applied = DwmSetWindowAttribute(
        h,
        DWMWA_SYSTEMBACKDROP_TYPE as _,
        (&backdrop as *const i32).cast(),
        4,
    );
    c.blur = blur && applied >= 0;
    let margin = if c.blur { -1 } else { 1 };
    let margins = windows_sys::Win32::UI::Controls::MARGINS {
        cxLeftWidth: margin,
        cxRightWidth: margin,
        cyTopHeight: margin,
        cyBottomHeight: margin,
    };
    if DwmExtendFrameIntoClientArea(h, &margins) < 0 {
        c.blur = false;
    }
    COLORS.set(c);
    frame(h, c);
}
#[test]
fn contrast() {
    fn lum(c: u32) -> f64 {
        let channel = |n: u32| {
            let v = ((c >> n) & 255) as f64 / 255.;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(0) + 0.7152 * channel(8) + 0.0722 * channel(16)
    }
    for c in [palette(1), palette(2)] {
        for bg in [c.bg, c.selection, c.side] {
            for fg in [c.text, c.muted, c.accent] {
                let (a, b) = (lum(bg), lum(fg));
                assert!(
                    (a.max(b) + 0.05) / (a.min(b) + 0.05) >= 4.5,
                    "{bg:x} {fg:x}"
                );
            }
        }
    }
}
unsafe fn apply_opacity(h: HWND, contrast: bool) {
    let opacity = if contrast {
        100
    } else {
        crate::panel::appearance(|cfg| cfg.opacity)
    };
    let style = GetWindowLongW(h, GWL_EXSTYLE) as u32;
    if opacity < 100 {
        SetWindowLongW(h, GWL_EXSTYLE, (style | WS_EX_LAYERED) as _);
        SetLayeredWindowAttributes(h, 0, ((opacity as u32 * 255 + 50) / 100) as u8, LWA_ALPHA);
    } else if style & WS_EX_LAYERED != 0 {
        SetWindowLongW(h, GWL_EXSTYLE, (style & !WS_EX_LAYERED) as _);
    }
}
thread_local! {
    static PASTE_TARGET:std::cell::Cell<(HWND,u32)>=const{std::cell::Cell::new((null_mut(),0))};
}
pub unsafe fn paste_target() -> Option<HWND> {
    let (hwnd, pid) = PASTE_TARGET.get();
    let mut current = 0;
    GetWindowThreadProcessId(hwnd, &mut current);
    (current != 0 && current == pid && pid != std::process::id()).then_some(hwnd)
}
#[cfg(test)]
fn assert_clipboard_fallback_allowed() {
    assert!(
        std::env::var_os("WOX_TEST_EDITOR").is_none()
            && !std::env::args().any(|a| a.contains("paste_window_pair")),
        "unexpected clipboard fallback"
    );
}
unsafe fn replace_selection(edit: HWND, text: &str) -> bool {
    let wide: Vec<_> = text.encode_utf16().chain([0]).collect();
    SendMessageTimeoutW(
        edit,
        0xc2,
        1,
        wide.as_ptr() as isize,
        SMTO_ABORTIFHUNG,
        1000,
        null_mut(),
    ) != 0
}
pub unsafe fn paste_text(h: HWND, target: HWND, text: &str) -> bool {
    ShowWindow(h, SW_HIDE);
    let activated = SetForegroundWindow(target);
    for _ in 0..15 {
        if GetForegroundWindow() == target || activated == 0 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    if GetForegroundWindow() != target
        || paste_target() != Some(target)
        || [VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN]
            .iter()
            .any(|k| GetAsyncKeyState(*k as i32) < 0)
    {
        return false;
    }
    // Native Edit controls can insert the selection without replacing the clipboard.
    let mut info: GUITHREADINFO = zeroed();
    info.cbSize = size_of::<GUITHREADINFO>() as u32;
    if GetGUIThreadInfo(GetWindowThreadProcessId(target, null_mut()), &mut info) != 0
        && !info.hwndFocus.is_null()
        && GetAncestor(info.hwndFocus, GA_ROOT) == target
    {
        let mut class = [0u16; 32];
        let n = GetClassNameW(info.hwndFocus, class.as_mut_ptr(), 32);
        if String::from_utf16_lossy(&class[..n as usize]).eq_ignore_ascii_case("edit") {
            return GetForegroundWindow() == target && replace_selection(info.hwndFocus, text);
        }
    }
    #[cfg(test)]
    assert_clipboard_fallback_allowed();
    if !crate::panel::private_clipboard(h, text) || GetForegroundWindow() != target {
        return false;
    }
    let held = GetAsyncKeyState(VK_CONTROL as i32) < 0;
    let event = |key, flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: key,
                dwFlags: flags,
                ..zeroed()
            },
        },
    };
    let events = [
        event(VK_CONTROL, 0),
        event(VK_V, 0),
        event(VK_V, KEYEVENTF_KEYUP),
        event(VK_CONTROL, KEYEVENTF_KEYUP),
    ];
    let keys = if held { &events[1..3] } else { &events[..] };
    SendInput(keys.len() as u32, keys.as_ptr(), size_of::<INPUT>() as i32) == keys.len() as u32
}
pub unsafe fn sync_clip_timer(h: HWND) {
    if crate::panel::appearance(|c| c.clips && (c.clip_minutes != 0 || c.clip_store)) {
        SetTimer(h, 92, 60000, None);
    } else {
        KillTimer(h, 92);
    }
}
unsafe fn focus_input(h: HWND, edit: HWND) {
    if GetForegroundWindow() != h {
        SetForegroundWindow(h);
    }
    if GetFocus() != edit {
        SetFocus(edit);
    }
}
unsafe fn show(h: HWND) {
    crate::panel::refresh_if_stale();
    let previous = GetForegroundWindow();
    if previous != h {
        let mut pid = 0;
        GetWindowThreadProcessId(previous, &mut pid);
        PASTE_TARGET.set((previous, pid));
    }
    KillTimer(h, 89);
    InvalidateRect(h, null(), 0);
    InvalidateRect(GetDlgItem(h, EDIT), null(), 0);
    let mut p = zeroed();
    GetCursorPos(&mut p);
    position(
        h,
        MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST),
        SWP_SHOWWINDOW,
    );
    let edit = GetDlgItem(h, EDIT);
    focus_input(h, edit);
    let mode = crate::panel::appearance(|cfg| cfg.mode);
    if mode != 2 || GetWindowTextLengthW(edit) == 0 {
        crate::panel::changed(h);
    }
    match mode {
        1 => {
            SendMessageW(edit, 0xb1, GetWindowTextLengthW(edit) as usize, -1);
        }
        2 if GetWindowTextLengthW(edit) > 0 => {
            SetWindowTextW(edit, w!(""));
        }
        _ => {
            SendMessageW(edit, 0xb1, 0, -1);
        }
    }
}
fn layout(r: RECT, dpi: i32, height: i32, logical_width: i32) -> (i32, i32, i32) {
    let width = (logical_width * dpi / 96).min(r.right - r.left);
    (
        (r.left + r.right - width) / 2,
        r.top + ((r.bottom - r.top - height) / 4).max(0),
        width,
    )
}
thread_local! {static DRAG_POSITION:std::cell::Cell<Option<(i32,i32)>>=const{std::cell::Cell::new(None)};}
fn load_position(dir: &std::path::Path) -> Option<(i32, i32)> {
    let file = dir.join("position.v1");
    if file.metadata().ok()?.len() != 8 {
        return None;
    }
    let bytes = std::fs::read(file).ok()?;
    let [a, b, c, d, e, f, g, h] = bytes.as_slice() else {
        return None;
    };
    Some((
        i32::from_le_bytes([*a, *b, *c, *d]),
        i32::from_le_bytes([*e, *f, *g, *h]),
    ))
}
fn save_position(dir: &std::path::Path, (x, y): (i32, i32)) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join("position.tmp");
    std::fs::write(&tmp, [x.to_le_bytes(), y.to_le_bytes()].concat())?;
    std::fs::rename(tmp, dir.join("position.v1"))
}
fn rescale(offset: i32, from: i32, to: i32) -> i32 {
    (i64::from(offset) * i64::from(to) / i64::from(from.max(1))).clamp(i32::MIN as _, i32::MAX as _)
        as i32
}
#[test]
fn position_roundtrip() {
    let root =
        std::env::temp_dir().join(format!("wox-pos-{:?}", windows::core::GUID::new().unwrap()));
    save_position(&root, (42, -7)).unwrap();
    assert_eq!(load_position(&root), Some((42, -7)));
    assert_eq!(rescale(42, 96, 144), 63);
    assert_eq!(rescale(i32::MAX, 96, 192), i32::MAX);
    std::fs::write(root.join("position.v1"), [0]).unwrap();
    assert_eq!(load_position(&root), None);
    std::fs::remove_dir_all(root).unwrap();
}
unsafe fn position(h: HWND, monitor: HMONITOR, flags: u32) {
    let mut info: MONITORINFO = zeroed();
    info.cbSize = size_of::<MONITORINFO>() as _;
    if GetMonitorInfoW(monitor, &mut info) == 0 {
        return;
    }
    let r = info.rcWork;
    let (mut x, mut y) = (96, 96);
    GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y);
    crate::panel::work_area(r.top, r.bottom, y as i32);
    if r.bottom <= r.top || r.right <= r.left {
        return;
    }
    let height = crate::panel::height(y as i32).clamp(1, r.bottom - r.top);
    let (left, top, width) = layout(
        r,
        x as i32,
        height,
        crate::panel::appearance(|cfg| cfg.width),
    );
    let (left, top) = match crate::panel::appearance(|cfg| cfg.placement) {
        1 => (left, r.top + (r.bottom - r.top - height).max(0) / 2),
        2 => DRAG_POSITION.get().map_or((left, top), |(dx, dy)| {
            (
                r.left
                    .saturating_add(rescale(dx, 96, x as i32))
                    .clamp(r.left, r.right - width),
                r.top
                    .saturating_add(rescale(dy, 96, y as i32))
                    .clamp(r.top, r.bottom - height),
            )
        }),
        _ => (left, top),
    };
    let mut rect = zeroed();
    let mut flags = flags;
    if GetWindowRect(h, &mut rect) != 0 {
        if rect.left == left && rect.top == top {
            flags |= SWP_NOMOVE
        }
        if rect.right - rect.left == width && rect.bottom - rect.top == height {
            flags |= SWP_NOSIZE
        }
    }
    SetWindowPos(h, HWND_TOPMOST, left, top, width, height, flags);
}
pub unsafe fn app_icon(size: i32) -> HICON {
    LoadImageW(
        GetModuleHandleW(null()),
        101usize as _,
        IMAGE_ICON,
        size,
        size,
        LR_SHARED,
    )
}
#[test]
fn embedded_icons() {
    for size in [16, 20, 24, 32, 48, 64] {
        assert!(!unsafe { app_icon(size) }.is_null());
    }
}
unsafe fn tray(h: HWND, action: u32) -> bool {
    let mut data: NOTIFYICONDATAW = zeroed();
    data.cbSize = size_of::<NOTIFYICONDATAW>() as _;
    data.hWnd = h;
    data.uID = 1;
    data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    data.uCallbackMessage = TRAY;
    data.hIcon = app_icon(GetSystemMetrics(SM_CXSMICON));
    for (dst, c) in data.szTip.iter_mut().zip("Wox Rust".encode_utf16()) {
        *dst = c;
    }
    Shell_NotifyIconW(action, &data) != 0
}
unsafe fn paint_buffered(h: HWND, target: HDC) {
    let mut r = zeroed();
    GetClientRect(h, &mut r);
    if r.right <= 0 || r.bottom <= 0 {
        return;
    }
    let mem = CreateCompatibleDC(target);
    let mut bits = null_mut();
    let bitmap = if colors().blur {
        let mut info: BITMAPINFO = zeroed();
        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as _;
        info.bmiHeader.biWidth = r.right;
        info.bmiHeader.biHeight = -r.bottom;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        CreateDIBSection(target, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0)
    } else {
        CreateCompatibleBitmap(target, r.right, r.bottom)
    };
    let prev = if mem.is_null() || bitmap.is_null() {
        null_mut()
    } else {
        SelectObject(mem, bitmap)
    };
    let dc = if prev.is_null() { target } else { mem };
    SetDCBrushColor(dc, colors().bg);
    FillRect(dc, &r, GetStockObject(DC_BRUSH));
    crate::panel::paint(h, dc);
    // Keep the outline visible even where the system shadow fades out.
    let c = colors();
    let outline = c.edge;
    SetDCBrushColor(dc, outline);
    FrameRect(dc, &r, GetStockObject(DC_BRUSH));
    if !prev.is_null() {
        if !bits.is_null() {
            // GDI leaves alpha undefined. Only the flat background reveals the backdrop.
            GdiFlush();
            let bg = crate::themes::rgb(c.bg);
            let channel = |shift: u32| (((bg >> shift) & 255) * 4 / 5) << shift;
            let tint = 0xcc000000 | channel(16) | channel(8) | channel(0);
            let pixels = std::slice::from_raw_parts_mut(
                bits.cast::<u32>(),
                r.right as usize * r.bottom as usize,
            );
            for pixel in pixels {
                *pixel = if *pixel & 0xffffff == bg {
                    tint
                } else {
                    *pixel | 0xff000000
                };
            }
        }
        BitBlt(target, 0, 0, r.right, r.bottom, mem, 0, 0, SRCCOPY);
        SelectObject(mem, prev);
    }
    if !bitmap.is_null() {
        DeleteObject(bitmap);
    }
    if !mem.is_null() {
        DeleteDC(mem);
    }
}
unsafe fn drag_search_bar(h: HWND, edit: HWND) {
    SetFocus(edit);
    let mut pt = zeroed();
    if GetCursorPos(&mut pt) != 0 && DragDetect(h, pt) != 0 {
        let coords = pt.x as u16 as isize | ((pt.y as u16 as isize) << 16);
        SendMessageW(h, WM_NCLBUTTONDOWN, HTCAPTION as usize, coords);
    }
}

unsafe extern "system" fn proc(h: HWND, m: u32, a: usize, b: isize) -> isize {
    match m {
        WM_LBUTTONDOWN if (b >> 16) as i16 as i32 * 96 < 60 * GetDpiForWindow(h) as i32 => {
            drag_search_bar(h, GetDlgItem(h, EDIT));
        }
        WM_SHOWWINDOW if a == 0 => {
            KillTimer(h, 89);
            IME.set(false);
            crate::panel::cancel(h)
        }
        WM_CLIPBOARDUPDATE => crate::panel::clip_update(h),
        WM_LBUTTONDOWN => crate::panel::drag_start(h, b),
        WM_CAPTURECHANGED => crate::panel::drag_cancel(),
        WM_MOUSEMOVE => {
            crate::panel::drag_move(h, b);
            crate::panel::pointer(h, b)
        }
        windows_sys::Win32::UI::Controls::WM_MOUSELEAVE => crate::panel::leave(h),
        WM_MOUSEWHEEL => crate::panel::wheel(h, a),
        WM_RBUTTONUP if (b >> 16) as i16 as i32 * 96 < 60 * GetDpiForWindow(h) as i32 => {
            let mut pt = POINT {
                x: b as i16 as i32,
                y: (b >> 16) as i16 as i32,
            };
            ClientToScreen(h, &mut pt);
            input_menu(GetDlgItem(h, EDIT), pt);
        }
        WM_RBUTTONUP => crate::panel::menu(h, Some(b)),
        WM_LBUTTONUP => crate::panel::click(h, b),
        n if n == WM_APP + 23 => {
            InvalidateRect(h, null(), 0);
        }
        crate::panel::READY => crate::panel::ready(h),
        WM_COMMAND if a >> 16 == 0x300 => {
            if !IME.get() {
                crate::panel::changed(h)
            }
        }
        n if n == WM_APP + 15 => {
            let mut data: NOTIFYICONDATAW = zeroed();
            data.cbSize = size_of::<NOTIFYICONDATAW>() as _;
            data.hWnd = h;
            data.uID = 1;
            data.uFlags = NIF_INFO;
            for (slot, ch) in data.szInfoTitle.iter_mut().zip("Wox Rust".encode_utf16()) {
                *slot = ch
            }
            for (slot, ch) in data.szInfo.iter_mut().zip(
                "发现新版本，请打开设置 → 关于与配置 / Update available in Settings → About"
                    .encode_utf16(),
            ) {
                *slot = ch
            }
            Shell_NotifyIconW(NIM_MODIFY, &data);
        }
        n if n == WM_APP + 3 => crate::settings::show(h),
        WM_WTSSESSION_CHANGE if a == 7 => {
            ShowWindow(h, SW_HIDE);
        }
        WM_WTSSESSION_CHANGE | WM_POWERBROADCAST
            if (m == WM_WTSSESSION_CHANGE && a == 8)
                || (m == WM_POWERBROADCAST && matches!(a, 7 | 18)) =>
        {
            crate::panel::flow::unbind(h);
            crate::settings::unbind(h);
            if crate::panel::appearance(|cfg| cfg.clips && cfg.clip_key) {
                crate::settings::unbind_clip(h);
                crate::settings::bind_clip(h);
            }
            if crate::settings::bind(h) {
                KillTimer(h, 88);
            } else {
                SetTimer(h, 88, 3000, None);
            }
            crate::panel::flow::bind(h);
            SendMessageW(h, WM_DISPLAYCHANGE, 0, 0);
            return 1;
        }
        WM_TIMER if a == 95 => crate::panel::flow::tick(h),
        WM_TIMER if a == 94 => crate::panel::lookup_timer(h),
        WM_TIMER if a == 92 => {
            crate::panel::clip_expire(h);
            crate::panel::flush_clips();
        }
        WM_TIMER if a == 93 => {
            KillTimer(h, 93);
            crate::panel::flush_clips();
        }
        WM_TIMER if a == 88 => {
            if crate::settings::bound() || crate::settings::bind(h) {
                KillTimer(h, 88);
            }
        }
        WM_HOTKEY if IsWindowEnabled(h) == 0 => return 0,
        WM_HOTKEY if (300..364).contains(&a) => {
            if let Some(name) = crate::panel::flow::hotkey(a) {
                crate::panel::back(h);
                show(h);
                let q: Vec<_> = format!("@{name} ").encode_utf16().chain([0]).collect();
                SetWindowTextW(GetDlgItem(h, EDIT), q.as_ptr());
                SendMessageW(GetDlgItem(h, EDIT), 0xb1, q.len() - 1, -1);
            }
        }
        WM_HOTKEY if a == 9 => {
            if crate::panel::appearance(|c| c.clips && c.clip_key) {
                crate::panel::back(h);
                show(h);
                SetWindowTextW(GetDlgItem(h, EDIT), w!(":clip "));
                SendMessageW(GetDlgItem(h, EDIT), 0xb1, 6, -1);
            }
        }
        WM_HOTKEY => {
            if IsWindowVisible(h) != 0 {
                ShowWindow(h, SW_HIDE);
            } else {
                show(h)
            }
        }
        WM_EXITSIZEMOVE => {
            let mut info: MONITORINFO = zeroed();
            info.cbSize = size_of::<MONITORINFO>() as _;
            let mut r = zeroed();
            if GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut info) != 0
                && GetWindowRect(h, &mut r) != 0
            {
                let dpi = GetDpiForWindow(h) as i32;
                let offset = (
                    rescale(r.left - info.rcWork.left, dpi, 96),
                    rescale(r.top - info.rcWork.top, dpi, 96),
                );
                DRAG_POSITION.set(Some(offset));
                if crate::panel::appearance(|cfg| cfg.placement == 2) {
                    let _ = save_position(&crate::worker::home(), offset);
                }
                crate::panel::work_area(
                    info.rcWork.top,
                    info.rcWork.bottom,
                    GetDpiForWindow(h) as i32,
                );
            }
        }
        WM_SETFOCUS => {
            // Activation may restore focus to the popup rather than to its edit.
            let edit = GetDlgItem(h, EDIT);
            if !edit.is_null() && !IME.get() && GetFocus() == h {
                SetFocus(edit);
            }
        }
        WM_ACTIVATE
            if a & 0xffff == 0
                && IsWindowEnabled(h) != 0
                && crate::panel::appearance(|cfg| cfg.hide_on_blur) =>
        {
            // A candidate window can temporarily activate during composition.
            // Resolve after activation settles, never steal focus from another app.
            // The shell can briefly report no foreground HWND during activation.
            // Wait for a real target before hiding, without taking focus back.
            BLUR_GRACE.set(3);
            let transient = IME.get() || (b == 0 && GetForegroundWindow().is_null());
            if !transient || SetTimer(h, 89, 100, None) == 0 {
                ShowWindow(h, SW_HIDE);
            }
        }
        WM_ACTIVATE if a & 0xffff != 0 => {
            KillTimer(h, 89);
            // Default processing must still deliver WM_SETFOCUS.
            return DefWindowProcW(h, m, a, b);
        }
        WM_TIMER if a == 89 => {
            let foreground = GetForegroundWindow();
            if foreground.is_null() && BLUR_GRACE.get() > 0 {
                BLUR_GRACE.set(BLUR_GRACE.get() - 1);
                return 0;
            }
            if IME.get()
                && foreground != h
                && !foreground.is_null()
                && GetAncestor(foreground, GA_ROOTOWNER) == h
            {
                // The IME still owns a candidate popup. Do not interrupt composition.
                return 0;
            }
            KillTimer(h, 89);
            if foreground != h
                && IsWindowVisible(h) != 0
                && crate::panel::appearance(|cfg| cfg.hide_on_blur)
            {
                ShowWindow(h, SW_HIDE);
            }
        }
        WM_DPICHANGED => {
            let r = &*(b as *const RECT);
            position(
                h,
                MonitorFromRect(r, MONITOR_DEFAULTTONEAREST),
                SWP_NOACTIVATE | SWP_NOZORDER,
            );
            SendMessageW(h, WM_SIZE, 0, 0);
        }
        WM_SIZE => {
            corners(h);
            let d = GetDpiForWindow(h) as i32;
            let mut r: RECT = zeroed();
            GetClientRect(h, &mut r);
            let margin = 22 * d / 96;
            // A change in result count normally changes only the parent height.
            let edit = GetDlgItem(h, EDIT);
            let mut bounds: RECT = zeroed();
            GetWindowRect(edit, &mut bounds);
            MapWindowPoints(null_mut(), h, (&mut bounds as *mut RECT).cast(), 2);
            let top = (54 - crate::panel::edit_size() - 14) * d / 192;
            let width = (r.right - 2 * margin).max(1);
            let height = 38 * d / 96;
            if (bounds.left, bounds.top, bounds.right, bounds.bottom)
                != (margin, top, margin + width, top + height)
            {
                MoveWindow(edit, margin, top, width, height, 1);
            }
            let size = -(crate::panel::edit_size() + 9) * d / 96;
            let old = GetWindowLongPtrW(h, GWLP_USERDATA);
            let mut desc: LOGFONTW = zeroed();
            if old != 0
                && GetObjectW(
                    old as _,
                    size_of::<LOGFONTW>() as _,
                    (&mut desc as *mut LOGFONTW).cast(),
                ) != 0
                && desc.lfHeight == size
            {
                return 0;
            }
            let font = CreateFontW(
                size,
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
                w!("Microsoft YaHei UI"),
            );
            if font.is_null() {
                return 0;
            }
            let prev = SetWindowLongPtrW(h, GWLP_USERDATA, font as _);
            SendMessageW(GetDlgItem(h, EDIT), WM_SETFONT, font as _, 1);
            if prev != 0 {
                DeleteObject(prev as _);
            }
        }
        WM_PRINTCLIENT => {
            paint_buffered(h, a as _);
        }
        WM_SETTINGCHANGE | WM_THEMECHANGED | WM_DISPLAYCHANGE | WM_DWMCOLORIZATIONCOLORCHANGED => {
            if IsWindowVisible(h) != 0 {
                position(
                    h,
                    MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST),
                    SWP_NOACTIVATE | SWP_NOZORDER,
                );
            }
            update_theme(h);
            InvalidateRect(h, null(), 1);
            InvalidateRect(GetDlgItem(h, EDIT), null(), 1);
        }
        WM_ERASEBKGND => return 1,
        WM_CTLCOLOREDIT => {
            SetTextColor(a as _, colors().query);
            SetBkColor(a as _, colors().input);
            SetDCBrushColor(a as _, colors().input);
            return GetStockObject(DC_BRUSH) as _;
        }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = zeroed();
            let dc = BeginPaint(h, &mut ps);
            paint_buffered(h, dc);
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
            crate::panel::flow::unbind(h);
            crate::settings::unbind_clip(h);
            NATIVE_CORNERS.set(None);
            crate::panel::release_fonts();
            WTSUnRegisterSessionNotification(h);
            crate::settings::unbind(h);
            tray(h, NIM_DELETE);
            DeleteObject(GetWindowLongPtrW(h, GWLP_USERDATA) as _);
            PostQuitMessage(0);
        }
        _ => return DefWindowProcW(h, m, a, b),
    }
    0
}
thread_local! {static BLUR_GRACE: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };}
thread_local! {static IME: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };}
unsafe fn input_menu(edit: HWND, pt: POINT) {
    use windows_sys::Win32::{
        System::DataExchange::IsClipboardFormatAvailable, UI::Controls::EM_GETSEL,
    };
    let menu = CreatePopupMenu();
    if menu.is_null() {
        return;
    }
    let selection = SendMessageW(edit, EM_GETSEL, 0, 0) as u32;
    let selected = selection as u16 != (selection >> 16) as u16;
    let paste = IsClipboardFormatAvailable(13 /* CF_UNICODETEXT */) != 0;
    let en = crate::panel::appearance(|cfg| cfg.english);
    let flags = |enabled| if enabled { MF_STRING } else { MF_GRAYED };
    AppendMenuW(
        menu,
        flags(selected),
        1,
        if en {
            w!("Cut\tCtrl+X")
        } else {
            w!("剪切\tCtrl+X")
        },
    );
    AppendMenuW(
        menu,
        flags(selected),
        2,
        if en {
            w!("Copy\tCtrl+C")
        } else {
            w!("复制\tCtrl+C")
        },
    );
    AppendMenuW(
        menu,
        flags(paste),
        3,
        if en {
            w!("Paste\tCtrl+V")
        } else {
            w!("粘贴\tCtrl+V")
        },
    );
    AppendMenuW(menu, MF_SEPARATOR, 0, null());
    AppendMenuW(
        menu,
        MF_STRING,
        4,
        if en { w!("Settings") } else { w!("设置") },
    );
    let h = GetParent(edit);
    let id = TrackPopupMenu(
        menu,
        TPM_RETURNCMD | TPM_RIGHTBUTTON,
        pt.x,
        pt.y,
        0,
        h,
        null(),
    );
    DestroyMenu(menu);
    match id {
        1 => SendMessageW(edit, WM_CUT, 0, 0),
        2 => SendMessageW(edit, WM_COPY, 0, 0),
        3 => SendMessageW(edit, WM_PASTE, 0, 0),
        4 => PostMessageW(h, WM_APP + 3, 0, 0) as isize,
        _ => 0,
    };
}

unsafe extern "system" fn input_proc(
    edit: HWND,
    msg: u32,
    a: usize,
    b: isize,
    _: usize,
    _: usize,
) -> isize {
    if matches!(msg, WM_SETFOCUS | WM_KILLFOCUS) {
        InvalidateRect(GetParent(edit), null(), 0);
    }
    if msg == WM_CONTEXTMENU {
        let mut pt = POINT {
            x: b as i16 as i32,
            y: (b >> 16) as i16 as i32,
        };
        if b == -1 {
            GetCaretPos(&mut pt);
            ClientToScreen(edit, &mut pt);
        }
        input_menu(edit, pt);
        return 0;
    }
    if msg == WM_LBUTTONDOWN && GetWindowTextLengthW(edit) == 0 && !IME.get() {
        drag_search_bar(GetParent(edit), edit);
        return 0;
    }
    // Some IMEs deliver composition text without a preceding START.
    if msg == WM_IME_STARTCOMPOSITION || (msg == WM_IME_COMPOSITION && b as u32 & GCS_COMPSTR != 0)
    {
        IME.set(true);
        if GetWindowTextLengthW(edit) == 0 {
            InvalidateRect(edit, null(), 1);
            UpdateWindow(edit);
        }
    }
    let result = DefSubclassProc(edit, msg, a, b);
    if matches!(msg, WM_PAINT | WM_PRINTCLIENT) && !IME.get() && GetWindowTextLengthW(edit) == 0 {
        let dc = if a == 0 { GetDC(edit) } else { a as HDC };
        if !dc.is_null() {
            crate::panel::paint_placeholder(edit, dc);
            if a == 0 {
                ReleaseDC(edit, dc);
            }
        }
    }
    if matches!(msg, WM_IME_ENDCOMPOSITION | WM_KILLFOCUS | WM_NCDESTROY)
        && IME.replace(false)
        && msg != WM_NCDESTROY
    {
        crate::panel::changed(GetParent(edit));
    }
    result
}
unsafe fn composing(edit: HWND) -> bool {
    if IME.get() {
        return true;
    }
    let im = ImmGetContext(edit);
    if im.is_null() {
        return false;
    }
    let len = ImmGetCompositionStringW(im, GCS_COMPSTR, null_mut(), 0);
    ImmReleaseContext(edit, im);
    len > 0
}
#[link(name = "wtsapi32")]
unsafe extern "system" {
    fn WTSRegisterSessionNotification(h: HWND, flags: u32) -> i32;
    fn WTSUnRegisterSessionNotification(h: HWND) -> i32;
}
pub fn isolated_test() -> bool {
    std::env::args().any(|a| a == "--verify-window")
        && crate::worker::home()
            .parent()
            .and_then(|p| p.file_name())
            .and_then(|s| s.to_str())
            .is_some_and(|s| s.starts_with("m3-test-"))
}
pub fn run() {
    unsafe {
        let _ole = windows::Win32::System::Ole::OleInitialize(None);
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        // Only the explicit test entry point with its own profile may coexist.
        let isolated = isolated_test();
        let name = if isolated {
            w!("Local\\WoxRust.Verification")
        } else {
            w!("Local\\WoxRust.M0")
        };
        let mutex = windows_sys::Win32::System::Threading::CreateMutexW(null(), 0, name);
        if mutex.is_null() || GetLastError() == ERROR_ALREADY_EXISTS {
            if !mutex.is_null() {
                CloseHandle(mutex);
            }
            if _ole.is_ok() {
                windows::Win32::System::Ole::OleUninitialize();
            }
            std::process::exit(3)
        }
        if std::env::args_os().any(|a| a == "--reset-theme") {
            let result = crate::config::Config::reset_theme(&crate::worker::home());
            CloseHandle(mutex);
            if _ole.is_ok() {
                windows::Win32::System::Ole::OleUninitialize();
            }
            std::process::exit(i32::from(result.is_err()))
        }
        let session = crate::recovery::Session::start();
        DRAG_POSITION.set(load_position(&crate::worker::home()));
        let (h, edit) = create_window();
        crate::panel::init(h);
        update_theme(h);
        SendMessageW(h, WM_SIZE, 0, 0);
        if !tray(h, NIM_ADD) {
            DestroyWindow(h);
            crate::panel::shutdown();
            session.finish();
            std::process::exit(4)
        }
        WTSRegisterSessionNotification(h, 0);
        sync_clip_timer(h);
        let ok = crate::settings::bind(h);
        if crate::panel::appearance(|c| c.clips && c.clip_key) && !crate::settings::bind_clip(h) {
            MessageBoxW(
                h,
                w!("Ctrl+Alt+V 已占用，请使用 :clip / Use :clip instead"),
                w!("Wox Rust"),
                MB_OK | MB_ICONWARNING,
            );
        }
        crate::panel::flow::bind(h);
        if std::env::args().any(|a| a == "--smoke") {
            SendMessageW(h, WM_HOTKEY, 1, 0);
            SetWindowTextW(edit, w!("中文 test"));
            assert!(IsWindowVisible(h) != 0 && GetWindowTextLengthW(edit) == 7);
            SetFocus(h);
            assert_eq!(GetFocus(), edit);
            SendMessageW(edit, WM_IME_STARTCOMPOSITION, 0, 0);
            SendMessageW(h, WM_ACTIVATE, 0, edit as isize);
            assert_ne!(IsWindowVisible(h), 0);
            SendMessageW(h, WM_ACTIVATE, 0, 0);
            assert_ne!(IsWindowVisible(h), 0);
            SendMessageW(h, WM_ACTIVATE, WA_ACTIVE as usize, 0);
            SendMessageW(edit, WM_IME_ENDCOMPOSITION, 0, 0);
            assert!(!IME.get());
            SetWindowTextW(edit, w!("中文："));
            assert_eq!(GetWindowTextLengthW(edit), 3);
            SendMessageW(h, WM_ACTIVATE, 0, 0);
            assert_eq!(IsWindowVisible(h), 0);
            DestroyWindow(h);
            crate::panel::shutdown();
            session.finish();
            std::process::exit(if ok { 0 } else { 2 })
        }
        if !ok {
            SetTimer(h, 88, 3000, None);
            MessageBoxW(
                h,
                format!("{} 注册失败，请从托盘打开设置更换快捷键。 / Shortcut unavailable. Change it in tray settings.\0",crate::panel::config().0.hotkey).encode_utf16().collect::<Vec<_>>().as_ptr(),
                w!("Wox Rust"),
                MB_OK,
            );
        }
        if crate::panel::appearance(|cfg| cfg.check_updates)
            && !std::env::args().any(|arg| arg == "--verify-window")
        {
            crate::update::check(Some(h as usize));
        }
        if crate::panel::appearance(|cfg| cfg.show_on_start) {
            show(h);
        }
        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if crate::settings::dialog(&msg) {
                continue;
            }
            if msg.hwnd == edit && msg.message == WM_MOUSEWHEEL {
                crate::panel::wheel(h, msg.wParam);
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
        session.finish();
        CloseHandle(mutex);
        if _ole.is_ok() {
            windows::Win32::System::Ole::OleUninitialize();
        }
    }
}

unsafe fn create_window() -> (HWND, HWND) {
    let class = if isolated_test() {
        w!("WoxRustVerify")
    } else {
        w!("WoxRustM0")
    };
    create_window_class(class)
}
unsafe fn create_window_class(class: *const u16) -> (HWND, HWND) {
    let instance = GetModuleHandleW(null());
    let brush = null_mut();
    let wc = WNDCLASSW {
        hIcon: app_icon(GetSystemMetrics(SM_CXICON)),
        style: CS_DROPSHADOW,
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
    update_theme(h);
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
    // Only the edit accepts composition. Keep its default IME context intact.
    ImmAssociateContext(h, null_mut());
    SetWindowSubclass(edit, Some(input_proc), 1, 0);
    SendMessageW(
        edit,
        WM_SETFONT,
        GetWindowLongPtrW(h, GWLP_USERDATA) as _,
        0,
    );
    SendMessageW(edit, 0xc5, 1024, 0);
    (h, edit)
}

#[test]
fn scaled_layout() {
    for dpi in [96, 120, 144, 168, 192, 216] {
        for left in [-1920, 0, 1920] {
            let r = RECT {
                left,
                top: 0,
                right: left + 1920,
                bottom: 1040,
            };
            let (x, y, w) = layout(r, dpi, 368 * dpi / 96, 800);
            assert_eq!(layout(r, 192, 368, 1200).2, 1920);
            assert_eq!(w, 800 * dpi / 96);
            assert!(x >= left && x + w <= r.right && y >= 0 && y + 368 * dpi / 96 <= 1040);
        }
    }
}
#[test]
#[ignore = "interactive desktop"]
fn monitors() {
    unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let (h, edit) = create_window();
        unsafe extern "system" fn collect(m: HMONITOR, _: HDC, _: *mut RECT, l: isize) -> i32 {
            (*(l as *mut Vec<HMONITOR>)).push(m);
            1
        }
        let mut screens: Vec<HMONITOR> = vec![];
        EnumDisplayMonitors(
            null_mut(),
            null(),
            Some(collect),
            &mut screens as *mut _ as isize,
        );
        assert!(!screens.is_empty());
        for m in screens {
            position(h, m, SWP_NOACTIVATE);
            assert_eq!(MonitorFromWindow(h, MONITOR_DEFAULTTONULL), m);
            let mut rect = zeroed();
            GetWindowRect(h, &mut rect);
            println!(
                "monitor x={} dpi={} width={}",
                rect.left,
                GetDpiForWindow(h),
                rect.right - rect.left
            );
            SetWindowTextW(edit, w!("中文输入"));
            assert_eq!(GetWindowTextLengthW(edit), 4);
        }
        DestroyWindow(h);
    }
}
#[cfg(test)]
#[path = "desktop_test.rs"]
pub(crate) mod desktop_test;
