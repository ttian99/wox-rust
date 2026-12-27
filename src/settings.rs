#![allow(unsafe_op_in_unsafe_fn)]
#[path = "plugin_ui.rs"]
pub(crate) mod plugin_ui;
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
thread_local! {static CLIP_BOUND:Cell<bool>=const{Cell::new(false)};}
pub unsafe fn bind_clip(h: HWND) -> bool {
    let ok = RegisterHotKey(h, 9, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, VK_V as u32) != 0;
    CLIP_BOUND.set(ok);
    ok
}
pub unsafe fn unbind_clip(h: HWND) {
    if CLIP_BOUND.replace(false) {
        UnregisterHotKey(h, 9);
    }
}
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
        10, 11, 12, 20, 21, 22, 70, 71, 72, 73, 190, 191, 192, 193, 194, 195, 196, 197, 198,
    ],
    &[
        24, 25, 26, 27, 28, 29, 74, 200, 201, 202, 203, 204, 205, 206, 207, 271, 272, 273, 274,
        275, 276,
    ],
    &[31, 32, 33, 34, 75, 76, 77, 78, 215, 216, 217, 218, 226, 227],
    &[4, 79, 80, 110, 111, 112, 113, 114, 116, 120, 121, 228, 229],
    &[
        35, 81, 36, 37, 38, 82, 83, 84, 85, 160, 161, 162, 163, 164, 165, 166, 167, 168, 169, 170,
        171, 172, 173, 174, 180, 181, 182, 183, 219, 220, 221, 222, 223, 224, 225,
    ],
    &[86, 87, 88, 89, 90, 91, 92, 93, 94, 95, 96, 97, 230, 231],
    &[
        130, 131, 132, 133, 134, 135, 136, 137, 138, 139, 140, 232, 250, 251, 252, 253,
    ],
    &[
        23, 50, 150, 151, 208, 209, 210, 211, 233, 234, 240, 241, 242, 243, 244, 245, 246, 247,
        248, 249,
    ],
    &[3, 51, 52, 53, 152, 153, 212, 213, 214, 235, 236, 260, 261],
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
    view::clear_match(h);
    if id == 48 {
        diagnostics(h, false);
    }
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
pub(crate) unsafe fn choose(h: HWND, folder: bool) -> Result<Option<String>, String> {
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
        self.filter(h);
        self.reset(h)
    }
    unsafe fn draft(self, h: HWND) -> bool {
        let e = self;
        let key = text(h, e.base + 1);
        let value = text(h, e.base + 2);
        let selected = SendDlgItemMessageW(h, e.base, LB_GETCURSEL, 0, 0);
        if selected < 0 {
            return !key.is_empty() || !value.is_empty();
        }
        let prefix = if e.raw != 129 {
            ""
        } else if checked(h, 137) {
            "+"
        } else {
            "-"
        };
        let expected = format!("{prefix}{key} {value}");
        lines(&text(h, e.raw)).get(e.index(h)) != Some(&expected)
    }
    unsafe fn index(self, h: HWND) -> usize {
        let selected = SendDlgItemMessageW(h, self.base, LB_GETCURSEL, 0, 0);
        if selected < 0 {
            usize::MAX
        } else {
            SendDlgItemMessageW(h, self.base, LB_GETITEMDATA, selected as _, 0) as usize
        }
    }
    unsafe fn filter(self, h: HWND) {
        let filter = match self.base {
            110 => text(h, 229),
            90 => text(h, 231),
            _ => String::new(),
        }
        .trim()
        .to_lowercase();
        let current = self.index(h);
        let keep = current != usize::MAX && self.draft(h);
        SendDlgItemMessageW(h, self.base, LB_RESETCONTENT, 0, 0);
        for (n, line) in lines(&text(h, self.raw)).iter().enumerate() {
            if !(keep && n == current || line.to_lowercase().contains(&filter)) {
                continue;
            }
            let row = SendDlgItemMessageW(h, self.base, LB_ADDSTRING, 0, wide(line).as_ptr() as _);
            if row >= 0 {
                SendDlgItemMessageW(h, self.base, LB_SETITEMDATA, row as _, n as _);
                if n == current {
                    SendDlgItemMessageW(h, self.base, LB_SETCURSEL, row as _, 0);
                }
            }
        }
        if current != usize::MAX && self.index(h) == usize::MAX {
            self.reset(h);
        }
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
        let index = self.index(h);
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
                    if self.raw == 129 && path.to_ascii_lowercase().ends_with(".zip") {
                        let job = std::thread::Builder::new()
                            .spawn(move || {
                                crate::plugins::package::install(
                                    std::path::Path::new(&path),
                                    &crate::worker::home().join("plugins"),
                                )
                            })
                            .map_err(|e| e.to_string())?;
                        INSTALL.replace(Some(job));
                        SetDlgItemTextW(h, 232, w!("正在安装 / Installing…"));
                        EnableWindow(h, 0);
                        return Ok(());
                    }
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
thread_local! {
    static SYNONYMS:std::cell::RefCell<std::collections::BTreeMap<String,Vec<String>>>=const{std::cell::RefCell::new(std::collections::BTreeMap::new())};
}
type Dictionary = std::collections::BTreeMap<String, Vec<String>>;
fn dictionary_text(dict: &Dictionary) -> String {
    dict.iter()
        .map(|(word, apps)| format!("{word} = {}", apps.join(" | ")))
        .collect::<Vec<_>>()
        .join("\r\n")
}
fn dictionary(raw: &str) -> Result<Dictionary, String> {
    let mut dict = Dictionary::new();
    for (n, line) in raw.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let error = || {
            format!(
                "同义词第 {} 行格式错误或重复 / Invalid or duplicate synonym #{}",
                n + 1,
                n + 1
            )
        };
        let (word, names) = line.split_once('=').ok_or_else(error)?;
        let word = word.trim().to_lowercase();
        let mut apps = Vec::new();
        if !names.trim().is_empty() {
            for name in names.split('|').map(str::trim) {
                if name.is_empty() || name.chars().any(char::is_control) {
                    return Err(error());
                }
                apps.push(name.to_owned());
            }
        }
        if word.is_empty()
            || word.chars().any(char::is_control)
            || dict.insert(word, apps).is_some()
        {
            return Err(error());
        }
    }
    Ok(dict)
}
unsafe fn read_dictionary(h: HWND) -> Result<Dictionary, String> {
    let raw = text(h, 276);
    SYNONYMS.with_borrow(|saved| {
        let original = dictionary_text(saved);
        if raw == original {
            return Ok(saved.clone());
        }
        if dictionary(&original).as_ref() != Ok(saved) {
            return Err(
                "原词典包含特殊字符，请在配置文件中编辑 / Edit special entries in settings.json"
                    .into(),
            );
        }
        dictionary(&raw)
    })
}
unsafe fn populate(h: HWND, c: &Config) {
    SetDlgItemTextW(h, 276, wide(&dictionary_text(&c.search.synonyms)).as_ptr());
    SYNONYMS.replace(c.search.synonyms.clone());
    for (id, value) in [
        (10, c.hotkey.clone()),
        (11, c.rows.to_string()),
        (30, config::render(c)),
        (31, c.index.folders.join("\r\n")),
        (32, c.index.depth.to_string()),
        (33, c.index.exclude.join("\r\n")),
        (36, c.width.to_string()),
        (37, c.font.to_string()),
        (220, c.colors.clone()),
        (221, c.radius.to_string()),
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
        (271, c.search.retroflex),
        (272, c.search.nasal),
        (273, !c.search.disable_synonyms),
        (274, c.search.explain),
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
        (198, c.home_mode),
    ] {
        SendDlgItemMessageW(h, id, CB_SETCURSEL, n as _, 0);
    }
    repaint_theme(h, c.theme);
}
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct ThemeFile {
    version: u8,
    theme: u8,
    colors: String,
    width: i32,
    font: i32,
    path_font: i32,
    opacity: u8,
    radius: i32,
}
impl ThemeFile {
    fn validate(&self) -> Result<(), String> {
        if self.version != 1 {
            return Err("Unsupported theme version".into());
        }
        Config {
            theme: self.theme,
            colors: self.colors.clone(),
            width: self.width,
            font: self.font,
            path_font: self.path_font,
            opacity: self.opacity,
            radius: self.radius,
            ..Default::default()
        }
        .validate()
    }
}
type DirectoryCheck = (String, std::sync::mpsc::Receiver<Vec<usize>>);
thread_local! {static CHECK:std::cell::RefCell<Option<DirectoryCheck>>=const{std::cell::RefCell::new(None)};}
unsafe fn check_dirs(h: HWND) {
    if CHECK.with_borrow(Option::is_some) {
        return;
    }
    let raw = text(h, 31);
    let input = raw.clone();
    let (tx, rx) = std::sync::mpsc::channel();
    CHECK.replace(Some((raw, rx)));
    SetDlgItemTextW(h, 227, w!("检查中… / Checking…"));
    std::thread::spawn(move || {
        let invalid = input
            .lines()
            .enumerate()
            .filter_map(|(i, s)| {
                let path = std::path::Path::new(s.trim());
                (!s.trim().is_empty() && (!path.is_absolute() || path.read_dir().is_err()))
                    .then_some(i + 1)
            })
            .collect();
        let _ = tx.send(invalid);
    });
}
thread_local! { static APPLY_PENDING:Cell<bool>=const{Cell::new(false)}; }
unsafe fn update_action(h: HWND) -> Result<(), String> {
    use crate::update::{self, State};
    match update::state() {
        State::Ready(info, file) => {
            if dirty(h) {
                return Err("请先保存设置 / Save settings first".into());
            }
            let prompt = format!(
                "退出并安装 v{} ({})？\nZIP 将备份并替换程序文件，MSI 将打开安装向导。请先备份个人数据。\nExit and install the verified update?",
                info.version,
                update::kind().to_uppercase()
            );
            if MessageBoxW(
                h,
                wide(&prompt).as_ptr(),
                w!("Wox Rust"),
                MB_YESNO | MB_DEFBUTTON2,
            ) == IDYES
            {
                EnableWindow(h, 0);
                APPLY_PENDING.set(true);
                update::apply(info, file);
            }
        }
        State::Available(info) => {
            let msg = format!(
                "Wox Rust v{} · {} · {:.2} MiB\n\n{}\n\n是 / Yes — 下载并验证 / Download\n否 / No — 跳过此版本 / Skip\n取消 / Cancel — 稍后决定 / Later",
                info.version,
                update::kind().to_uppercase(),
                info.size as f64 / 1048576.,
                info.notes
            );
            match MessageBoxW(
                h,
                wide(&msg).as_ptr(),
                w!("版本更新 / Release notes"),
                MB_YESNOCANCEL | MB_DEFBUTTON3,
            ) {
                IDYES => update::download(info),
                IDNO => update::skip(&info.version)?,
                _ => (),
            }
        }
        _ => update::check(None),
    }
    diagnostics(h, false);
    Ok(())
}
unsafe fn diagnostics(h: HWND, details: bool) {
    let en = panel::appearance(|c| c.english);
    let state = panel::source_status(en);

    let status = |ok| match (ok, en) {
        (true, true) => "OK",
        (true, false) => "正常",
        (false, true) => "Unavailable",
        (false, false) => "不可用",
    };
    let basic = format!(
        "Windows {}  ·  {} DPI  ·  MIT\r\n{state}",
        std::env::consts::ARCH,
        GetDpiForWindow(h)
    );
    use crate::update::State;
    let update = crate::update::state();
    let action = if matches!(update, State::Ready(..)) {
        "安装 / Install"
    } else if matches!(update, State::Available(_)) {
        "更新详情 / Details"
    } else if en {
        "Check updates"
    } else {
        "检查更新"
    };
    if text(h, 260) != action {
        SetDlgItemTextW(h, 260, wide(action).as_ptr());
    }
    EnableWindow(
        GetDlgItem(h, 260),
        (!matches!(update, State::Checking | State::Downloading(_))) as i32,
    );
    let display = match update {
        State::Idle => basic.clone(),
        State::Preparing | State::Exit => "安装前复核 / Verifying…".into(),
        State::Downloading(n) => format!("下载并验证 / Download & verify   {n}%"),
        State::Ready(info, _) => format!("v{} 已验证 / Verified", info.version),
        State::Checking => "正在检查 GitHub Releases… / Checking…".into(),
        State::Current => "已是最新版本 / Up to date".into(),
        State::Available(info) => format!("发现新版本 / Available  v{}", info.version),
        State::Error(msg) => msg,
    };
    if text(h, 235) != display {
        SetDlgItemTextW(h, 235, wide(&display).as_ptr());
    }
    if details {
        let sdk =
            std::env::current_exe().is_ok_and(|p| p.with_file_name("Everything64.dll").is_file());
        let log = std::fs::metadata(crate::worker::home().join("crash.log")).map_or(0, |m| m.len());
        let info = format!(
            "Wox Rust v{}\r\n{basic}\r\nHotkey: {}\r\nEverything64.dll: {}\r\ncrash.log: {log} bytes\r\nConfig schema: {}",
            env!("CARGO_PKG_VERSION"),
            status(bound()),
            status(sdk),
            panel::appearance(|cfg| cfg.version)
        );
        MessageBoxW(h, wide(&info).as_ptr(), w!("诊断 / Diagnostics"), MB_OK);
    }
}
type InstallJob = std::thread::JoinHandle<Result<(String, String), &'static str>>;
thread_local! {
    static INSTALL:std::cell::RefCell<Option<InstallJob>>=const{std::cell::RefCell::new(None)};
    static PLUGIN_VERSION:std::cell::RefCell<Option<(String,String)>>=const{std::cell::RefCell::new(None)};
}
unsafe fn poll_install(h: HWND) -> bool {
    let Some(job) = INSTALL.take() else {
        return false;
    };
    if !job.is_finished() {
        INSTALL.replace(Some(job));
        return true;
    }
    EnableWindow(h, 1);
    match job.join().unwrap_or(Err("安装异常 / Install failed")) {
        Ok((id, file)) => {
            PLUGIN.reset(h);
            let current = lines(&text(h, 129));
            if let Some(index) = current.iter().position(|line| {
                line.split_once(' ').is_some_and(|(key, _)| {
                    key.trim_start_matches(['+', '-']).eq_ignore_ascii_case(&id)
                })
            }) {
                let root = crate::worker::home().join("plugins");
                let old = std::path::Path::new(current[index].split_once(' ').unwrap().1);
                let new = std::path::Path::new(&file);
                if crate::plugins::package::upgrade(&root, old, new) == Ok(true) {
                    let prompt = format!(
                        "将旧配置复制给新版本？配置可能包含敏感信息，旧文件将保留。\n{}\n→ {}\nCopy config to the new version?",
                        old.display(),
                        new.display()
                    );
                    if MessageBoxW(
                        h,
                        wide(&prompt).as_ptr(),
                        w!("升级 / Upgrade"),
                        MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
                    ) == IDYES
                    {
                        if let Err(e) = crate::plugins::package::migrate(&root, old, new) {
                            MessageBoxW(
                                h,
                                wide(e).as_ptr(),
                                w!("迁移失败 / Migration failed"),
                                MB_ICONWARNING,
                            );
                        }
                    }
                }
                SendDlgItemMessageW(h, 130, LB_SETCURSEL, index, 0);
            }
            SetDlgItemTextW(h, 131, wide(&id).as_ptr());
            SetDlgItemTextW(h, 132, wide(&file).as_ptr());
            SetFocus(GetDlgItem(h, 137));
        }
        Err(msg) => {
            MessageBoxW(h, wide(msg).as_ptr(), w!("ZIP"), MB_ICONWARNING);
        }
    }
    false
}
unsafe fn plugin_status(h: HWND) {
    let path = text(h, 132);
    let msg = if path.is_empty() {
        "选择插件查看版本与上次运行结果 / Select a plugin".into()
    } else if crate::plugins::parse(&format!("-probe {path}")).is_err()
        || !std::path::Path::new(&path).is_file()
    {
        "插件文件不存在或路径无效 / Missing or invalid file".into()
    } else {
        let version = PLUGIN_VERSION.with_borrow_mut(|entry| {
            if let Some((last, version)) = entry.as_ref() {
                if last == &path {
                    return version.clone();
                }
            }
            let file = std::path::Path::new(&path);
            let version = if crate::plugins::package::managed(file) {
                crate::plugins::package::manifest(file)
                    .map(|m| format!("{} · {}", m.version, m.permissions.join(", ")))
                    .unwrap_or_else(String::from)
            } else {
                crate::plugins::version(&path).unwrap_or_else(|| "—".into())
            };
            *entry = Some((path.clone(), version.clone()));
            version
        });
        format!(
            "{}  ·  Version {version}\r\n{}",
            if checked(h, 137) {
                "已启用 / Enabled"
            } else {
                "已停用 / Disabled"
            },
            crate::plugins::status(&path)
        )
    };
    if text(h, 232) != msg {
        SetDlgItemTextW(h, 232, wide(&msg).as_ptr());
    }
}
unsafe fn checked_dirs(h: HWND) {
    let result = CHECK.with_borrow(|c| {
        c.as_ref()
            .and_then(|(s, rx)| rx.try_recv().ok().map(|v| (s.clone(), v)))
    });
    if let Some((input, bad)) = result {
        CHECK.replace(None);
        let status = if input != text(h, 31) {
            String::new()
        } else if lines(&input).is_empty() {
            "未配置目录 / No paths".into()
        } else if bad.is_empty() {
            "所有目录均可读取 / All paths readable".into()
        } else {
            format!("不可读或非绝对路径 / Invalid rows: {bad:?}")
        };
        SetDlgItemTextW(h, 227, wide(&status).as_ptr());
    }
}
unsafe fn theme_file(h: HWND, export: bool) -> Result<(), String> {
    let Some(file) = choose(h, export)? else {
        return Ok(());
    };
    let path = std::path::PathBuf::from(file);
    if export {
        let file = ThemeFile {
            version: 1,
            theme: view::selected(),
            colors: text(h, 220),
            width: text(h, 36).parse().unwrap_or_default(),
            font: text(h, 37).parse().unwrap_or_default(),
            path_font: text(h, 219).parse().unwrap_or_default(),
            opacity: text(h, 38).parse().unwrap_or_default(),
            radius: text(h, 221).parse().unwrap_or(-1),
        };
        file.validate()?;
        let path = path.join(format!(
            "Wox-{:?}.theme.json",
            windows::core::GUID::new().map_err(|e| e.to_string())?
        ));
        use std::io::Write;
        std::fs::File::create_new(&path)
            .and_then(|mut f| f.write_all(serde_json::to_string_pretty(&file)?.as_bytes()))
            .map_err(|e| e.to_string())?;
        MessageBoxW(
            h,
            wide(&path.to_string_lossy()).as_ptr(),
            w!("已导出 / Exported"),
            MB_OK,
        );
    } else {
        use std::io::Read;
        let mut data = Vec::new();
        std::fs::File::open(path)
            .and_then(|f| f.take(16385).read_to_end(&mut data))
            .map_err(|e| e.to_string())?;
        if data.len() > 16384 {
            return Err("Theme exceeds 16 KiB".into());
        }
        let file: ThemeFile = serde_json::from_slice(&data).map_err(|e| e.to_string())?;
        file.validate()?;
        for (id, n) in [
            (36, file.width),
            (37, file.font),
            (38, file.opacity as i32),
            (219, file.path_font),
            (221, file.radius),
        ] {
            SetDlgItemTextW(h, id, wide(&n.to_string()).as_ptr());
        }
        SetDlgItemTextW(h, 220, wide(&file.colors).as_ptr());
        SendDlgItemMessageW(h, 35, CB_SETCURSEL, file.theme as _, 0);
        repaint_theme(h, file.theme);
    }
    Ok(())
}
unsafe fn transfer(h: HWND, id: usize) -> Result<(), String> {
    use std::path::PathBuf;
    if id == 51 {
        ALIAS.flush(h)?;
        WEB.flush(h)?;
        PLUGIN.flush(h)?;
        let mut c = read(h)?;
        c.plugins.clear();
        c.plugin_hashes.clear();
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
        colors: text(h, 220).trim().to_owned(),
        radius: text(h, 221).parse().unwrap_or(-1),
        theme: SendDlgItemMessageW(h, 35, CB_GETCURSEL, 0, 0) as u8,
        index: crate::catalog::Rules {
            folders: lines(&text(h, 31)),
            depth: text(h, 32).trim().parse().unwrap_or(255),
            exclude: lines(&text(h, 33)),
        },
        hotkey: text(h, 10),
        home_mode: SendDlgItemMessageW(h, 198, CB_GETCURSEL, 0, 0) as u8,
        rows: text(h, 11).trim().parse().unwrap_or(0),
        mode: SendDlgItemMessageW(h, 12, CB_GETCURSEL, 0, 0) as u8,
        english: SendDlgItemMessageW(h, 20, CB_GETCURSEL, 0, 0) == 1,
        show_on_start: checked(h, 190),
        hide_on_blur: checked(h, 191),
        footer: checked(h, 192),
        placement: SendDlgItemMessageW(h, 193, CB_GETCURSEL, 0, 0) as u8,
        clip_exclude: text(h, 244).trim().into(),
        clip_minutes: text(h, 242).trim().parse().unwrap_or(u32::MAX),
        clip_limit: text(h, 209).parse().unwrap_or_default(),
        startup: checked(h, 21),
        pinyin: checked(h, 22),
        search: crate::search::Options {
            retroflex: checked(h, 271),
            nasal: checked(h, 272),
            disable_synonyms: !checked(h, 273),
            explain: checked(h, 274),
            synonyms: read_dictionary(h)?,
        },
        files: checked(h, 24),
        programs: checked(h, 25),
        web: checked(h, 26),
        shell: checked(h, 27),
        calculator: checked(h, 28),
        links: checked(h, 29),
        clips: checked(h, 50),
        clip_files: checked(h, 249) && checked(h, 50),
        clip_images: checked(h, 246) && checked(h, 50),
        image_mb: text(h, 248).parse().unwrap_or_default(),
        clip_key: checked(h, 240),
        clip_store: checked(h, 245) && checked(h, 50),
        check_updates: checked(h, 261),
        plugins: text(h, 129),
        plugin_hashes: panel::appearance(|c| c.plugin_hashes.clone()),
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
    let mut c = read(h)?;
    c.plugin_hashes.clear();
    let owner = GetWindow(h, GW_OWNER);
    let old = panel::config().0;
    let previous = crate::plugins::parse(&old.plugins)?;
    for (id, (on, path)) in crate::plugins::parse(&c.plugins)? {
        if !on {
            continue;
        }
        let file = std::path::Path::new(path);
        let verified = crate::plugins::package::fingerprint(file)?;
        c.plugin_hashes.insert(path.into(), verified.digest.clone());
        let previous_hash = old.plugin_hashes.get(path);
        if previous.get(&id) == Some(&(true, path)) && previous_hash == Some(&verified.digest) {
            continue;
        }
        let warning = if previous_hash.is_some_and(|s| s != &verified.digest) {
            "文件已变更 / Files changed!"
        } else {
            "确认来源 / Verify source"
        };
        let digest = &verified.digest[verified.digest.len() - 64..];
        let info = if crate::plugins::package::managed(file) {
            let m = crate::plugins::package::manifest(file)?;
            format!(
                "{} v{} · {}\n声明权限 / Declared: {:?}",
                m.id, m.version, m.entry, m.permissions
            )
        } else {
            "旧版 EXE，未声明权限 / Legacy EXE".into()
        };
        let prompt = format!(
            "{warning}\n{id}\n{info}\n{path}\nEXE SHA-256: {digest}\n\n权限声明不限制实际访问。插件能以你的身份读取文件、联网和启动程序。仅启用可信来源，继续吗？\nNo sandbox. The plugin runs with your full user privileges. Enable?"
        );
        if MessageBoxW(
            h,
            wide(&prompt).as_ptr(),
            w!("插件风险 / Plugin risk"),
            MB_ICONWARNING | MB_YESNO | MB_DEFBUTTON2,
        ) != IDYES
        {
            return Err("已取消启用 / Cancelled".into());
        }
    }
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
    let want_key = c.clips && c.clip_key;
    let register_key = want_key && !CLIP_BOUND.get();
    let result = (|| {
        if register_key && !bind_clip(owner) {
            return Err("Ctrl+Alt+V 已占用 / Shortcut unavailable".into());
        }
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
        if old.clip_store
            && !c.clip_store
            && crate::clips::History::default()
                .store(&crate::worker::home())
                .is_err()
        {
            if c.startup != old.startup {
                let _ = config::autostart(old.startup);
            }
            old.save(&crate::worker::home())?;
            return Err("无法删除加密剪贴板 / Cannot remove clipboard file".into());
        }
        Ok(())
    })();
    if result.is_err() {
        if register_key {
            unbind_clip(owner);
        }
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
    if !want_key {
        unbind_clip(owner);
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
unsafe fn dirty(h: HWND) -> bool {
    let (saved, logging) = panel::config();
    if read(h).as_ref() != Ok(&saved) || checked(h, 23) != logging {
        return true;
    }
    [ALIAS, WEB, PLUGIN].iter().any(|e| e.draft(h))
}
unsafe fn close_settings(h: HWND) {
    if !dirty(h)
        || MessageBoxW(
            h,
            w!("放弃尚未保存的设置？\nDiscard unsaved changes?"),
            w!("Wox Rust"),
            MB_YESNO | MB_DEFBUTTON2 | MB_ICONWARNING,
        ) == IDYES
    {
        DestroyWindow(h);
    }
}
unsafe extern "system" fn proc(h: HWND, m: u32, a: usize, b: isize) -> isize {
    match m {
        WM_CLOSE => {
            close_settings(h);
            0
        }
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
                x: 420 * d / 96,
                y: 300 * d / 96,
            };
            0
        }
        WM_VSCROLL | WM_HSCROLL if b == 0 => {
            view::scroll_page(h, if m == WM_VSCROLL { SB_VERT } else { SB_HORZ }, a);
            0
        }
        WM_MOUSEWHEEL => {
            view::scroll_page(h, SB_VERT, usize::from(((a >> 16) as i16) < 0));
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
        WM_MEASUREITEM if matches!(a, 12 | 20 | 35 | 193 | 198 | 90 | 110 | 130) => {
            let item = &mut *(b as *mut windows_sys::Win32::UI::Controls::MEASUREITEMSTRUCT);
            item.itemHeight = 32 * GetDpiForWindow(h) / 96;
            1
        }
        WM_DRAWITEM if matches!(a, 12 | 20 | 35 | 193 | 198) => {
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
                } else if matches!(a, 94 | 114 | 134 | 210 | 211 | 233) && !down {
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
            match crate::update::state() {
                crate::update::State::Exit => {
                    let owner = GetWindow(h, GW_OWNER);
                    DestroyWindow(h);
                    DestroyWindow(owner);
                    return 0;
                }
                crate::update::State::Preparing => return 0,
                crate::update::State::Error(_) if APPLY_PENDING.replace(false) => {
                    EnableWindow(h, 1);
                }
                _ => (),
            }
            if poll_install(h) {
                return 0;
            }
            checked_dirs(h);
            if GetWindowLongPtrW(GetDlgItem(h, 48), GWLP_USERDATA) != 0 {
                diagnostics(h, false);
            }
            if GetWindowLongPtrW(GetDlgItem(h, 46), GWLP_USERDATA) != 0 {
                plugin_status(h);
            }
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
                12 | 20 | 35 | 193 | 198
                    if matches!((a >> 16) as u32, CBN_DROPDOWN | CBN_CLOSEUP) =>
                {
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
                        SetDlgItemTextW(h, 220, w!(""));
                        SetDlgItemTextW(h, 221, w!("8"));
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
                220 | 221 if a >> 16 == EN_CHANGE as usize => {
                    let ctrl = GetDlgItem(h, 173);
                    if !ctrl.is_null() {
                        InvalidateRect(ctrl, null(), 1);
                    }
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
                253 => plugin_ui::uninstall(h),
                251 => plugin_ui::logs(h),
                250 => plugin_ui::config(h),
                252 => open_folder(
                    std::path::Path::new(&text(h, 132))
                        .parent()
                        .map(|p| p.to_owned()),
                ),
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
                210 | 211 | 233 => {
                    let prompt = if a == 233 {
                        w!(
                            "清除使用次数与查询偏好？历史、收藏和置顶保留。\nClear learned ranking only?"
                        )
                    } else if a == 210 {
                        w!(
                            "清空搜索和启动历史？学习排序仍保留查询偏好。\nClear search and launch history? Learned query preferences will remain."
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
                        panel::clear_history(a == 211, a == 233);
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
                229 | 231 if a >> 16 == EN_CHANGE as usize => {
                    let editor = if a & 65535 == 229 { WEB } else { ALIAS };
                    editor.filter(h);
                    Ok(())
                }
                260 => update_action(h),
                236 => {
                    diagnostics(h, true);
                    Ok(())
                }
                226 => {
                    check_dirs(h);
                    Ok(())
                }
                31 if a >> 16 == EN_CHANGE as usize => {
                    SetDlgItemTextW(h, 227, w!(""));
                    Ok(())
                }
                224 | 225 => theme_file(h, a == 225),
                34 => browse(h),
                51..=53 => transfer(h, a & 65535),
                1 => save(h),
                3 => import(h, false),
                4 => import(h, true),
                2 => {
                    close_settings(h);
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
            CHECK.replace(None);
            INSTALL.replace(None);
            PLUGIN_VERSION.replace(None);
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
    if msg.message == WM_KEYDOWN && msg.wParam == VK_F3 as usize && IsChild(h, msg.hwnd) != 0 {
        view::search(h, true);
        return true;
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
                view::reveal(h, GetDlgItem(h, 66));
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
    let handled = IsDialogMessageW(h, msg) != 0;
    if handled
        && msg.message == WM_KEYDOWN
        && msg.wParam == VK_TAB as usize
        && IsChild(h, GetFocus()) != 0
    {
        view::reveal(h, GetFocus());
    }
    handled
}
pub unsafe fn show(owner: HWND) {
    if crate::safe_mode() {
        MessageBoxW(
            owner,
            w!("安全模式下设置只读，请正常重启后修改。 / Restart normally to edit settings."),
            w!("Wox Rust"),
            MB_OK,
        );
        return;
    }
    if !WINDOW.get().is_null() {
        SetForegroundWindow(WINDOW.get());
        return;
    }
    ShowWindow(owner, SW_HIDE);
    let (c, logging) = panel::config();
    SYNONYMS.replace(c.search.synonyms.clone());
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
        bottom: px(606),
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
            198,
            312,
            354,
            vec![
                label("首页 · 常用与收藏", "Home · Recent + favorites"),
                label("首页 · 极简", "Home · Minimal"),
                label("首页 · 自定义收藏", "Home · Favorites only"),
            ],
            c.home_mode as usize,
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
            3 => (24, 116, 572),
            _ => (
                24 + ((i as i32 - 4) % 2) * 288,
                112 + (i as i32 - 4) / 2 * 64,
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
        caption(200 + i, hint, 24 + i % 2 * 288, 140 + i / 2 * 64, 270);
    }
    for (id, x, y, title, on) in [
        (
            271,
            24,
            300,
            label("模糊拼音 · 平翘舌", "Pinyin: z/zh, c/ch, s/sh"),
            c.search.retroflex,
        ),
        (
            272,
            312,
            300,
            label("模糊拼音 · 前后鼻音", "Pinyin: n/ng"),
            c.search.nasal,
        ),
        (
            273,
            24,
            332,
            label("程序同义词", "App synonyms"),
            !c.search.disable_synonyms,
        ),
        (
            274,
            312,
            332,
            label("显示匹配原因", "Show match reasons"),
            c.search.explain,
        ),
    ] {
        add(id, "BUTTON", title, x, y, 266, 28, 3);
        check(h, id, on);
    }
    caption(206, &panel::source_status(en), 24, 364, 568);
    add(
        207,
        "BUTTON",
        label("重建索引", "Rebuild index"),
        24,
        436,
        150,
        34,
        0,
    );
    caption(
        275,
        label(
            "同义词 · 每行一组，例如  开发 = Code | Rider",
            "One synonym per line, e.g. dev = Code | Rider",
        ),
        24,
        396,
        568,
    );
    let editor = add(
        276,
        "EDIT",
        &dictionary_text(&c.search.synonyms),
        186,
        428,
        410,
        68,
        WS_BORDER | WS_VSCROLL | 4 | 64 | 4096,
    );
    SendMessageW(editor, 0x00c5, 600000, 0);
    SetTimer(h, 1, 400, None);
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
    for (id, title) in [
        (228, label("筛选模板", "Filter templates")),
        (230, label("筛选命令", "Filter commands")),
    ] {
        caption(id, title, 24, 401, 146);
        add(id + 1, "EDIT", "", 174, 397, 422, 32, WS_BORDER | 128);
    }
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
    add(
        226,
        "BUTTON",
        label("检查目录", "Check paths"),
        350,
        410,
        150,
        30,
        0,
    );
    caption(227, "", 24, 454, 572);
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
    caption(
        222,
        label(
            "背景 / 文字 / 强调色（#RRGGBB，空格分隔）",
            "Background / text / accent (#RRGGBB × 3)",
        ),
        24,
        454,
        340,
    );
    caption(223, label("圆角 0–16", "Radius 0–16"), 370, 454, 90);
    add(220, "EDIT", &c.colors, 24, 480, 330, 30, WS_BORDER | 128);
    add(
        221,
        "EDIT",
        &c.radius.to_string(),
        370,
        480,
        70,
        30,
        WS_BORDER | 8192,
    );
    add(224, "BUTTON", label("导入", "Load"), 450, 480, 70, 30, 0);
    add(225, "BUTTON", label("导出", "Export"), 526, 480, 70, 30, 0);
    let raw = add(39, "EDIT", &c.aliases, 0, 0, 0, 0, multi);
    ShowWindow(raw, SW_HIDE);
    caption(
        86,
        label(
            "输入 @别名 使用。短语目标以“= ”开头，回车复制",
            "Use @alias. Start a target with “= ” to copy a phrase.",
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
        label(
            "路径、网址、> 命令或 = 短语",
            "Path, URL, > command or = phrase",
        ),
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
        label("剪贴板历史", "Clipboard history"),
        24,
        186,
        270,
        32,
        3,
    );
    check(h, 50, c.clips);
    add(
        240,
        "BUTTON",
        label("快捷键 Ctrl+Alt+V", "Ctrl+Alt+V shortcut"),
        310,
        186,
        275,
        32,
        3,
    );
    check(h, 240, c.clip_key);
    add(
        245,
        "BUTTON",
        label(
            "本地加密保存 (DPAPI，关闭即删除)",
            "Save encrypted on disk (DPAPI; off deletes data)",
        ),
        24,
        352,
        572,
        32,
        3,
    );
    check(h, 245, c.clip_store);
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
            "选择 EXE、plugin.json 或 ZIP。仅启用可信插件，无沙箱",
            "EXE, plugin.json or ZIP. Trusted sources only. No sandbox.",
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
    caption(140, label("EXE / 清单", "EXE / JSON"), 166, 238, 430);
    add(131, "EDIT", "", 24, 264, 130, 30, WS_BORDER | 128);
    add(132, "EDIT", "", 166, 264, 430, 30, WS_BORDER | 128);
    add(
        135,
        "BUTTON",
        label("文件 / ZIP", "File / ZIP"),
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
    for (id, x, name) in [
        (250, 24, label("插件配置", "Config")),
        (251, 170, label("运行日志", "Logs")),
        (252, 316, label("打开目录", "Folder")),
        (253, 462, label("卸载清理", "Uninstall")),
    ] {
        add(id, "BUTTON", name, x, 402, 134, 32, 0);
    }
    add(134, "BUTTON", label("移除", "Remove"), 492, 310, 104, 32, 0);
    caption(208, label("上限 (1–100)", "Limit (1–100)"), 24, 274, 135);
    add(
        209,
        "EDIT",
        &c.clip_limit.to_string(),
        165,
        270,
        90,
        28,
        WS_BORDER | 8192,
    );
    caption(
        243,
        label("排除程序 (分号分隔)", "Exclude EXEs (;)"),
        24,
        316,
        209,
    );
    add(
        244,
        "EDIT",
        &c.clip_exclude,
        238,
        312,
        358,
        28,
        WS_BORDER | 128,
    );
    caption(
        241,
        label("过期分钟 (0 关闭)", "Expiry min (0 off)"),
        289,
        274,
        190,
    );
    add(
        242,
        "EDIT",
        &c.clip_minutes.to_string(),
        490,
        270,
        106,
        28,
        WS_BORDER | 8192,
    );
    add(
        210,
        "BUTTON",
        label("清空历史", "Clear history"),
        24,
        396,
        250,
        34,
        0,
    );
    add(
        211,
        "BUTTON",
        label("清空剪贴板记录", "Clear clipboard history"),
        304,
        396,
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
    add(
        232,
        "STATIC",
        label(
            "选择插件查看版本与上次运行结果",
            "Select a plugin for version and last result",
        ),
        24,
        350,
        572,
        48,
        0,
    );
    add(
        233,
        "BUTTON",
        label("清除学习排序", "Reset ranking"),
        24,
        442,
        250,
        34,
        0,
    );
    add(
        234,
        "STATIC",
        label(
            "仅清除查询偏好和使用次数。",
            "Removes choices and usage counts only.",
        ),
        304,
        442,
        262,
        52,
        0,
    );
    add(235, "STATIC", "", 24, 202, 572, 54, 0);
    add(
        261,
        "BUTTON",
        label("启动时检查更新", "Check on launch"),
        382,
        262,
        202,
        32,
        3,
    );
    check(h, 261, c.check_updates);
    add(
        260,
        "BUTTON",
        label("检查更新", "Check updates"),
        216,
        262,
        156,
        32,
        0,
    );
    add(
        236,
        "BUTTON",
        label("查看诊断信息", "Diagnostics"),
        24,
        262,
        180,
        32,
        0,
    );
    caption(150, label("隐私与历史", "Privacy and history"), 24, 86, 540);
    caption(
        151,
        label(
            "关闭历史删除全部记录，置顶不过期",
            "Off clears history. Pins do not expire.",
        ),
        24,
        150,
        570,
    );
    add(
        246,
        "BUTTON",
        label("图片 (仅内存)", "Images (RAM)"),
        24,
        226,
        160,
        30,
        3,
    );
    check(h, 246, c.clip_images);
    add(
        249,
        "BUTTON",
        label("文件 (仅内存)", "Files (RAM)"),
        190,
        226,
        168,
        30,
        3,
    );
    check(h, 249, c.clip_files);
    caption(247, label("图片上限 MB", "Image MB"), 366, 230, 135);
    add(
        248,
        "EDIT",
        &c.image_mb.to_string(),
        505,
        226,
        90,
        28,
        WS_BORDER | 8192,
    );
    caption(
        152,
        &format!(
            "Wox Rust    v{}   ·   Windows x64   ·   {}",
            crate::update::CURRENT,
            crate::update::kind().to_uppercase()
        ),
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
fn plugin_details() {
    let path = std::env::current_exe()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    crate::plugins::report(&path, "test failure");
    assert_eq!(crate::plugins::status(&path), "test failure");
    let system = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap())
        .join("System32")
        .join("cmd.exe");
    assert!(crate::plugins::version(&system.to_string_lossy()).is_some());
}
#[test]
fn theme_only_transfer() {
    let data = ThemeFile {
        version: 1,
        theme: 1,
        colors: "#122333 #FFFFFF #ABDDEF".into(),
        font: 17,
        path_font: 12,
        width: 800,
        radius: 9,
        opacity: 80,
    };
    let mut json = serde_json::to_value(data).unwrap();
    let parsed: ThemeFile = serde_json::from_value(json.clone()).unwrap();
    parsed.validate().unwrap();
    json["radius"] = 17.into();
    assert!(
        serde_json::from_value::<ThemeFile>(json.clone())
            .unwrap()
            .validate()
            .is_err()
    );
    json["plugins"] = "unsafe".into();
    assert!(serde_json::from_value::<ThemeFile>(json).is_err());
    assert!(crate::themes::parse("#222222 #333333 #FFFFFF").is_err());
    assert!(crate::themes::parse("#000000 #FFFFFF 🧩").is_err());
    let c = crate::themes::preview(crate::ui::LIGHT, "#123456 #FFFFFF #FFDDEE", 100, 0);
    assert_eq!(c.bg, 0x563412);
}
#[test]
fn filtered_editor_and_small_screen() {
    unsafe {
        show(null_mut());
        let h = WINDOW.get();
        assert!(!dirty(h));
        assert!(!checked(h, 261));
        check(h, 261, true);
        assert!(read(h).unwrap().check_updates);
        check(h, 261, false);
        page(h, 43);
        SetDlgItemTextW(h, 229, w!("WIKI"));
        assert_eq!(SendDlgItemMessageW(h, 110, LB_GETCOUNT, 0, 0), 1);
        SendDlgItemMessageW(h, 110, LB_SETCURSEL, 0, 0);
        WEB.edit(h, 0).unwrap();
        assert_eq!(text(h, 111), "wiki");
        SetDlgItemTextW(h, 111, w!("edited"));
        SetDlgItemTextW(h, 229, w!("google"));
        assert_eq!(text(h, 111), "edited");
        WEB.edit(h, 3).unwrap();
        let templates = read(h).unwrap().templates;
        assert!(
            templates.contains_key("g")
                && templates.contains_key("edited")
                && !templates.contains_key("wiki")
        );
        SetWindowPos(
            h,
            null_mut(),
            0,
            0,
            530,
            350,
            SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
        SetDlgItemTextW(h, 66, w!("圆角"));
        assert_eq!(text(h, 61), text(h, 44));
        assert!(GetScrollPos(h, SB_VERT) > 0);
        assert!(GetScrollPos(h, SB_HORZ) > 0);
        view::reveal(h, GetDlgItem(h, 66));
        assert_eq!(GetScrollPos(h, SB_VERT), 0);
        view::scroll_page(h, SB_VERT, 7);
        assert!(GetScrollPos(h, SB_VERT) > 0);
        page(h, 42);
        SetDlgItemTextW(h, 31, w!("relative"));
        check_dirs(h);
        for _ in 0..100 {
            checked_dirs(h);
            if CHECK.with_borrow(Option::is_none) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(text(h, 227).contains("[1]"));
        DestroyWindow(h);
    }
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
        for mode in [0, 2, 1, original.home_mode] {
            SendDlgItemMessageW(h, 198, CB_SETCURSEL, mode as _, 0);
            assert_eq!(read(h).unwrap().home_mode, mode);
        }
        SetDlgItemTextW(h, 276, w!("浏览器 = Chrome | Edge"));
        assert_eq!(
            read(h).unwrap().search.synonyms["浏览器"],
            ["Chrome", "Edge"]
        );
        SetDlgItemTextW(h, 276, w!("invalid"));
        assert!(read(h).is_err());
        SetDlgItemTextW(
            h,
            276,
            wide(&dictionary_text(&original.search.synonyms)).as_ptr(),
        );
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
        check(h, 50, true);
        check(h, 240, true);
        check(h, 245, true);
        check(h, 246, true);
        check(h, 249, true);
        SetDlgItemTextW(h, 248, w!("20"));
        SetDlgItemTextW(h, 242, w!("30"));
        SetDlgItemTextW(h, 244, w!("vault.exe"));
        let clip = read(h).unwrap();
        assert!(
            clip.clips && clip.clip_key && clip.clip_store && clip.clip_images && clip.clip_files
        );
        assert_eq!(clip.image_mb, 20);
        check(h, 246, false);
        check(h, 249, false);
        SetDlgItemTextW(h, 248, w!("50"));
        assert_eq!(clip.clip_minutes, 30);
        assert_eq!(clip.clip_exclude, "vault.exe");
        check(h, 50, false);
        check(h, 240, false);
        check(h, 245, false);
        SetDlgItemTextW(h, 242, w!("0"));
        SetDlgItemTextW(h, 244, w!(""));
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
        INSTALL.replace(Some(std::thread::spawn(|| {
            Ok(("echo".into(), r"C:\new\plugin.json".into()))
        })));
        EnableWindow(h, 0);
        while poll_install(h) {
            std::thread::yield_now();
        }
        assert_ne!(IsWindowEnabled(h), 0);
        assert!(!checked(h, 137));
        PLUGIN.edit(h, 3).unwrap();
        assert_eq!(read(h).unwrap().plugins, r"-echo C:\new\plugin.json");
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
        assert!(dirty(h));
        DestroyWindow(h);
        assert!(WINDOW.get().is_null());
        assert_eq!(panel::config().0, original);
    }
}

#[test]
fn synonym_editor() {
    let raw = "编辑器 = Visual Studio Code | Note\r\n音乐 = ";
    let data = dictionary(raw).unwrap();
    assert_eq!(dictionary(&dictionary_text(&data)).unwrap(), data);
    assert!(data["音乐"].is_empty());
    for bad in ["a=x\nA=y", "=x", "x=a|", "broken"] {
        assert!(dictionary(bad).is_err());
    }
}
