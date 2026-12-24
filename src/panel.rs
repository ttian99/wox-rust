#![allow(unsafe_op_in_unsafe_fn)]
use crate::{
    core::{Hit, Query},
    search::Index,
    worker::{Event, Worker},
};
use std::{cell::RefCell, mem::zeroed, ptr::null_mut};
use windows_sys::{
    Win32::{Foundation::*, Graphics::Gdi::*, UI::WindowsAndMessaging::*},
    core::w,
};
pub const READY: u32 = WM_APP + 2;
#[derive(Default)]
struct Panel {
    query: Query,
    idx: Index,
    hits: Vec<Hit>,
    selected: usize,
    top: usize,
    worker: Option<Worker>,
    pinyin: bool,
    busy: bool,
    error: String,
}
thread_local! {static PANEL:RefCell<Panel>=RefCell::default();}
impl Panel {
    fn search(&mut self) {
        self.hits = if self.query.current(self.query.seq) {
            self.idx.find(&self.query.raw)
        } else {
            vec![]
        };
        self.selected = 0;
        self.top = 0;
    }
    fn rows(&self) -> usize {
        self.hits.len().clamp(1, 6)
    }
}
pub unsafe fn init(h: HWND) {
    let addr = h as usize;
    PANEL.with_borrow_mut(|p| {
        p.pinyin = crate::worker::home().join("pinyin").exists();
        p.busy = true;
        p.worker = Some(Worker::start(move || {
            PostMessageW(addr as _, READY, 0, 0);
        }));
    })
}
pub unsafe fn height(d: i32) -> i32 {
    PANEL.with_borrow(|p| (68 + 50 * p.rows() as i32) * d / 96)
}
unsafe fn refresh(h: HWND) {
    let mut rect = zeroed();
    GetWindowRect(h, &mut rect);
    let size = height(GetDpiForWindow(h) as i32);
    if size != rect.bottom - rect.top && rect.right > rect.left {
        SetWindowPos(
            h,
            null_mut(),
            0,
            0,
            rect.right - rect.left,
            size,
            SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
    InvalidateRect(h, std::ptr::null(), 1);
}
pub unsafe fn changed(h: HWND) {
    let mut s = [0u16; 1025];
    let n = GetWindowTextW(GetDlgItem(h, 100), s.as_mut_ptr(), 1025);
    PANEL.with_borrow_mut(|p| {
        p.error.clear();
        p.query
            .update(&String::from_utf16_lossy(&s[..n as usize]), &[]);
        p.search();
    });
    refresh(h)
}
pub unsafe fn ready(h: HWND) {
    PANEL.with_borrow_mut(|p| {
        while let Some(event) = p.worker.as_ref().and_then(|w| w.rx.try_recv().ok()) {
            match event {
                Event::Icon(id, i) => p.worker.as_mut().unwrap().insert(id, i),
                Event::Done(ok) => {
                    p.busy = false;
                    if !ok {
                        p.error = "索引更新失败 · F5 重试".into()
                    }
                }
                Event::Snapshot(items) => {
                    let old = p
                        .hits
                        .get(p.selected)
                        .map(|hit| p.idx.apps[hit.index].id.clone());
                    p.idx = Index::new(items, p.pinyin);
                    p.search();
                    if let Some(id) = old {
                        if let Some(n) =
                            p.hits.iter().position(|hit| p.idx.apps[hit.index].id == id)
                        {
                            p.selected = n;
                            p.top = n.saturating_sub(5)
                        } else {
                            p.hits.clear();
                            p.error = "目标已变化，请重新输入".into()
                        }
                    }
                }
            }
        }
    });
    refresh(h)
}
unsafe fn line(dc: HDC, rect: RECT, size: i32, color: u32, s: &str, marks: &[usize]) {
    let font = CreateFontW(
        -size,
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
    let old = SelectObject(dc, font);
    let mut text: Vec<u16> = s.encode_utf16().collect();
    let mut r = rect;
    SetTextColor(dc, color);
    DrawTextW(
        dc,
        text.as_mut_ptr(),
        text.len() as i32,
        &mut r,
        DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
    );
    SetTextColor(dc, 0x99dbff);
    for &i in marks {
        let start = s.chars().take(i).map(char::len_utf16).sum::<usize>();
        if let Some(c) = s.chars().nth(i) {
            let mut sz = zeroed();
            GetTextExtentPoint32W(dc, text.as_ptr(), start as _, &mut sz);
            if rect.left + sz.cx + size * 2 < rect.right {
                TextOutW(
                    dc,
                    rect.left + sz.cx,
                    rect.top,
                    text[start..].as_ptr(),
                    c.len_utf16() as _,
                );
            }
        }
    }
    SelectObject(dc, old);
    DeleteObject(font);
}
pub unsafe fn paint(h: HWND, dc: HDC) {
    let mut rc: RECT = zeroed();
    GetClientRect(h, &mut rc);
    let scale = |n: i32| n * GetDpiForWindow(h) as i32 / 96;
    SetBkMode(dc, TRANSPARENT as _);
    PANEL.with_borrow_mut(|p| {
        let box_at = |x, y, b| RECT {
            left: scale(x),
            top: scale(y),
            bottom: scale(b),
            right: rc.right - scale(14),
        };
        if !p.error.is_empty() || p.hits.is_empty() {
            let note = if !p.error.is_empty() {
                p.error.clone()
            } else if !p.query.raw.trim().is_empty() && !p.busy {
                "没有匹配的程序".into()
            } else {
                format!(
                    "{}   ·   {} 个程序      F2  拼音{}      F5  更新索引",
                    if p.busy { "正在索引" } else { "Wox Rust" },
                    p.idx.apps.len(),
                    if p.pinyin { "已开" } else { "已关" }
                )
            };
            line(dc, box_at(16, 75, 110), 14, 0xd8d8d8, &note, &[]);
            return;
        }
        for (i, hit) in p.hits.iter().enumerate().skip(p.top).take(6) {
            let y = 60 + 50 * (i - p.top) as i32;
            if i == p.selected {
                let brush = CreateSolidBrush(0x80614f);
                FillRect(dc, &box_at(8, y, y + 50), brush);
                DeleteObject(brush);
            }
            let app = &p.idx.apps[hit.index];
            let icon = p.worker.as_mut().unwrap().icon(&app.id);
            let handle = if icon == 0 {
                LoadIconW(null_mut(), IDI_APPLICATION)
            } else {
                icon as _
            };
            DrawIconEx(
                dc,
                scale(17),
                scale(y + 9),
                handle,
                scale(32),
                scale(32),
                0,
                null_mut(),
                DI_NORMAL,
            );
            line(
                dc,
                box_at(62, y + 2, y + 27),
                18,
                0xf8ffff,
                &app.name,
                &hit.marks,
            );
            line(dc, box_at(62, y + 27, y + 49), 13, 0xd4d9d9, &app.id, &[]);
        }
    });
}
use crate::core::{Action, App, Source};
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::{Input::KeyboardAndMouse::*, Shell::ShellExecuteW};
impl Panel {
    fn navigate(&mut self, delta: isize) {
        self.selected = self
            .selected
            .saturating_add_signed(delta)
            .min(self.hits.len().saturating_sub(1));
        self.top = self
            .top
            .min(self.selected)
            .max(self.selected.saturating_sub(5));
    }
    fn action(&self, n: usize) -> Option<Action> {
        if !self.error.is_empty() {
            return None;
        }
        Some(Action::Open(self.idx.apps[self.hits.get(n)?.index].clone()))
    }
}
fn open(app: &App) -> bool {
    if app.source == Source::Packaged {
        if !app.id.starts_with("shell:AppsFolder\\") || !app.id.contains('!') {
            return false;
        }
    } else {
        let path = std::path::Path::new(&app.id);
        if !path.is_absolute() || !path.is_file() {
            return false;
        }
    }
    let id: Vec<u16> = app.id.encode_utf16().chain([0]).collect();
    unsafe {
        ShellExecuteW(
            null_mut(),
            std::ptr::null(),
            id.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        ) as usize
            > 32
    }
}
unsafe fn execute(h: HWND, a: Option<Action>) {
    match a {
        Some(Action::Open(app)) => {
            if open(&app) {
                ShowWindow(h, SW_HIDE);
            } else {
                PANEL.with_borrow_mut(|p| p.error = "无法打开此程序 · F5 更新索引".into());
            }
        }
        Some(Action::Rebuild) => PANEL.with_borrow_mut(|p| {
            p.error.clear();
            p.busy = true;
            p.worker.as_ref().unwrap().rebuild()
        }),
        None => (),
    }
    refresh(h)
}
pub unsafe fn click(h: HWND, b: isize) {
    let y = (b >> 16) as i16 as i32 * 96 / GetDpiForWindow(h) as i32;
    if (60..360).contains(&y) {
        execute(
            h,
            PANEL.with_borrow(|p| p.action(p.top + (y as usize - 60) / 50)),
        )
    }
}
pub unsafe fn key(h: HWND, key: u16, alt: bool) -> bool {
    if alt {
        if (49..=57).contains(&key) {
            execute(h, PANEL.with_borrow(|p| p.action((key - 49) as usize)));
            return true;
        }
        return false;
    }
    match key {
        VK_RETURN => execute(h, PANEL.with_borrow(|p| p.action(p.selected))),
        VK_F5 => execute(h, Some(Action::Rebuild)),
        VK_F2 => {
            PANEL.with_borrow_mut(|p| {
                p.pinyin = !p.pinyin;
                let file = crate::worker::home().join("pinyin");
                let _ = std::fs::create_dir_all(crate::worker::home());
                if p.pinyin {
                    let _ = std::fs::write(file, b"1");
                } else {
                    let _ = std::fs::remove_file(file);
                }
                p.idx = Index::new(std::mem::take(&mut p.idx.apps), p.pinyin);
                p.search();
            });
            refresh(h)
        }
        VK_TAB | VK_UP | VK_DOWN | VK_NEXT | VK_PRIOR => {
            let delta = match key {
                VK_UP => -1,
                VK_TAB if GetKeyState(VK_SHIFT as i32) < 0 => -1,
                VK_NEXT => 6,
                VK_PRIOR => -6,
                _ => 1,
            };
            PANEL.with_borrow_mut(|p| p.navigate(delta));
            refresh(h)
        }
        _ => return false,
    }
    true
}
#[test]
fn scroll() {
    let mut p = Panel {
        hits: (0..10)
            .map(|index| Hit {
                index,
                score: 0,
                marks: vec![],
            })
            .collect(),
        ..Default::default()
    };
    p.navigate(6);
    assert_eq!((p.selected, p.top), (6, 1));
    p.navigate(6);
    assert_eq!(p.selected, 9);
    p.navigate(-10);
    assert_eq!((p.selected, p.top), (0, 0));
}
#[test]
#[ignore]
fn launch_fixtures() {
    for i in 1..=2 {
        let path = std::env::current_dir()
            .unwrap()
            .join(format!("target/fixture{i}.lnk"));
        assert!(open(&App {
            id: path.display().to_string(),
            name: String::new(),
            source: Source::Menu,
            alias: String::new()
        }))
    }
    let items = crate::catalog::scan().unwrap();
    assert!(open(
        items
            .iter()
            .find(|a| a
                .id
                .ends_with("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"))
            .unwrap()
    ))
}
