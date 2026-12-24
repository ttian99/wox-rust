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
unsafe fn read(h: HWND) -> Result<Config, String> {
    let c = Config {
        version: 1,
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
        templates: config::templates(&text(h, 30))?,
    };
    c.validate()?;
    Ok(c)
}
unsafe fn save(h: HWND) -> Result<(), String> {
    let c = read(h)?;
    let owner = GetWindow(h, GW_OWNER);
    let old = panel::config().0;
    let next = 3 - HOT.get();
    let (mods, key) = config::hotkey(&c.hotkey).unwrap();
    let change = config::hotkey(&old.hotkey) != Some((mods, key));
    if change && RegisterHotKey(owner, next, mods, key) == 0 {
        return Err("热键已被占用 / Shortcut unavailable".into());
    }
    let result = (|| {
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
unsafe extern "system" fn proc(h: HWND, m: u32, a: usize, b: isize) -> isize {
    match m {
        WM_COMMAND => {
            let result = match a & 65535 {
                1 => save(h),
                3 => import(h, false),
                4 => import(h, true),
                2 => {
                    DestroyWindow(h);
                    Ok(())
                }
                _ => Ok(()),
            };
            if let Err(e) = result {
                MessageBoxW(h, wide(&e).as_ptr(), w!("Wox Rust"), MB_ICONWARNING);
            }
            0
        }
        WM_DESTROY => {
            WINDOW.set(null_mut());
            DeleteObject(GetWindowLongPtrW(h, GWLP_USERDATA) as _);
            0
        }
        _ => DefWindowProcW(h, m, a, b),
    }
}
pub unsafe fn dialog(msg: &MSG) -> bool {
    !WINDOW.get().is_null() && IsDialogMessageW(WINDOW.get(), msg) != 0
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
        lpfnWndProc: Some(proc),
        hInstance: inst,
        lpszClassName: class,
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        hbrBackground: (COLOR_BTNFACE + 1) as _,
        ..std::mem::zeroed()
    };
    RegisterClassW(&wc);
    let style = WS_CAPTION | WS_SYSMENU;
    let h = CreateWindowExW(
        0,
        class,
        if en {
            w!("Wox Rust · Settings")
        } else {
            w!("Wox Rust · 设置")
        },
        style,
        CW_USEDEFAULT,
        CW_USEDEFAULT,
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
        right: px(580),
        bottom: px(500),
    };
    AdjustWindowRectEx(&mut r, style, 0, 0);
    let width = r.right - r.left;
    let height = r.bottom - r.top;
    SetWindowPos(
        h,
        HWND_TOP,
        (GetSystemMetrics(0) - width) / 2,
        ((GetSystemMetrics(1) - height) / 2).max(0),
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
        let child = CreateWindowExW(
            0,
            wide(kind).as_ptr(),
            wide(title).as_ptr(),
            WS_CHILD | WS_VISIBLE | extra | if id == 0 { 0 } else { WS_TABSTOP },
            px(x),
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
    add(
        0,
        "STATIC",
        if en {
            "Shortcut (Ctrl+Alt+Space)"
        } else {
            "快捷键（Ctrl+Alt+Space）"
        },
        20,
        20,
        260,
        22,
        0,
    );
    add(10, "EDIT", &c.hotkey, 20, 46, 220, 28, WS_BORDER | 128);
    add(
        0,
        "STATIC",
        if en { "Rows 1–10" } else { "行数 1–10" },
        260,
        20,
        100,
        22,
        0,
    );
    add(
        11,
        "EDIT",
        &c.rows.to_string(),
        260,
        46,
        88,
        28,
        WS_BORDER | 8192,
    );
    add(
        0,
        "STATIC",
        if en { "Last query" } else { "上次查询" },
        370,
        20,
        190,
        22,
        0,
    );
    let combo = add(12, "COMBOBOX", "", 370, 46, 188, 130, 3);
    for label in if en {
        ["Select all", "Keep", "Clear"]
    } else {
        ["全选", "保留", "清空"]
    } {
        SendMessageW(combo, CB_ADDSTRING, 0, wide(label).as_ptr() as _);
    }
    SendMessageW(combo, CB_SETCURSEL, c.mode as _, 0);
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
    for i in 0..10 {
        let id = 20 + i as i32;
        add(
            id,
            "BUTTON",
            labels[i],
            20 + i as i32 % 5 * 109,
            94 + i as i32 / 5 * 34,
            109,
            28,
            3,
        );
        check(h, id, flags[i])
    }
    add(
        0,
        "STATIC",
        if en {
            "Search templates · one per line: keyword https://example.org/?q={q}"
        } else {
            "网页搜索模板 · 每行一个关键词，空格后填含 {q} 的网址"
        },
        20,
        174,
        540,
        25,
        0,
    );
    add(
        30,
        "EDIT",
        &config::render(&c),
        20,
        202,
        538,
        220,
        WS_BORDER | WS_VSCROLL | 4 | 64 | 4096,
    );
    add(
        1,
        "BUTTON",
        if en { "Save" } else { "保存" },
        358,
        445,
        96,
        34,
        1,
    );
    add(
        2,
        "BUTTON",
        if en { "Cancel" } else { "取消" },
        462,
        445,
        96,
        34,
        0,
    );
    add(
        3,
        "BUTTON",
        if en {
            "Import Wox settings"
        } else {
            "导入 Wox 设置"
        },
        20,
        445,
        155,
        34,
        0,
    );
    add(
        4,
        "BUTTON",
        if en {
            "Import searches"
        } else {
            "导入搜索模板"
        },
        180,
        445,
        155,
        34,
        0,
    );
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
        } else {
            check(h, 20, c.english);
            check(h, 22, c.pinyin);
            SetDlgItemTextW(h, 11, wide(&c.rows.to_string()).as_ptr());
            SendDlgItemMessageW(h, 12, CB_SETCURSEL, c.mode as _, 0);
        }
    }
    Ok(())
}
