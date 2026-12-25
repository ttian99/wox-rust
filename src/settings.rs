#![allow(unsafe_op_in_unsafe_fn)]
#[path = "settings_view.rs"]
mod view;
use crate::{
    config::{self, Config},
    panel,
};
use std::{
    cell::Cell,
    ptr::{null, null_mut},
};
use windows_sys::Win32::UI::Controls::{
    ICC_BAR_CLASSES, INITCOMMONCONTROLSEX, InitCommonControlsEx, TBM_SETRANGEMAX, TBM_SETRANGEMIN,
};
const TBM_GETPOS: u32 = WM_USER;
const SS_OWNERDRAW: u32 = 13;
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
thread_local! {static BOUND:Cell<bool>=const{Cell::new(false)};}
pub fn bound() -> bool {
    BOUND.get()
}
pub unsafe fn bind(h: HWND) -> bool {
    let (mods, key) = config::hotkey(&panel::config().0.hotkey).unwrap();
    let ok = RegisterHotKey(h, HOT.get(), mods, key) != 0;
    BOUND.set(ok);
    ok
}
pub unsafe fn unbind(h: HWND) {
    UnregisterHotKey(h, HOT.get());
    BOUND.set(false);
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
pub(super) unsafe fn footer_hint(h: HWND, missing: bool) {
    let en = panel::appearance(|cfg| cfg.english);
    let msg = match (missing, en) {
        (true, true) => w!("No matching settings"),
        (true, false) => w!("未找到匹配的设置"),
        (false, true) => w!("Ctrl+Tab  Switch page     Ctrl+S  Save"),
        (false, false) => w!("Ctrl+Tab  切换分类     Ctrl+S  保存"),
    };
    SetDlgItemTextW(h, 64, msg);
}
const PAGES: [&[i32]; 9] = [
    &[
        10, 11, 12, 20, 21, 22, 70, 71, 72, 73, 190, 191, 192, 193, 194, 195, 196, 197,
    ],
    &[
        24, 25, 26, 27, 28, 29, 74, 200, 201, 202, 203, 204, 205, 206, 207,
    ],
    &[31, 32, 33, 34, 75, 76, 77, 78, 215, 216, 217, 218],
    &[4, 79, 80, 110, 111, 112, 113, 114, 116, 120, 121],
    &[
        35, 81, 36, 37, 38, 82, 83, 84, 85, 160, 161, 162, 163, 164, 165, 166, 167, 168, 169, 170,
        171, 172, 173, 174, 180, 181, 182, 183, 219,
    ],
    &[86, 87, 88, 89, 90, 91, 92, 93, 94, 95, 96, 97],
    &[130, 131, 132, 133, 134, 135, 136, 137, 138, 139, 140],
    &[23, 50, 150, 151, 208, 209, 210, 211],
    &[3, 51, 52, 53, 152, 153, 212, 213, 214],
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
    footer_hint(h, false);
    windows_sys::Win32::UI::Shell::DragAcceptFiles(h, (id == 42) as i32);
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
unsafe fn open_folder(path: Option<std::path::PathBuf>) -> Result<(), String> {
    let path = path
        .filter(|p| p.is_dir())
        .ok_or("目录不存在 / Folder unavailable")?;
    let name = wide(&path.to_string_lossy());
    if windows_sys::Win32::UI::Shell::ShellExecuteW(
        null_mut(),
        w!("open"),
        name.as_ptr(),
        null(),
        null(),
        SW_SHOW,
    ) as isize
        <= 32
    {
        return Err("无法打开目录 / Cannot open folder".into());
    }
    Ok(())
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
        (219, c.path_font.to_string()),
        (38, c.opacity.to_string()),
        (39, c.aliases.clone()),
    ] {
        SetDlgItemTextW(h, id, wide(&value).as_ptr());
    }
    ALIAS.list(h);
    WEB.list(h);
    for (id, on) in [
        (190, c.show_on_start),
        (191, c.hide_on_blur),
        (192, c.footer),
        (22, c.pinyin),
        (24, c.files),
        (25, c.programs),
        (26, c.web),
        (28, c.calculator),
        (29, c.links),
    ] {
        check(h, id, on)
    }
    for (id, n) in [
        (12, c.mode),
        (35, c.theme),
        (20, c.english as u8),
        (193, c.placement),
    ] {
        SendDlgItemMessageW(h, id, CB_SETCURSEL, n as _, 0);
    }
    repaint_theme(h, c.theme);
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
        path_font: text(h, 219).parse().unwrap_or(0),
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
        english: SendDlgItemMessageW(h, 20, CB_GETCURSEL, 0, 0) == 1,
        show_on_start: checked(h, 190),
        hide_on_blur: checked(h, 191),
        footer: checked(h, 192),
        placement: SendDlgItemMessageW(h, 193, CB_GETCURSEL, 0, 0) as u8,
        clip_limit: text(h, 209).parse().unwrap_or_default(),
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
    let change = !BOUND.get() || config::hotkey(&old.hotkey) != Some((mods, key));
    if change && RegisterHotKey(owner, next, mods, key) == 0 {
        return Err(format!(
            "{} 注册失败，请更换组合键 / Shortcut unavailable",
            c.hotkey
        ));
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
        HOT.set(next);
        BOUND.set(true)
    }
    panel::apply(owner, c, checked(h, 23));
    DestroyWindow(h);
    Ok(())
}
thread_local! {static THEME:Cell<crate::ui::Colors>=const{Cell::new(crate::ui::DARK)};}
unsafe fn repaint_theme(h: HWND, mode: u8) {
    let c = crate::ui::palette(0);
    view::select(h, mode);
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
        WM_SETTINGCHANGE | WM_THEMECHANGED | WM_DWMCOLORIZATIONCOLORCHANGED => {
            let mode = SendDlgItemMessageW(h, 35, CB_GETCURSEL, 0, 0);
            if mode >= 0 {
                repaint_theme(h, mode as u8);
            }
            0
        }
        WM_CONTEXTMENU if matches!(GetDlgCtrlID(a as HWND), 90 | 110 | 130) => {
            if let Err(e) = view::list_menu(h, a as HWND, b) {
                MessageBoxW(h, wide(&e).as_ptr(), w!("Wox Rust"), MB_ICONWARNING);
            }
            0
        }
        WM_DPICHANGED if !GetDlgItem(h, 153).is_null() => {
            let r = &*(b as *const RECT);
            view::fonts(h);
            SetWindowPos(
                h,
                null_mut(),
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            view::layout(h);
            0
        }
        WM_SIZE if a != SIZE_MINIMIZED as usize => {
            view::layout(h);
            0
        }
        WM_GETMINMAXINFO => {
            let min = &mut *(b as *mut MINMAXINFO);
            let d = GetDpiForWindow(h) as i32;
            min.ptMinTrackSize = POINT {
                x: 812 * d / 96,
                y: 600 * d / 96,
            };
            0
        }
        WM_HSCROLL if !((b as HWND).is_null()) => {
            let id = GetDlgCtrlID(b as HWND);
            if (180..=183).contains(&id) {
                let n = SendMessageW(b as HWND, TBM_GETPOS, 0, 0);
                SetDlgItemTextW(
                    h,
                    if id == 183 { 219 } else { id - 144 },
                    wide(&n.to_string()).as_ptr(),
                );
            }
            0
        }
        WM_DROPFILES => {
            view::drop_dirs(h, a as _);
            0
        }
        WM_MEASUREITEM if matches!(a, 12 | 20 | 35 | 193 | 90 | 110 | 130) => {
            let item = &mut *(b as *mut windows_sys::Win32::UI::Controls::MEASUREITEMSTRUCT);
            item.itemHeight = 32 * GetDpiForWindow(h) / 96;
            1
        }
        WM_DRAWITEM if matches!(a, 12 | 20 | 35 | 193) => {
            view::choice(&*(b as *const windows_sys::Win32::UI::Controls::DRAWITEMSTRUCT));
            1
        }
        WM_DRAWITEM if matches!(a, 90 | 110 | 130) => {
            view::list_row(
                h,
                &*(b as *const windows_sys::Win32::UI::Controls::DRAWITEMSTRUCT),
            );
            1
        }
        WM_DRAWITEM if (160..=173).contains(&a) => {
            view::tile(
                h,
                &*(b as *const windows_sys::Win32::UI::Controls::DRAWITEMSTRUCT),
            );
            1
        }
        WM_DRAWITEM if (40..=48).contains(&a) => {
            view::navigation(
                h,
                &*(b as *const windows_sys::Win32::UI::Controls::DRAWITEMSTRUCT),
            );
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
                } else if matches!(a, 94 | 114 | 134 | 210 | 211) && !down {
                    if crate::themes::dark(c.bg) {
                        0x8888ff
                    } else {
                        0x3020b4
                    }
                } else if down {
                    c.active
                } else if primary {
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
            view::background(h, a as _);
            1
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX | WM_CTLCOLORBTN => {
            let c = THEME.get();
            let id = GetDlgCtrlID(b as _);
            let bg =
                if matches!(id, 62 | 63 | 65) || m == WM_CTLCOLOREDIT || m == WM_CTLCOLORLISTBOX {
                    c.side
                } else {
                    c.bg
                };
            SetDCBrushColor(a as _, bg);
            SetBkColor(a as _, bg);
            SetTextColor(
                a as _,
                match id {
                    64 | 65 | 200..=206 | 151 | 121 | 85 | 78 => c.muted,
                    61 | 62 => c.accent,
                    _ => c.text,
                },
            );
            GetStockObject(DC_BRUSH) as _
        }
        WM_TIMER if a == 1 => {
            if GetWindowLongPtrW(GetDlgItem(h, 41), GWLP_USERDATA) != 0 {
                let state = panel::source_status(panel::appearance(|c| c.english));
                if text(h, 206) != state {
                    SetDlgItemTextW(h, 206, wide(&state).as_ptr());
                }
            }
            0
        }
        WM_COMMAND => {
            let result = match a & 65535 {
                12 | 20 | 35 | 193 if matches!((a >> 16) as u32, CBN_DROPDOWN | CBN_CLOSEUP) => {
                    view::dropdown(b as HWND, (a >> 16) as u32 == CBN_DROPDOWN);
                    Ok(())
                }
                66 if a >> 16 == EN_CHANGE as usize => {
                    view::search(h, false);
                    Ok(())
                }
                160..=172 | 174 => {
                    let mode = if a == 174 { 0 } else { (a & 65535) - 160 };
                    if a == 174 {
                        let def = Config::default();
                        for (id, n) in [
                            (36, def.width),
                            (37, def.font),
                            (219, def.path_font),
                            (38, def.opacity as i32),
                        ] {
                            SetDlgItemTextW(h, id, wide(&n.to_string()).as_ptr());
                        }
                    }
                    SendDlgItemMessageW(h, 35, CB_SETCURSEL, mode, 0);
                    view::select(h, mode as u8);
                    Ok(())
                }
                36..=38 | 219 if a >> 16 == EN_CHANGE as usize => {
                    view::sync_bar(h, (a & 65535) as i32);
                    Ok(())
                }
                35 if a >> 16 == CBN_SELCHANGE as usize => {
                    repaint_theme(h, SendDlgItemMessageW(h, 35, CB_GETCURSEL, 0, 0) as u8);
                    Ok(())
                }
                40..=48 => {
                    page(h, a & 65535);
                    Ok(())
                }
                90 | 110 | 130 if a >> 16 == LBN_DBLCLK as usize => {
                    SetFocus(GetDlgItem(h, (a & 65535) as i32 + 2));
                    Ok(())
                }
                215 | 216 => view::folder_action(h, a == 216),
                217 | 218 => {
                    let n = text(h, 32).parse::<i32>().unwrap_or(0).clamp(0, 8);
                    SetDlgItemTextW(
                        h,
                        32,
                        wide(&(n + if a == 217 { -1 } else { 1 }).clamp(0, 8).to_string()).as_ptr(),
                    );
                    Ok(())
                }
                90 if a >> 16 == LBN_SELCHANGE as usize => ALIAS.edit(h, 0),
                130 if a >> 16 == LBN_SELCHANGE as usize => PLUGIN.edit(h, 0),
                133..=136 => PLUGIN.edit(h, (a & 65535) - 130),
                110 if a >> 16 == LBN_SELCHANGE as usize => WEB.edit(h, 0),
                113 | 114 | 116 => WEB.edit(h, (a & 65535) - 110),
                93..=97 => ALIAS.edit(h, (a & 65535) - 90),
                196 | 197 => {
                    let n = text(h, 11).parse::<i32>().unwrap_or(6).clamp(1, 20);
                    let next = (n + if a == 196 { -1 } else { 1 }).clamp(1, 20);
                    SetDlgItemTextW(h, 11, wide(&next.to_string()).as_ptr());
                    Ok(())
                }
                207 => {
                    panel::rebuild_index();
                    SendMessageW(h, WM_TIMER, 1, 0);
                    Ok(())
                }
                210 | 211 => {
                    let prompt = if a == 210 {
                        w!(
                            "立即清空搜索历史和学习排序？收藏和置顶将保留。\nClear history and learned rankings now? Favorites and pins are kept."
                        )
                    } else {
                        w!(
                            "立即清空全部剪贴板历史（含收藏）？\nClear clipboard history including starred entries now?"
                        )
                    };
                    if MessageBoxW(
                        h,
                        prompt,
                        w!("Wox Rust"),
                        MB_YESNO | MB_DEFBUTTON2 | MB_ICONWARNING,
                    ) == IDYES
                    {
                        panel::clear_history(a == 211);
                    }
                    Ok(())
                }
                212 | 213 => open_folder(if a == 213 {
                    Some(crate::worker::home())
                } else {
                    std::env::current_exe()
                        .ok()
                        .and_then(|p| p.parent().map(|d| d.to_owned()))
                }),
                214 => {
                    if MessageBoxW(
                        h,
                        w!(
                            "重置常规、外观、来源、目录和搜索模板？保留插件、启动项、CMD 及隐私选项。保存后生效。\nReset preferences? Plugins, login, CMD and privacy settings are kept until changed."
                        ),
                        w!("Wox Rust"),
                        MB_YESNO | MB_DEFBUTTON2,
                    ) == IDYES
                    {
                        populate(h, &Config::default());
                    }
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
            if let Err(e) = result {
                MessageBoxW(h, wide(&e).as_ptr(), w!("Wox Rust"), MB_ICONWARNING);
            }
            0
        }
        WM_DESTROY => {
            for id in [61, 64, 73] {
                DeleteObject(GetWindowLongPtrW(GetDlgItem(h, id), GWLP_USERDATA) as _);
            }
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
    if matches!(msg.message, WM_KEYDOWN | WM_SYSKEYDOWN) && msg.hwnd == GetDlgItem(h, 10) {
        let key = msg.wParam as u16;
        let ctrl = GetKeyState(VK_CONTROL as i32) < 0;
        let alt = GetKeyState(VK_MENU as i32) < 0;
        let shift = GetKeyState(VK_SHIFT as i32) < 0;
        let editing_shortcut =
            ctrl && !alt && !shift && matches!(key, VK_S | VK_F | VK_A | VK_X | VK_C | VK_V | VK_Z);
        if (ctrl || alt)
            && (key == VK_SPACE || (VK_0..=VK_9).contains(&key) || (VK_A..=VK_Z).contains(&key))
            && !editing_shortcut
        {
            let mut value = String::new();
            if ctrl {
                value.push_str("Ctrl+");
            }
            if alt {
                value.push_str("Alt+");
            }
            if shift {
                value.push_str("Shift+");
            }
            if key == VK_SPACE {
                value.push_str("Space")
            } else {
                value.push(key as u8 as char);
            }
            SetDlgItemTextW(h, 10, wide(&value).as_ptr());
            return true;
        }
    }
    if msg.message == WM_KEYDOWN
        && msg.hwnd == GetDlgItem(h, 66)
        && msg.wParam == VK_RETURN as usize
    {
        view::search(h, true);
        return true;
    }
    if msg.message == WM_KEYDOWN
        && (msg.hwnd == h || IsChild(h, msg.hwnd) != 0)
        && GetKeyState(VK_CONTROL as i32) < 0
    {
        match msg.wParam as u16 {
            VK_F => {
                SetFocus(GetDlgItem(h, 66));
                SendDlgItemMessageW(h, 66, 0xb1, 0, -1);
                return true;
            }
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
    let class = if crate::ui::isolated_test() {
        w!("WoxRustVerifyPreferences")
    } else {
        w!("WoxRustPreferences")
    };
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
    view::reset();
    InitCommonControlsEx(&INITCOMMONCONTROLSEX {
        dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as _,
        dwICC: ICC_BAR_CLASSES,
    });
    let style = WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN;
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
        right: px(880),
        bottom: px(588),
    };
    windows_sys::Win32::UI::HiDpi::AdjustWindowRectExForDpi(&mut r, style, 0, 0, d as _);
    let width = (r.right - r.left).min(work.right - work.left);
    let height = (r.bottom - r.top).min(work.bottom - work.top);
    SetWindowPos(
        h,
        HWND_TOP,
        work.left + ((work.right - work.left - width) / 2).max(0),
        work.top + ((work.bottom - work.top - height) / 2).max(0),
        width,
        height,
        0,
    );
    let add = |id: i32, kind: &str, title: &str, x, y, width, height, extra: u32| {
        let extra = if kind == "BUTTON" && extra <= 1 {
            BS_OWNERDRAW as u32
        } else if kind == "COMBOBOX" {
            extra | (CBS_OWNERDRAWFIXED | CBS_HASSTRINGS) as u32
        } else if kind == "EDIT" && width > 0 {
            extra & !WS_BORDER
        } else {
            extra
        };
        let child = CreateWindowExW(
            0,
            wide(kind).as_ptr(),
            wide(title).as_ptr(),
            WS_CHILD | WS_VISIBLE | extra | if kind == "STATIC" { 0 } else { WS_TABSTOP },
            px(if (40..=48).contains(&id) || matches!(id, 62 | 63) {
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
        view::register(child, id, kind, (x, y, width, height), extra);
        child
    };
    let label = |zh, english| if en { english } else { zh };
    add(
        66,
        "EDIT",
        "",
        192,
        14,
        404,
        36,
        WS_BORDER | ES_AUTOHSCROLL as u32,
    );
    let logo = add(63, "STATIC", "", 18, 19, 26, 26, 3 | 0x40);
    SendMessageW(logo, 0x170, crate::ui::app_icon(px(26)) as _, 0);
    add(62, "STATIC", "Wox Rust", 52, 19, 116, 30, 0);
    add(61, "STATIC", "", 24, 18, 152, 36, 0);
    add(
        65,
        "STATIC",
        concat!("v", env!("CARGO_PKG_VERSION")),
        24,
        0,
        136,
        24,
        0,
    );
    for (i, title) in [
        label("常规", "General"),
        label("搜索来源", "Sources"),
        label("程序目录", "App folders"),
        label("网页模板", "Web"),
        label("外观", "Appearance"),
        label("快捷命令", "Aliases"),
        label("插件", "Plugins"),
        label("隐私与历史", "Privacy"),
        label("关于与配置", "About"),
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
            160,
            40,
            BS_OWNERDRAW as u32,
        );
    }
    let caption = |id, title: &str, x, y, width| {
        add(id, "STATIC", title, x, y, width, 24, 0);
    };
    caption(70, label("唤起快捷键", "Shortcut"), 24, 82, 260);
    caption(
        71,
        label("最多显示（1–20 行）", "Max rows (1–20)"),
        312,
        82,
        255,
    );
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
        label("启动与搜索行为", "Startup and search"),
        24,
        244,
        420,
    );
    caption(194, label("窗口位置", "Window position"), 312, 160, 260);
    caption(195, label("界面语言", "Language"), 24, 398, 200);
    for (id, x, y, names, n) in [
        (
            20,
            312,
            394,
            vec!["简体中文", "English"],
            c.english as usize,
        ),
        (
            193,
            312,
            188,
            vec![
                label("靠上", "Upper"),
                label("居中", "Center"),
                label("记住拖动位置", "Remember position"),
            ],
            c.placement as usize,
        ),
    ] {
        let combo = add(id, "COMBOBOX", "", x, y, 260, 140, 3 | WS_VSCROLL);
        for name in names {
            SendMessageW(combo, CB_ADDSTRING, 0, wide(name).as_ptr() as _);
        }
        SendMessageW(combo, CB_SETCURSEL, n, 0);
    }
    for (id, title, x, y, on) in [
        (
            190,
            label("启动时显示搜索框", "Show launcher on start"),
            24,
            276,
            c.show_on_start,
        ),
        (
            191,
            label("失去焦点时隐藏", "Hide on focus loss"),
            312,
            316,
            c.hide_on_blur,
        ),
        (
            192,
            label("显示底部快捷提示", "Show shortcut hints"),
            24,
            356,
            c.footer,
        ),
    ] {
        add(id, "BUTTON", title, x, y, 260, 28, 3);
        check(h, id, on);
    }
    add(196, "BUTTON", "−", 440, 108, 40, 32, 0);
    add(197, "BUTTON", "+", 488, 108, 40, 32, 0);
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
        if i == 0 {
            continue;
        }
        let (x, y, width) = match i {
            1 => (312, 276, 260),
            2 => (24, 316, 260),
            3 => (24, 130, 572),
            _ => (
                24 + ((i as i32 - 4) % 2) * 288,
                116 + (i as i32 - 4) / 2 * 78,
                266,
            ),
        };
        add(id, "BUTTON", labels[i], x, y, width, 28, 3);
        check(h, id, on)
    }
    for (i, hint) in [
        label("使用 Everything 查找文件", "Find files with Everything"),
        label(
            "开始菜单、桌面和自定义目录",
            "Start menu, desktop and folders",
        ),
        label("例如 g rust", "Example: g rust"),
        label("通过 > 执行命令", "Run commands with >"),
        label("例如 12 * 8", "Example: 12 * 8"),
        label("打开网址和本地路径", "Open URLs and paths"),
    ]
    .into_iter()
    .enumerate()
    {
        let i = i as i32;
        caption(200 + i, hint, 24 + i % 2 * 288, 148 + i / 2 * 78, 270);
    }
    caption(206, &panel::source_status(en), 24, 352, 568);
    add(
        207,
        "BUTTON",
        label("重建索引", "Rebuild index"),
        24,
        388,
        150,
        34,
        0,
    );
    SetTimer(h, 1, 2000, None);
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
            "程序目录 · 可拖入文件夹，每行一个路径",
            "Portable apps · one absolute path per line",
        ),
        24,
        82,
        432,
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
        multi | ES_AUTOHSCROLL as u32,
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
    add(
        215,
        "BUTTON",
        label("打开当前目录", "Open folder"),
        24,
        410,
        150,
        30,
        0,
    );
    add(
        216,
        "BUTTON",
        label("移除当前行", "Remove row"),
        184,
        410,
        150,
        30,
        0,
    );
    add(217, "BUTTON", "−", 500, 221, 40, 30, 0);
    add(218, "BUTTON", "+", 548, 221, 40, 30, 0);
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
        (LBS_NOTIFY | LBS_NOINTEGRALHEIGHT | LBS_OWNERDRAWFIXED | LBS_HASSTRINGS) as u32,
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
    add(64, "STATIC", "", 24, 474, 330, 26, 0);
    footer_hint(h, false);
    add(1, "BUTTON", label("保存", "Save"), 382, 466, 100, 34, 1);
    add(2, "BUTTON", label("取消", "Cancel"), 496, 466, 100, 34, 0);
    caption(
        81,
        label("主题（即时预览）", "Theme (live preview)"),
        24,
        82,
        270,
    );
    let theme = add(35, "COMBOBOX", "", 312, 74, 270, 320, 3 | WS_VSCROLL);
    for choice in [
        label("跟随系统", "System"),
        label("浅色", "Light"),
        label("深色", "Dark"),
    ] {
        SendMessageW(theme, CB_ADDSTRING, 0, wide(choice).as_ptr() as _);
    }
    for name in crate::themes::NAMES {
        SendMessageW(
            theme,
            CB_ADDSTRING,
            0,
            wide(&format!("Wox · {name}")).as_ptr() as _,
        );
    }
    SendMessageW(theme, CB_SETCURSEL, c.theme as _, 0);
    for (i, name) in [
        label("跟随系统", "Auto"),
        label("浅色", "Light"),
        label("深色", "Dark"),
        "Black & White",
        "Blur Black",
        "Blur White",
        "Dark",
        "Gray",
        "Light",
        "Metro Server",
        "Pink",
        "System Dark",
        "System Light",
    ]
    .into_iter()
    .enumerate()
    {
        let i = i as i32;
        add(
            160 + i,
            "BUTTON",
            name,
            24 + (i % 7) * 82,
            110 + (i / 7) * 54,
            78,
            51,
            0,
        );
    }
    add(
        174,
        "BUTTON",
        label("恢复默认", "Reset"),
        516,
        170,
        80,
        32,
        0,
    );
    add(173, "STATIC", "", 24, 220, 572, 82, SS_OWNERDRAW);
    for (id, title, value) in [
        (
            36,
            label("窗口宽度（480–1200）", "Width (480–1200)"),
            c.width,
        ),
        (37, label("标题字号（14–19）", "Title font (14–19)"), c.font),
        (
            38,
            label("不透明度（70–100%）", "Opacity (70–100%)"),
            c.opacity as i32,
        ),
    ] {
        let y = 314 + (id - 36) * 36;
        let bar = add(id + 144, "msctls_trackbar32", "", 225, y - 3, 270, 28, 16);
        let (min, max) = match id {
            36 => (480, 1200),
            37 => (14, 19),
            _ => (70, 100),
        };
        SendMessageW(bar, TBM_SETRANGEMIN, 0, min);
        SendMessageW(bar, TBM_SETRANGEMAX, 1, max);
        caption(id + 46, title, 24, y, 198);
        add(
            id,
            "EDIT",
            &value.to_string(),
            512,
            y - 4,
            84,
            28,
            WS_BORDER | 8192,
        );
        view::sync_bar(h, id);
    }
    caption(
        85,
        label("路径字号（11–16）", "Path font (11–16)"),
        24,
        422,
        198,
    );
    let bar = add(183, "msctls_trackbar32", "", 225, 419, 270, 28, 16);
    SendMessageW(bar, TBM_SETRANGEMIN, 0, 11);
    SendMessageW(bar, TBM_SETRANGEMAX, 1, 16);
    add(
        219,
        "EDIT",
        &c.path_font.to_string(),
        512,
        418,
        84,
        28,
        WS_BORDER | 8192,
    );
    view::sync_bar(h, 219);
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
        (LBS_NOTIFY | LBS_NOINTEGRALHEIGHT | LBS_OWNERDRAWFIXED | LBS_HASSTRINGS) as u32,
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
            "剪贴板历史（仅在内存中保留）",
            "Clipboard history (in memory)",
        ),
        24,
        186,
        572,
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
        (LBS_NOTIFY | LBS_NOINTEGRALHEIGHT | LBS_OWNERDRAWFIXED | LBS_HASSTRINGS) as u32,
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
    caption(
        208,
        label("剪贴板记录上限（1–100）", "Clipboard limit (1–100)"),
        24,
        274,
        300,
    );
    add(
        209,
        "EDIT",
        &c.clip_limit.to_string(),
        338,
        270,
        90,
        28,
        WS_BORDER | 8192,
    );
    add(
        210,
        "BUTTON",
        label("清空历史和学习排序", "Clear history and ranking"),
        24,
        344,
        250,
        34,
        0,
    );
    add(
        211,
        "BUTTON",
        label("清空剪贴板记录", "Clear clipboard history"),
        304,
        344,
        250,
        34,
        0,
    );
    add(
        212,
        "BUTTON",
        label("打开程序目录", "Open program folder"),
        24,
        146,
        180,
        34,
        0,
    );
    add(
        213,
        "BUTTON",
        label("打开配置目录", "Open config folder"),
        214,
        146,
        180,
        34,
        0,
    );
    add(
        214,
        "BUTTON",
        label("恢复默认设置", "Reset preferences"),
        404,
        146,
        180,
        34,
        0,
    );
    caption(150, label("隐私与历史", "Privacy and history"), 24, 86, 540);
    caption(
        151,
        label(
            "关闭剪贴板历史会清空内存中的记录。",
            "Turning off clipboard history clears its in-memory entries.",
        ),
        24,
        230,
        560,
    );
    caption(
        152,
        concat!("Wox Rust    ", env!("CARGO_PKG_VERSION")),
        24,
        90,
        560,
    );
    caption(
        153,
        label("配置迁移与备份", "Import and backup"),
        24,
        308,
        560,
    );
    view::fonts(h);
    view::layout(h);
    PLUGIN.list(h);
    repaint_theme(h, c.theme);
    page(h, 40);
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
            SendDlgItemMessageW(h, 20, CB_SETCURSEL, c.english as _, 0);
            check(h, 22, c.pinyin);
            SetDlgItemTextW(h, 11, wide(&c.rows.to_string()).as_ptr());
            SendDlgItemMessageW(h, 12, CB_SETCURSEL, c.mode as _, 0);
            SendDlgItemMessageW(h, 35, CB_SETCURSEL, c.theme as _, 0);
            repaint_theme(h, c.theme);
        }
    }
    Ok(())
}

#[test]
fn layout_bounds() {
    unsafe {
        show(null_mut());
        let h = WINDOW.get();
        let dpi = GetDpiForWindow(h) as i32;
        for (width, height) in [(812, 600), (896, 659), (1120, 810)] {
            SetWindowPos(
                h,
                null_mut(),
                0,
                0,
                width * dpi / 96,
                height * dpi / 96,
                SWP_NOZORDER | SWP_NOMOVE | SWP_NOACTIVATE,
            );
            for (page_no, ids) in PAGES.iter().enumerate() {
                page(h, 40 + page_no);
                let mut previous: Vec<(i32, RECT)> = Vec::new();
                for id in ids
                    .iter()
                    .copied()
                    .chain([40, 48, 61, 62, 63, 66, 65, 64, 1, 2])
                {
                    let mut r = std::mem::zeroed();
                    assert_ne!(GetWindowRect(GetDlgItem(h, id), &mut r), 0);
                    for (other, b) in &previous {
                        assert!(
                            r.left >= b.right
                                || r.right <= b.left
                                || r.top >= b.bottom
                                || r.bottom <= b.top,
                            "page {page_no}: {id} overlaps {other} at {width}x{height}"
                        );
                    }
                    previous.push((id, r));
                }
            }
        }
        DestroyWindow(h);
    }
}
#[test]
fn preferences_roundtrip() {
    unsafe {
        show(null_mut());
        let h = WINDOW.get();
        assert!(!h.is_null());
        cycle_page(h, true);
        assert_eq!(text(h, 61), text(h, 48));
        cycle_page(h, false);
        assert_eq!(text(h, 61), text(h, 40));
        let original = panel::config().0;
        for i in 0..crate::themes::NAMES.len() {
            let id = crate::themes::FIRST as usize + i;
            assert_eq!(SendDlgItemMessageW(h, 35, CB_SETCURSEL, id, 0), id as isize);
            SendMessageW(h, WM_COMMAND, 35 | ((CBN_SELCHANGE as usize) << 16), 0);
            assert_eq!(read(h).unwrap().theme, id as u8);
            assert_eq!(view::selected(), id as u8);
        }
        for (mode, name) in [(1, "general-light"), (2, "general-dark")] {
            SendDlgItemMessageW(h, 35, CB_SETCURSEL, mode, 0);
            SendMessageW(h, WM_COMMAND, 35 | ((CBN_SELCHANGE as usize) << 16), 0);
            assert_eq!(THEME.get().bg, crate::ui::palette(0).bg);
            THEME.set(crate::ui::palette(mode as u8));
            crate::ui::desktop_test::snapshot(h, name);
            if std::env::var_os("WOX_RENDER_TEST").is_some() {
                let ctrl = GetDlgItem(h, 12);
                SendMessageW(ctrl, CB_SHOWDROPDOWN, 1, 0);
                assert_ne!(SendMessageW(ctrl, CB_GETDROPPEDSTATE, 0, 0), 0);
                crate::ui::desktop_test::snapshot(
                    view::popup_list(ctrl),
                    &format!("settings-menu-{mode}"),
                );
                SendMessageW(ctrl, CB_SHOWDROPDOWN, 0, 0);
            }
            if mode == 2 {
                page(h, 44);
                crate::ui::desktop_test::snapshot(h, "settings-dark");
                page(h, 40);
            }
        }
        SendDlgItemMessageW(h, 35, CB_SETCURSEL, original.theme as usize, 0);
        repaint_theme(h, original.theme);
        assert_eq!(read(h).unwrap(), original);
        SendMessageW(h, WM_COMMAND, 167, 0);
        assert_eq!(read(h).unwrap().theme, 7);
        SendMessageW(h, WM_COMMAND, 174, 0);
        assert_eq!(read(h).unwrap(), original);
        SetDlgItemTextW(h, 66, w!("剪贴板"));
        assert_eq!(text(h, 61), text(h, 47));
        SetDlgItemTextW(h, 66, w!(""));
        SetDlgItemTextW(h, 209, w!("101"));
        assert!(read(h).is_err());
        SetDlgItemTextW(h, 209, w!("30"));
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
        assert!(GetDlgItem(h, 60).is_null());
        page(h, 43);
        let list = GetDlgItem(h, 110);
        for i in 0..19 {
            let s = wide(&format!("docs{i} https://example.org/{i}?q={{q}}"));
            SendMessageW(list, LB_ADDSTRING, 0, s.as_ptr() as _);
        }
        crate::ui::desktop_test::snapshot(h, "settings-scroll");
        SendMessageW(list, WM_MOUSEWHEEL, (-120i16 as u16 as usize) << 16, 0);
        assert!(SendMessageW(list, LB_GETTOPINDEX, 0, 0) > 0);
        let mut area = std::mem::zeroed();
        GetClientRect(list, &mut area);
        let mouse = |y: i32| ((y as isize) << 16) + (area.right + 6) as isize;
        SendMessageW(list, LB_SETTOPINDEX, 0, 0);
        SendMessageW(list, WM_LBUTTONDOWN, 1, mouse(8));
        SendMessageW(list, WM_MOUSEMOVE, 1, mouse(area.bottom));
        SendMessageW(list, WM_LBUTTONUP, 0, mouse(area.bottom));
        assert!(SendMessageW(list, LB_GETTOPINDEX, 0, 0) > 10);
        assert_eq!(GetCapture(), null_mut());
        WEB.list(h);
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
        for i in [47, 48, 46, 41, 43, 45, 44, 40, 42] {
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
        SetDlgItemTextW(h, 219, w!("15"));
        assert_eq!(read(h).unwrap().path_font, 15);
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
        assert_eq!(read(h).unwrap().index.folders.len(), 2);
        SetDlgItemTextW(h, 32, w!("9"));
        assert!(read(h).is_err());
        SendMessageW(h, WM_COMMAND, 2, 0);
        assert!(WINDOW.get().is_null());
        assert_eq!(panel::config().0, original);
    }
}
