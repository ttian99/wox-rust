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
const PAGES: [&[i32]; 6] = [
    &[
        10, 11, 12, 20, 21, 22, 23, 50, 51, 52, 53, 3, 70, 71, 72, 73,
    ],
    &[24, 25, 26, 27, 28, 29, 74],
    &[31, 32, 33, 34, 75, 76, 77, 78],
    &[30, 4, 79, 80],
    &[35, 81, 36, 37, 38, 82, 83, 84, 85],
    &[39, 86, 87],
];
unsafe fn page(h: HWND, id: usize) {
    for (i, controls) in PAGES.iter().enumerate() {
        let active = id == 40 + i;
        check(h, 40 + i as i32, active);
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
    preview(h);
}
unsafe fn transfer(h: HWND, id: usize) -> Result<(), String> {
    use std::path::PathBuf;
    if id == 51 {
        let c = read(h)?;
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
        aliases: text(h, 39),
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
unsafe extern "system" fn proc(h: HWND, m: u32, a: usize, b: isize) -> isize {
    match m {
        WM_COMMAND => {
            let result = match a & 65535 {
                40..=45 => {
                    page(h, a & 65535);
                    Ok(())
                }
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
        right: px(620),
        bottom: px(520),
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
            WS_CHILD | WS_VISIBLE | extra | if kind == "STATIC" { 0 } else { WS_TABSTOP },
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
    let label = |zh, english| if en { english } else { zh };
    for (i, title) in [
        label("常规", "General"),
        label("搜索来源", "Sources"),
        label("程序目录", "App folders"),
        label("网页模板", "Web"),
        label("外观", "Appearance"),
        label("快捷命令", "Aliases"),
    ]
    .iter()
    .enumerate()
    {
        add(
            40 + i as i32,
            "BUTTON",
            title,
            20 + i as i32 * 96,
            18,
            96,
            36,
            (BS_PUSHLIKE | BS_CHECKBOX) as u32,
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
    caption(
        79,
        label(
            "网页搜索 · 每行一个关键词和网址",
            "Web shortcuts · one keyword and URL per line",
        ),
        24,
        82,
        550,
    );
    caption(80, "g   https://www.google.com/search?q={q}", 24, 110, 550);
    add(30, "EDIT", &config::render(&c), 24, 140, 572, 190, multi);
    add(
        4,
        "BUTTON",
        label("导入搜索模板", "Import web shortcuts"),
        24,
        350,
        220,
        32,
        0,
    );
    add(60, "STATIC", "", 24, 420, 570, 44, 0);
    add(1, "BUTTON", label("保存", "Save"), 382, 466, 100, 34, 1);
    add(2, "BUTTON", label("取消", "Cancel"), 496, 466, 100, 34, 0);
    caption(
        81,
        label("搜索窗口主题", "Search window theme"),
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
            "默认宽度 800，字号 17，不透明度 100%。保存后再次唤起生效。",
            "Defaults 800 / 17 / 100%. Save and reopen to apply.",
        ),
        24,
        340,
        574,
    );
    caption(
        86,
        label(
            "每行一个别名和目标，输入 @别名 使用",
            "One alias and target per line. Type @alias to launch.",
        ),
        24,
        82,
        570,
    );
    caption(
        87,
        label(
            r"示例   docs C:\Docs    或    hello > echo hello",
            r"Examples   docs C:\Docs    or    hello > echo hello",
        ),
        24,
        112,
        570,
    );
    add(39, "EDIT", &c.aliases, 24, 144, 572, 244, multi);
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
        let original = panel::config().0;
        assert_eq!(read(h).unwrap(), original);
        let summary = text(h, 60);
        for i in [41, 43, 45, 44, 40, 42] {
            SendMessageW(h, WM_COMMAND, i, 0);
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
