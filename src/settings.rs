#![allow(unsafe_op_in_unsafe_fn)]
use crate::{
    config::{self, Config},
    panel,
};
use std::{
    cell::Cell,
    ptr::{null, null_mut},
};
use windows_sys::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{HiDpi::GetDpiForWindow, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::w,
};
thread_local! {static HOT:Cell<i32>=const{Cell::new(1)};static WINDOW:Cell<HWND>=const{Cell::new(null_mut())};}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
pub unsafe fn bind(h: HWND) -> bool {
    let (mods, key) = config::hotkey(&panel::config().0.hotkey).unwrap();
    RegisterHotKey(h, HOT.get(), mods, key) != 0
}
pub unsafe fn unbind(h: HWND) {
    UnregisterHotKey(h, HOT.get());
}
unsafe fn checked(h: HWND, id: i32) -> bool {
    SendDlgItemMessageW(h, id, 0xf0, 0, 0) == 1
}
unsafe fn check(h: HWND, id: i32, on: bool) {
    SendDlgItemMessageW(h, id, 0xf1, on as usize, 0);
}
unsafe fn text(h: HWND, id: i32) -> String {
    let ctrl = GetDlgItem(h, id);
    let mut data = vec![0; GetWindowTextLengthW(ctrl) as usize + 1];
    let n = GetWindowTextW(ctrl, data.as_mut_ptr(), data.len() as _);
    String::from_utf16_lossy(&data[..n as usize])
}
fn lines(raw: &str) -> Vec<String> {
    raw.lines()
        .map(str::trim)
        .filter(|x| !x.is_empty())
        .map(String::from)
        .collect()
}
unsafe fn preview(h: HWND) {
    if GetDlgItem(h, 60).is_null() {
        return;
    }
    let msg = match read(h) {
        Ok(c) => {
            if c.english {
                format!(
                    "{}   ·   {} rows   ·   {} folders   ·   {} web shortcuts",
                    c.hotkey,
                    c.rows,
                    c.index.folders.len(),
                    c.templates.len()
                )
            } else {
                format!(
                    "{}   ·   {} 行结果   ·   {} 个目录   ·   {} 个网页模板",
                    c.hotkey,
                    c.rows,
                    c.index.folders.len(),
                    c.templates.len()
                )
            }
        }
        Err(e) => e,
    };
    SetDlgItemTextW(h, 60, wide(&msg).as_ptr());
}
const PAGES: [&[i32]; 7] = [
    &[
        10, 11, 12, 20, 21, 22, 23, 50, 51, 52, 53, 3, 70, 71, 72, 73,
    ],
    &[24, 25, 26, 27, 28, 29, 74],
    &[31, 32, 33, 34, 75, 76, 77, 78],
    &[4, 79, 80, 110, 111, 112, 113, 114, 116, 120, 121],
    &[35, 81, 36, 37, 38, 82, 83, 84, 85],
    &[86, 87, 88, 89, 90, 91, 92, 93, 94, 95, 96, 97],
    &[130, 131, 132, 133, 134, 135, 136, 137, 138, 139, 140],
];
unsafe fn cycle_page(h: HWND, backward: bool) {
    let n = PAGES.len();
    let current = (0..n)
        .position(|i| GetWindowLongPtrW(GetDlgItem(h, 40 + i as i32), GWLP_USERDATA) != 0)
        .unwrap_or(0);
    let id = 40 + (current + if backward { n - 1 } else { 1 }) % n;
    page(h, id);
    SetFocus(GetDlgItem(h, id as i32));
}
unsafe fn page(h: HWND, id: usize) {
    for (i, controls) in PAGES.iter().enumerate() {
        let active = id == 40 + i;
        let button = GetDlgItem(h, 40 + i as i32);
        SetWindowLongPtrW(button, GWLP_USERDATA, active as _);
        InvalidateRect(button, null(), 1);
        if active {
            SetDlgItemTextW(h, 61, wide(&text(h, 40 + i as i32)).as_ptr());
        }
        for &ctrl in *controls {
            ShowWindow(GetDlgItem(h, ctrl), if active { SW_SHOW } else { SW_HIDE });
        }
    }
}
unsafe fn choose(h: HWND, folder: bool) -> Result<Option<String>, String> {
    use windows::Win32::{System::Com::*, UI::Shell::*};
    let dialog: IFileOpenDialog =
        CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).map_err(|e| e.to_string())?;
    dialog
        .SetOptions(if folder {
            FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM
        } else {
            FOS_FILEMUSTEXIST | FOS_FORCEFILESYSTEM
        })
        .map_err(|e| e.to_string())?;
    if let Err(e) = dialog.Show(Some(windows::Win32::Foundation::HWND(h))) {
        if e.code().0 as u32 == 0x800704c7 {
            return Ok(None);
        }
        return Err(e.to_string());
    }
    let p = dialog
        .GetResult()
        .and_then(|x| x.GetDisplayName(SIGDN_FILESYSPATH))
        .map_err(|e| e.to_string())?;
    let path = p.to_string();
    CoTaskMemFree(Some(p.0.cast()));
    let path = path.map_err(|e| e.to_string())?;
    Ok(Some(path))
}
unsafe fn browse(h: HWND) -> Result<(), String> {
    let Some(path) = choose(h, true)? else {
        return Ok(());
    };
    let mut folders = lines(&text(h, 31));
    if !folders.iter().any(|s| s.eq_ignore_ascii_case(&path)) {
        folders.push(path);
        SetDlgItemTextW(h, 31, wide(&folders.join("\r\n")).as_ptr());
    }
    Ok(())
}
#[derive(Clone, Copy)]
struct Editor {
    base: i32,
    raw: i32,
}
const ALIAS: Editor = Editor { base: 90, raw: 39 };
const PLUGIN: Editor = Editor {
    base: 130,
    raw: 129,
};
const WEB: Editor = Editor { base: 110, raw: 30 };
impl Editor {
    unsafe fn list(self, h: HWND) {
        SendDlgItemMessageW(h, self.base, LB_RESETCONTENT, 0, 0);
        for line in lines(&text(h, self.raw)) {
            SendDlgItemMessageW(h, self.base, LB_ADDSTRING, 0, wide(&line).as_ptr() as _);
        }
        self.reset(h)
    }
    unsafe fn reset(self, h: HWND) {
        SendDlgItemMessageW(h, self.base, LB_SETCURSEL, usize::MAX, 0);
        for id in [self.base + 1, self.base + 2] {
            SetDlgItemTextW(h, id, w!(""));
        }
        if self.raw == 129 {
            check(h, 137, false)
        }
        EnableWindow(GetDlgItem(h, self.base + 4), 0);
    }
    unsafe fn flush(self, h: HWND) -> Result<(), String> {
        if !text(h, self.base + 1).trim().is_empty() || !text(h, self.base + 2).trim().is_empty() {
            self.edit(h, 3)?
        }
        Ok(())
    }
    unsafe fn edit(self, h: HWND, op: usize) -> Result<(), String> {
        let index = SendDlgItemMessageW(h, self.base, LB_GETCURSEL, 0, 0) as usize;
        let mut all = lines(&text(h, self.raw));
        let (k, v) = (self.base + 1, self.base + 2);
        match op {
            0 => {
                if let Some((key, value)) = all
                    .get(index)
                    .and_then(|s| s.split_once(char::is_whitespace))
                {
                    let key = if self.raw == 129 {
                        check(h, 137, key.starts_with('+'));
                        key.trim_start_matches(['+', '-'])
                    } else {
                        key
                    };
                    SetDlgItemTextW(h, k, wide(key).as_ptr());
                    SetDlgItemTextW(h, v, wide(value.trim()).as_ptr());
                    EnableWindow(GetDlgItem(h, self.base + 4), 1);
                }
            }
            5 | 7 => {
                if let Some(path) = choose(h, op == 7)? {
                    if self.raw == 129 {
                        check(h, 137, false)
                    }
                    SetDlgItemTextW(h, v, wide(&path).as_ptr());
                }
            }
            6 => {
                self.reset(h);
                SetFocus(GetDlgItem(h, k));
            }
            3 | 4 => {
                if op == 4 {
                    if index >= all.len() {
                        return Ok(());
                    }
                    all.remove(index);
                } else {
                    let key = text(h, k);
                    let value = text(h, v);
                    if key.trim().is_empty()
                        || key.trim().contains(char::is_whitespace)
                        || value.trim().is_empty()
                    {
                        return Err("请填写关键词和目标 / Enter a keyword and target".into());
                    }
                    let prefix = if self.raw != 129 {
                        ""
                    } else if checked(h, 137) {
                        "+"
                    } else {
                        "-"
                    };
                    let entry = format!("{prefix}{} {}", key.trim(), value.trim());
                    if index < all.len() {
                        all[index] = entry
                    } else {
                        all.push(entry)
                    }
                }
                let raw = all.join("\r\n");
                if self.raw == 30 {
                    config::templates(&raw)?;
                } else if self.raw == 129 {
                    crate::plugins::parse(&raw)?;
                } else {
                    crate::tools::aliases(&raw)?;
                }
                SetDlgItemTextW(h, self.raw, wide(&raw).as_ptr());
                self.list(h)
            }
            _ => (),
        }
        Ok(())
    }
}
unsafe fn populate(h: HWND, c: &Config) {
    for (id, value) in [
        (10, c.hotkey.clone()),
        (11, c.rows.to_string()),
        (30, config::render(c)),
        (31, c.index.folders.join("\r\n")),
        (32, c.index.depth.to_string()),
        (33, c.index.exclude.join("\r\n")),
        (36, c.width.to_string()),
        (37, c.font.to_string()),
        (38, c.opacity.to_string()),
        (39, c.aliases.clone()),
    ] {
        SetDlgItemTextW(h, id, wide(&value).as_ptr());
    }
    ALIAS.list(h);
    WEB.list(h);
    for (id, on) in [
        (20, c.english),
        (22, c.pinyin),
        (24, c.files),
        (25, c.programs),
        (26, c.web),
        (28, c.calculator),
        (29, c.links),
    ] {
        check(h, id, on)
    }
    for (id, n) in [(12, c.mode), (35, c.theme)] {
        SendDlgItemMessageW(h, id, CB_SETCURSEL, n as _, 0);
    }
    repaint_theme(h, c.theme);
    preview(h);
}
unsafe fn transfer(h: HWND, id: usize) -> Result<(), String> {
    use std::path::PathBuf;
    if id == 51 {
        ALIAS.flush(h)?;
        WEB.flush(h)?;
        PLUGIN.flush(h)?;
        let mut c = read(h)?;
        c.plugins.clear();
        if let Some(dir) = choose(h, true)? {
            let path = c.export(std::path::Path::new(&dir))?;
            MessageBoxW(
                h,
                wide(&path.display().to_string()).as_ptr(),
                w!("已导出 / Exported"),
                MB_OK,
            );
        }
        return Ok(());
    }
    let path = if id == 53 {
        crate::worker::home().join("settings.bak")
    } else {
        let Some(path) = choose(h, false)? else {
            return Ok(());
        };
        PathBuf::from(path)
    };
    let c = Config::transfer(&path)?;
    let msg = format!(
        "{}\n{} · {} 个快捷命令 / aliases\n仅导入可信配置。保留本机启动、CMD、剪贴板和历史开关。保存后生效。\nImport trusted settings only. Startup, CMD, clipboard and logging stay local. Save to apply.",
        path.display(),
        c.hotkey,
        c.aliases.lines().count()
    );
    if MessageBoxW(
        h,
        wide(&msg).as_ptr(),
        w!("导入 / Import"),
        MB_OKCANCEL | MB_DEFBUTTON2,
    ) == IDOK
    {
        populate(h, &c)
    }
    Ok(())
}
unsafe fn read(h: HWND) -> Result<Config, String> {
    let c = Config {
        version: 1,
        width: text(h, 36).parse().unwrap_or(0),
        font: text(h, 37).parse().unwrap_or(0),
        opacity: text(h, 38).parse().unwrap_or(0),
        theme: SendDlgItemMessageW(h, 35, CB_GETCURSEL, 0, 0) as u8,
        index: crate::catalog::Rules {
            folders: lines(&text(h, 31)),
            depth: text(h, 32).trim().parse().unwrap_or(255),
            exclude: lines(&text(h, 33)),
        },
        hotkey: text(h, 10),
        rows: text(h, 11).trim().parse().unwrap_or(0),
        mode: SendDlgItemMessageW(h, 12, CB_GETCURSEL, 0, 0) as u8,
        english: checked(h, 20),
        startup: checked(h, 21),
        pinyin: checked(h, 22),
        files: checked(h, 24),
        programs: checked(h, 25),
        web: checked(h, 26),
        shell: checked(h, 27),
        calculator: checked(h, 28),
        links: checked(h, 29),
        clips: checked(h, 50),
        plugins: text(h, 129),
        aliases: text(h, 39),
        templates: config::templates(&text(h, 30))?,
    };
    c.validate()?;
    Ok(c)
}
unsafe fn save(h: HWND) -> Result<(), String> {
    ALIAS.flush(h)?;
    WEB.flush(h)?;
    PLUGIN.flush(h)?;
    let c = read(h)?;
    let owner = GetWindow(h, GW_OWNER);
    let old = panel::config().0;
    let next = 3 - HOT.get();
    let (mods, key) = config::hotkey(&c.hotkey).unwrap();
    let change = config::hotkey(&old.hotkey) != Some((mods, key));
    if change && RegisterHotKey(owner, next, mods, key) == 0 {
        return Err("热键已被占用 / Shortcut unavailable".into());
    }
    let enabling = c.clips && !old.clips;
    let result = (|| {
        if enabling
            && windows_sys::Win32::System::DataExchange::AddClipboardFormatListener(owner) == 0
        {
            return Err("无法监听剪贴板 / Clipboard unavailable".into());
        }
        if c.startup != old.startup {
            config::autostart(c.startup).map_err(|e| e.to_string())?
        }
        if let Err(e) = c.save(&crate::worker::home()) {
            if c.startup != old.startup {
                let _ = config::autostart(old.startup);
            }
            return Err(e);
        }
        Ok(())
    })();
    if result.is_err() {
        if enabling {
            windows_sys::Win32::System::DataExchange::RemoveClipboardFormatListener(owner);
        }
        if change {
            UnregisterHotKey(owner, next);
        }
        return result;
    }
    if change {
        unbind(owner);
        HOT.set(next)
    }
    panel::apply(owner, c, checked(h, 23));
    DestroyWindow(h);
    Ok(())
}
thread_local! {static THEME:Cell<crate::ui::Colors>=const{Cell::new(crate::ui::DARK)};}
unsafe fn repaint_theme(h: HWND, mode: u8) {
    let c = crate::ui::palette(mode);
    THEME.set(c);
    crate::ui::frame(h, c);
    RedrawWindow(
        h,
        null(),
        null_mut(),
        RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN,
    );
}
unsafe extern "system" fn proc(h: HWND, m: u32, a: usize, b: isize) -> isize {
    match m {
        WM_SETTINGCHANGE | WM_THEMECHANGED => {
            let mode = SendDlgItemMessageW(h, 35, CB_GETCURSEL, 0, 0);
            if mode == 0 {
                repaint_theme(h, 0);
            }
            0
        }
        WM_DRAWITEM if (40..=46).contains(&a) => {
            let item = &*(b as *const windows_sys::Win32::UI::Controls::DRAWITEMSTRUCT);
            let active = GetWindowLongPtrW(item.hwndItem, GWLP_USERDATA) != 0;
            let dc = item.hDC;
            let mut r = item.rcItem;
            let gap = GetDpiForWindow(h) as i32 * 14 / 96;
            SetDCBrushColor(
                dc,
                if active {
                    THEME.get().selection
                } else {
                    THEME.get().side
                },
            );
            FillRect(dc, &r, GetStockObject(DC_BRUSH));
            if active {
                let mut bar = r;
                bar.right = bar.left + gap / 4;
                SetDCBrushColor(dc, THEME.get().accent);
                FillRect(dc, &bar, GetStockObject(DC_BRUSH));
            }
            let font = SelectObject(dc, GetWindowLongPtrW(h, GWLP_USERDATA) as _);
            SetBkMode(dc, TRANSPARENT as _);
            SetTextColor(
                dc,
                if active {
                    THEME.get().accent
                } else {
                    THEME.get().text
                },
            );
            r.left += gap;
            let mut title = wide(&text(h, a as i32));
            DrawTextW(
                dc,
                title.as_mut_ptr(),
                -1,
                &mut r,
                DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX,
            );
            SelectObject(dc, font);
            if item.itemState & 16 != 0 {
                DrawFocusRect(dc, &item.rcItem);
            }
            1
        }
        WM_DRAWITEM => {
            let item = &*(b as *const windows_sys::Win32::UI::Controls::DRAWITEMSTRUCT);
            let dc = item.hDC;
            let c = THEME.get();
            let mut r = item.rcItem;
            let primary = a == 1;
            let down = item.itemState & 1 != 0;
            let disabled = item.itemState & 4 != 0;
            let radius = GetDpiForWindow(h) as i32 * 10 / 96;
            SetDCBrushColor(dc, c.bg);
            FillRect(dc, &r, GetStockObject(DC_BRUSH));
            panel::pill(dc, r, radius, if primary { c.accent } else { c.edge });
            InflateRect(&mut r, -1, -1);
            panel::pill(
                dc,
                r,
                radius,
                if down {
                    c.selection
                } else if primary {
                    c.accent
                } else {
                    c.side
                },
            );
            let old = SelectObject(dc, GetWindowLongPtrW(h, GWLP_USERDATA) as _);
            SetTextColor(
                dc,
                if disabled {
                    c.muted
                } else if primary && !down {
                    c.bg
                } else {
                    c.text
                },
            );
            SetBkMode(dc, TRANSPARENT as _);
            let mut title = wide(&text(h, a as i32));
            DrawTextW(
                dc,
                title.as_mut_ptr(),
                -1,
                &mut r,
                DT_SINGLELINE | DT_CENTER | DT_VCENTER | DT_NOPREFIX,
            );
            SelectObject(dc, old);
            if item.itemState & 16 != 0 {
                InflateRect(&mut r, -3, -3);
                DrawFocusRect(dc, &r);
            }
            1
        }
        WM_ERASEBKGND => {
            let mut r = std::mem::zeroed();
            GetClientRect(h, &mut r);
            SetDCBrushColor(a as _, THEME.get().bg);
            FillRect(a as _, &r, GetStockObject(DC_BRUSH));
            r.right = GetDpiForWindow(h) as i32 * 152 / 96;
            SetDCBrushColor(a as _, THEME.get().side);
            FillRect(a as _, &r, GetStockObject(DC_BRUSH));
            let d = GetDpiForWindow(h) as i32;
            let left = r.right + 24 * d / 96;
            GetClientRect(h, &mut r);
            SetDCBrushColor(a as _, THEME.get().edge);
            for y in [64, 460] {
                let top = y * d / 96;
                FillRect(
                    a as _,
                    &RECT {
                        left,
                        top,
                        right: r.right - 24 * d / 96,
                        bottom: top + 1,
                    },
                    GetStockObject(DC_BRUSH),
                );
            }
            1
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX | WM_CTLCOLORBTN => {
            let c = THEME.get();
            let id = GetDlgCtrlID(b as _);
            let bg = if matches!(id, 62 | 63) || m == WM_CTLCOLOREDIT || m == WM_CTLCOLORLISTBOX {
                c.side
            } else {
                c.bg
            };
            SetDCBrushColor(a as _, bg);
            SetBkColor(a as _, bg);
            SetTextColor(
                a as _,
                match id {
                    60 | 64 | 65 => c.muted,
                    61 | 62 => c.accent,
                    _ => c.text,
                },
            );
            GetStockObject(DC_BRUSH) as _
        }
        WM_COMMAND => {
            let result = match a & 65535 {
                35 if a >> 16 == CBN_SELCHANGE as usize => {
                    repaint_theme(h, SendDlgItemMessageW(h, 35, CB_GETCURSEL, 0, 0) as u8);
                    Ok(())
                }
                40..=46 => {
                    page(h, a & 65535);
                    Ok(())
                }
                90 if a >> 16 == LBN_SELCHANGE as usize => ALIAS.edit(h, 0),
                130 if a >> 16 == LBN_SELCHANGE as usize => PLUGIN.edit(h, 0),
                133..=136 => PLUGIN.edit(h, (a & 65535) - 130),
                110 if a >> 16 == LBN_SELCHANGE as usize => WEB.edit(h, 0),
                113 | 114 | 116 => WEB.edit(h, (a & 65535) - 110),
                93..=97 => ALIAS.edit(h, (a & 65535) - 90),
                34 => browse(h),
                51..=53 => transfer(h, a & 65535),
                1 => save(h),
                3 => import(h, false),
                4 => import(h, true),
                2 => {
                    DestroyWindow(h);
                    Ok(())
                }
                _ => Ok(()),
            };
            if (3..=39).contains(&(a & 65535)) {
                preview(h)
            }
            if let Err(e) = result {
                MessageBoxW(h, wide(&e).as_ptr(), w!("Wox Rust"), MB_ICONWARNING);
            }
            0
        }
        WM_DESTROY => {
            DeleteObject(GetWindowLongPtrW(GetDlgItem(h, 61), GWLP_USERDATA) as _);
            WINDOW.set(null_mut());
            DeleteObject(GetWindowLongPtrW(h, GWLP_USERDATA) as _);
            0
        }
        _ => DefWindowProcW(h, m, a, b),
    }
}
pub unsafe fn dialog(msg: &MSG) -> bool {
    let h = WINDOW.get();
    if h.is_null() {
        return false;
    }
    if msg.message == WM_KEYDOWN
        && (msg.hwnd == h || IsChild(h, msg.hwnd) != 0)
        && GetKeyState(VK_CONTROL as i32) < 0
    {
        match msg.wParam as u16 {
            VK_TAB => {
                cycle_page(h, GetKeyState(VK_SHIFT as i32) < 0);
                return true;
            }
            VK_S => {
                SendMessageW(h, WM_COMMAND, 1, 0);
                return true;
            }
            _ => {}
        }
    }
    IsDialogMessageW(h, msg) != 0
}
pub unsafe fn show(owner: HWND) {
    if !WINDOW.get().is_null() {
        SetForegroundWindow(WINDOW.get());
        return;
    }
    ShowWindow(owner, SW_HIDE);
    let (c, logging) = panel::config();
    let en = c.english;
    let inst = GetModuleHandleW(null());
    let class = w!("WoxRustPreferences");
    let wc = WNDCLASSW {
        hIcon: crate::ui::app_icon(GetSystemMetrics(SM_CXICON)),
        lpfnWndProc: Some(proc),
        hInstance: inst,
        lpszClassName: class,
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        hbrBackground: (COLOR_BTNFACE + 1) as _,
        ..std::mem::zeroed()
    };
    RegisterClassW(&wc);
    let style = WS_CAPTION | WS_SYSMENU;
    let mut cursor = std::mem::zeroed();
    GetCursorPos(&mut cursor);
    let mut monitor: MONITORINFO = std::mem::zeroed();
    monitor.cbSize = std::mem::size_of::<MONITORINFO>() as _;
    GetMonitorInfoW(
        MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST),
        &mut monitor,
    );
    let work = monitor.rcWork;
    let h = CreateWindowExW(
        0,
        class,
        if en {
            w!("Wox Rust · Settings")
        } else {
            w!("Wox Rust · 设置")
        },
        style,
        work.left + 8,
        work.top + 8,
        0,
        0,
        owner,
        null_mut(),
        inst,
        null(),
    );
    if h.is_null() {
        return;
    }
    WINDOW.set(h);
    let d = GetDpiForWindow(h) as i32;
    let px = |n: i32| n * d / 96;
    let mut r = RECT {
        left: 0,
        top: 0,
        right: px(772),
        bottom: px(520),
    };
    windows_sys::Win32::UI::HiDpi::AdjustWindowRectExForDpi(&mut r, style, 0, 0, d as _);
    let width = r.right - r.left;
    let height = r.bottom - r.top;
    SetWindowPos(
        h,
        HWND_TOP,
        work.left + ((work.right - work.left - width) / 2).max(0),
        work.top + ((work.bottom - work.top - height) / 2).max(0),
        width,
        height,
        0,
    );
    let font = CreateFontW(
        -px(15),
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
    SetWindowLongPtrW(h, GWLP_USERDATA, font as _);
    let add = |id: i32, kind: &str, title: &str, x, y, width, height, extra: u32| {
        let extra = if kind == "BUTTON" && extra <= 1 {
            BS_OWNERDRAW as u32
        } else {
            extra
        };
        let child = CreateWindowExW(
            0,
            wide(kind).as_ptr(),
            wide(title).as_ptr(),
            WS_CHILD | WS_VISIBLE | extra | if kind == "STATIC" { 0 } else { WS_TABSTOP },
            px(if (40..=46).contains(&id) || matches!(id, 62 | 63) {
                x
            } else {
                x + 152
            }),
            px(y),
            px(width),
            px(height),
            h,
            id as _,
            inst,
            null(),
        );
        SendMessageW(child, WM_SETFONT, font as _, 1);
        child
    };
    let label = |zh, english| if en { english } else { zh };
    let logo = add(63, "STATIC", "", 18, 24, 26, 26, 3 | 0x40);
    SendMessageW(logo, 0x170, crate::ui::app_icon(px(26)) as _, 0);
    let brand = add(62, "STATIC", "Wox Rust", 52, 26, 96, 30, 0);
    let title = add(61, "STATIC", "", 24, 24, 388, 36, 0);
    add(
        65,
        "STATIC",
        concat!("v", env!("CARGO_PKG_VERSION")),
        502,
        30,
        94,
        24,
        2,
    );
    let heading = CreateFontW(
        -px(19),
        0,
        0,
        0,
        600,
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
    if !heading.is_null() {
        SendMessageW(brand, WM_SETFONT, heading as _, 1);
        SendMessageW(title, WM_SETFONT, heading as _, 1);
        SetWindowLongPtrW(title, GWLP_USERDATA, heading as _);
    }
    for (i, title) in [
        label("常规", "General"),
        label("搜索来源", "Sources"),
        label("程序目录", "App folders"),
        label("网页模板", "Web"),
        label("外观", "Appearance"),
        label("快捷命令", "Aliases"),
        label("插件", "Plugins"),
    ]
    .iter()
    .enumerate()
    {
        add(
            40 + i as i32,
            "BUTTON",
            title,
            8,
            72 + i as i32 * 46,
            136,
            42,
            BS_OWNERDRAW as u32,
        );
    }
    let caption = |id, title: &str, x, y, width| {
        add(id, "STATIC", title, x, y, width, 24, 0);
    };
    caption(70, label("唤起快捷键", "Shortcut"), 24, 82, 260);
    caption(71, label("结果行数（1–10）", "Rows (1–10)"), 312, 82, 255);
    add(10, "EDIT", &c.hotkey, 24, 110, 260, 29, WS_BORDER | 128);
    add(
        11,
        "EDIT",
        &c.rows.to_string(),
        312,
        110,
        120,
        29,
        WS_BORDER | 8192,
    );
    caption(72, label("再次唤起时", "When reopening"), 24, 160, 260);
    let combo = add(12, "COMBOBOX", "", 24, 188, 260, 140, 3 | WS_VSCROLL);
    for title in [
        label("全选", "Select all"),
        label("保留", "Keep"),
        label("清空", "Clear"),
    ] {
        SendMessageW(combo, CB_ADDSTRING, 0, wide(title).as_ptr() as _);
    }
    SendMessageW(combo, CB_SETCURSEL, c.mode as _, 0);
    caption(
        73,
        label("界面与隐私", "Interface and privacy"),
        24,
        234,
        420,
    );
    caption(74, label("启用的搜索来源", "Enabled sources"), 24, 82, 420);
    let flags = [
        c.english,
        c.startup,
        c.pinyin,
        logging,
        c.files,
        c.programs,
        c.web,
        c.shell,
        c.calculator,
        c.links,
    ];
    let labels = if en {
        [
            "English",
            "Launch at login",
            "Pinyin",
            "Save history",
            "Everything",
            "Apps",
            "Web search",
            "CMD",
            "Calculator",
            "Links",
        ]
    } else {
        [
            "English",
            "登录时启动",
            "拼音",
            "记录历史",
            "文件搜索",
            "程序",
            "网页搜索",
            "CMD",
            "计算器",
            "链接",
        ]
    };

    for (i, on) in flags.into_iter().enumerate() {
        let id = 20 + i as i32;
        let y = if i < 4 {
            264 + i as i32 / 2 * 36
        } else {
            124 + (i as i32 - 4) / 2 * 48
        };
        add(
            id,
            "BUTTON",
            labels[i],
            24 + i as i32 % 2 * 288,
            y,
            260,
            28,
            3,
        );
        check(h, id, on)
    }
    add(
        3,
        "BUTTON",
        label("导入 Wox 设置", "Import Wox settings"),
        24,
        350,
        200,
        32,
        0,
    );
    let multi = WS_BORDER | WS_VSCROLL | 4 | 64 | 4096;
    caption(
        75,
        label(
            "便携程序目录 · 每行一个绝对路径",
            "Portable apps · one absolute path per line",
        ),
        24,
        82,
        450,
    );
    add(
        34,
        "BUTTON",
        label("添加目录…", "Browse…"),
        464,
        72,
        132,
        32,
        0,
    );
    add(
        31,
        "EDIT",
        &c.index.folders.join("\r\n"),
        24,
        112,
        572,
        96,
        multi,
    );
    caption(
        76,
        label(
            "子目录深度（0–8，0 仅本层）",
            "Depth (0–8, 0 for this folder only)",
        ),
        24,
        228,
        350,
    );
    add(
        32,
        "EDIT",
        &c.index.depth.to_string(),
        400,
        222,
        90,
        29,
        WS_BORDER | 8192,
    );
    caption(
        77,
        label(
            "排除文件或目录名 · 每行一条，支持 *",
            "Exclude names · one per line, * matches any text",
        ),
        24,
        265,
        570,
    );
    add(
        33,
        "EDIT",
        &c.index.exclude.join("\r\n"),
        24,
        292,
        572,
        74,
        multi,
    );
    caption(
        78,
        label(
            "仅影响上方目录，保存后自动刷新。支持 exe、lnk、bat、appref-ms",
            "Custom folders only · exe, lnk, bat, appref-ms · refresh on save",
        ),
        24,
        378,
        570,
    );
    let raw = add(30, "EDIT", &config::render(&c), 0, 0, 0, 0, multi);
    ShowWindow(raw, SW_HIDE);
    caption(
        79,
        label(
            "网页搜索 · 输入关键词和搜索词，网址中保留一个 {q}",
            "Web search · include exactly one {q} in the URL",
        ),
        24,
        76,
        572,
    );
    add(
        110,
        "LISTBOX",
        "",
        24,
        106,
        572,
        112,
        WS_BORDER | WS_VSCROLL | (LBS_NOTIFY | LBS_NOINTEGRALHEIGHT) as u32,
    );
    caption(80, label("关键词", "Keyword"), 24, 232, 120);
    caption(120, label("搜索网址", "Search URL"), 164, 232, 380);
    add(111, "EDIT", "", 24, 256, 126, 30, WS_BORDER | 128);
    add(112, "EDIT", "", 164, 256, 432, 30, WS_BORDER | 128);
    caption(121, "https://www.google.com/search?q={q}", 164, 294, 430);
    add(
        4,
        "BUTTON",
        label("导入搜索模板", "Import searches"),
        24,
        334,
        174,
        34,
        0,
    );
    add(116, "BUTTON", label("新建", "New"), 223, 334, 99, 34, 0);
    add(
        113,
        "BUTTON",
        label("添加 / 更新", "Add / Update"),
        333,
        334,
        148,
        34,
        0,
    );
    add(114, "BUTTON", label("删除", "Delete"), 492, 334, 104, 34, 0);
    WEB.list(h);
    add(60, "STATIC", "", 24, 426, 570, 36, 0);
    add(
        64,
        "STATIC",
        label(
            "Ctrl+Tab  切换分类     Ctrl+S  保存",
            "Ctrl+Tab  Switch page     Ctrl+S  Save",
        ),
        24,
        474,
        330,
        26,
        0,
    );
    add(1, "BUTTON", label("保存", "Save"), 382, 466, 100, 34, 1);
    add(2, "BUTTON", label("取消", "Cancel"), 496, 466, 100, 34, 0);
    caption(
        81,
        label("主题（即时预览）", "Theme (live preview)"),
        24,
        82,
        270,
    );
    let theme = add(35, "COMBOBOX", "", 312, 78, 270, 160, 3 | WS_VSCROLL);
    for choice in [
        label("跟随系统", "System"),
        label("浅色", "Light"),
        label("深色", "Dark"),
    ] {
        SendMessageW(theme, CB_ADDSTRING, 0, wide(choice).as_ptr() as _);
    }
    SendMessageW(theme, CB_SETCURSEL, c.theme as _, 0);
    for (id, title, value) in [
        (
            36,
            label("窗口宽度（480–1200）", "Width (480–1200)"),
            c.width,
        ),
        (
            37,
            label("结果字号（14–19）", "Result font (14–19)"),
            c.font,
        ),
        (
            38,
            label("不透明度（70–100%）", "Opacity (70–100%)"),
            c.opacity as i32,
        ),
    ] {
        let y = 140 + (id - 36) * 60;
        caption(id + 46, title, 24, y, 280);
        add(
            id,
            "EDIT",
            &value.to_string(),
            312,
            y - 4,
            130,
            30,
            WS_BORDER | 8192,
        );
    }
    caption(
        85,
        label(
            "可在设置中预览主题。保存后，搜索窗口下次唤起时生效。",
            "Defaults 800 / 17 / 100%. Save and reopen to apply.",
        ),
        24,
        340,
        574,
    );
    let raw = add(39, "EDIT", &c.aliases, 0, 0, 0, 0, multi);
    ShowWindow(raw, SW_HIDE);
    caption(
        86,
        label(
            "输入 @别名 使用，选择列表项即可修改",
            "Type @alias to launch. Select a row to edit.",
        ),
        24,
        76,
        570,
    );
    add(
        90,
        "LISTBOX",
        "",
        24,
        105,
        572,
        120,
        WS_BORDER | WS_VSCROLL | (LBS_NOTIFY | LBS_NOINTEGRALHEIGHT) as u32,
    );
    caption(87, label("别名", "Alias"), 24, 238, 120);
    caption(
        88,
        label("目标路径、网址或 > 命令", "Path, URL or > command"),
        166,
        238,
        400,
    );
    add(91, "EDIT", "", 24, 264, 130, 30, WS_BORDER | 128);
    add(92, "EDIT", "", 166, 264, 430, 30, WS_BORDER | 128);
    add(
        95,
        "BUTTON",
        label("选择文件", "File…"),
        24,
        310,
        104,
        32,
        0,
    );
    add(
        97,
        "BUTTON",
        label("选择目录", "Folder…"),
        134,
        310,
        104,
        32,
        0,
    );
    add(96, "BUTTON", label("新建", "New"), 259, 310, 95, 32, 0);
    add(
        93,
        "BUTTON",
        label("添加 / 更新", "Add / Update"),
        360,
        310,
        132,
        32,
        0,
    );
    add(94, "BUTTON", label("删除", "Delete"), 498, 310, 98, 32, 0);
    caption(
        89,
        label(
            "新建会清空输入框。点击保存后修改生效。",
            "New clears the fields. Save to apply changes.",
        ),
        24,
        360,
        570,
    );
    ALIAS.list(h);
    add(
        50,
        "BUTTON",
        label(
            "剪贴板历史（仅内存，30 条）",
            "Clipboard history (30 in memory)",
        ),
        252,
        350,
        338,
        32,
        3,
    );
    check(h, 50, c.clips);
    add(
        51,
        "BUTTON",
        label("导出配置", "Export"),
        24,
        388,
        154,
        28,
        0,
    );
    add(
        52,
        "BUTTON",
        label("导入配置", "Import"),
        186,
        388,
        154,
        28,
        0,
    );
    add(
        53,
        "BUTTON",
        label("恢复上次备份", "Restore backup"),
        348,
        388,
        206,
        28,
        0,
    );
    ShowWindow(add(129, "EDIT", &c.plugins, 0, 0, 0, 0, multi), SW_HIDE);
    caption(
        138,
        label(
            "仅启用可信 EXE，以当前用户权限运行，无沙箱",
            "Trusted EXEs only. Runs as you without a sandbox.",
        ),
        24,
        76,
        572,
    );
    add(
        130,
        "LISTBOX",
        "",
        24,
        105,
        572,
        120,
        WS_BORDER | WS_VSCROLL | (LBS_NOTIFY | LBS_NOINTEGRALHEIGHT) as u32,
    );
    caption(139, label("名称", "Name"), 24, 238, 130);
    caption(
        140,
        label("EXE 绝对路径", "Absolute EXE path"),
        166,
        238,
        430,
    );
    add(131, "EDIT", "", 24, 264, 130, 30, WS_BORDER | 128);
    add(132, "EDIT", "", 166, 264, 430, 30, WS_BORDER | 128);
    add(
        135,
        "BUTTON",
        label("选择文件", "File…"),
        24,
        310,
        104,
        32,
        0,
    );
    add(137, "BUTTON", label("启用", "Enable"), 138, 310, 94, 32, 3);
    add(136, "BUTTON", label("新建", "New"), 238, 310, 86, 32, 0);
    add(
        133,
        "BUTTON",
        label("添加或更新", "Add / update"),
        333,
        310,
        150,
        32,
        0,
    );
    add(134, "BUTTON", label("删除", "Delete"), 492, 310, 104, 32, 0);
    PLUGIN.list(h);
    repaint_theme(h, c.theme);
    page(h, 40);
    preview(h);
    if cfg!(test) && owner.is_null() {
        return;
    }
    ShowWindow(h, SW_SHOW);
    SetForegroundWindow(h);
    SetFocus(GetDlgItem(h, 10));
}

unsafe fn import(h: HWND, web: bool) -> Result<(), String> {
    let root = std::path::PathBuf::from(std::env::var_os("APPDATA").ok_or("APPDATA unavailable")?)
        .join("Wox/Settings");
    let (c, report) = config::preview(&read(h)?, &root, web)?;
    let prompt = format!(
        "{report}\n\n仅预览到编辑区，保存后生效。\nPreview changes in the editor? Save to apply."
    );
    if MessageBoxW(
        h,
        wide(&prompt).as_ptr(),
        w!("Wox 1.4 · Import"),
        MB_OKCANCEL | MB_DEFBUTTON2,
    ) == IDOK
    {
        if web {
            SetDlgItemTextW(h, 30, wide(&config::render(&c)).as_ptr());
            WEB.list(h);
        } else {
            check(h, 20, c.english);
            check(h, 22, c.pinyin);
            SetDlgItemTextW(h, 11, wide(&c.rows.to_string()).as_ptr());
            SendDlgItemMessageW(h, 12, CB_SETCURSEL, c.mode as _, 0);
        }
    }
    Ok(())
}

#[test]
fn preferences_roundtrip() {
    unsafe {
        show(null_mut());
        let h = WINDOW.get();
        assert!(!h.is_null());
        cycle_page(h, true);
        assert_eq!(text(h, 61), text(h, 46));
        cycle_page(h, false);
        assert_eq!(text(h, 61), text(h, 40));
        let original = panel::config().0;
        for (mode, name) in [(1, "general-light"), (2, "general-dark")] {
            SendDlgItemMessageW(h, 35, CB_SETCURSEL, mode, 0);
            SendMessageW(h, WM_COMMAND, 35 | ((CBN_SELCHANGE as usize) << 16), 0);
            assert_eq!(THEME.get().bg, crate::ui::palette(mode as u8).bg);
            crate::ui::desktop_test::snapshot(h, name);
        }
        SendDlgItemMessageW(h, 35, CB_SETCURSEL, original.theme as usize, 0);
        repaint_theme(h, original.theme);
        assert_eq!(read(h).unwrap(), original);
        SetDlgItemTextW(h, 91, w!("site"));
        SetDlgItemTextW(h, 92, w!("https://example.org"));
        ALIAS.edit(h, 3).unwrap();
        assert_eq!(read(h).unwrap().aliases, "site https://example.org");
        page(h, 45);

        SendDlgItemMessageW(h, 90, LB_SETCURSEL, 0, 0);
        ALIAS.edit(h, 0).unwrap();
        crate::ui::desktop_test::snapshot(h, "aliases");
        SetDlgItemTextW(h, 91, w!("test"));
        ALIAS.edit(h, 3).unwrap();
        assert_eq!(read(h).unwrap().aliases, "test https://example.org");
        SendDlgItemMessageW(h, 90, LB_SETCURSEL, 0, 0);
        ALIAS.edit(h, 4).unwrap();
        assert!(read(h).unwrap().aliases.is_empty());
        SetDlgItemTextW(h, 111, w!("docs"));
        SetDlgItemTextW(h, 112, w!("https://example.org"));
        assert!(WEB.edit(h, 3).is_err());
        SetDlgItemTextW(h, 112, w!("https://example.org/?q={q}"));
        WEB.edit(h, 3).unwrap();
        assert!(read(h).unwrap().templates.contains_key("docs"));
        SendDlgItemMessageW(h, 110, LB_SETCURSEL, original.templates.len(), 0);
        WEB.edit(h, 0).unwrap();
        assert_eq!(text(h, 111), "docs");
        WEB.edit(h, 4).unwrap();
        assert_eq!(read(h).unwrap().templates, original.templates);
        let summary = text(h, 60);
        page(h, 46);
        SetDlgItemTextW(h, 131, wide("echo").as_ptr());
        SetDlgItemTextW(h, 132, wide(r"C:\test path\echo.exe").as_ptr());
        PLUGIN.edit(h, 3).unwrap();
        assert!(read(h).unwrap().plugins.starts_with("-echo "));
        SendDlgItemMessageW(h, 130, LB_SETCURSEL, 0, 0);
        PLUGIN.edit(h, 0).unwrap();
        check(h, 137, true);
        PLUGIN.edit(h, 3).unwrap();
        assert!(read(h).unwrap().plugins.starts_with("+echo "));
        SendDlgItemMessageW(h, 130, LB_SETCURSEL, 0, 0);
        PLUGIN.edit(h, 4).unwrap();
        assert!(read(h).unwrap().plugins.is_empty());
        for i in [46, 41, 43, 45, 44, 40, 42] {
            SendMessageW(h, WM_COMMAND, i, 0);
            crate::ui::desktop_test::snapshot(h, &format!("settings-{i}"));
            for (j, ids) in PAGES.iter().enumerate() {
                for id in *ids {
                    let control = GetDlgItem(h, *id);
                    assert!(!control.is_null());
                    assert_eq!(
                        GetWindowLongW(control, GWL_STYLE) as u32 & WS_VISIBLE != 0,
                        i == 40 + j
                    );
                }
            }
        }
        SetDlgItemTextW(h, 36, w!("479"));
        assert!(read(h).is_err());
        SetDlgItemTextW(h, 36, w!("960"));
        SetDlgItemTextW(h, 37, w!("19"));
        SetDlgItemTextW(h, 38, w!("80"));
        SendDlgItemMessageW(h, 35, CB_SETCURSEL, 2, 0);
        let cfg = read(h).unwrap();
        assert_eq!(
            (cfg.width, cfg.font, cfg.opacity, cfg.theme),
            (960, 19, 80, 2)
        );
        let mut imported = original.clone();
        imported.clips = true;
        imported.startup = true;
        imported.width = 860;
        imported.aliases = "web https://example.org".into();
        populate(h, &imported);
        let staged = read(h).unwrap();
        assert_eq!(staged.width, 860);
        assert!(!staged.clips && !staged.startup);
        populate(h, &original);
        // EM_REPLACESEL sends EN_CHANGE like user input in a multiline edit.
        SendDlgItemMessageW(h, 31, 0xc2, 1, w!("C:\\Tools\r\nD:\\软件") as _);
        assert_ne!(text(h, 60), summary);
        assert_eq!(read(h).unwrap().index.folders.len(), 2);
        SetDlgItemTextW(h, 32, w!("9"));
        assert!(read(h).is_err());
        SendMessageW(h, WM_COMMAND, 2, 0);
        assert!(WINDOW.get().is_null());
        assert_eq!(panel::config().0, original);
    }
}
