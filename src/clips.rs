use crate::{core::Action, tools::Row};
use windows_sys::{
    Win32::{
        Foundation::HWND,
        System::{DataExchange::*, Memory::*},
    },
    core::w,
};
#[derive(Default)]
pub struct History(Vec<String>);
impl History {
    pub fn listen(&mut self, h: HWND, on: bool) -> bool {
        unsafe {
            if on {
                return AddClipboardFormatListener(h) != 0;
            }
            RemoveClipboardFormatListener(h);
            self.0.clear();
            true
        }
    }
    pub fn push(&mut self, s: String) {
        if s.trim().is_empty() || s.encode_utf16().count() > 4096 {
            return;
        }
        self.0.retain(|x| *x != s);
        self.0.insert(0, s);
        self.0.truncate(30);
    }
    pub fn rows(&self, q: &str, enabled: bool) -> Vec<Row> {
        let term = q.trim().to_lowercase();
        let rows: Vec<_> = self
            .0
            .iter()
            .filter(|s| s.to_lowercase().contains(&term))
            .map(|s| {
                (
                    s.replace(['\r', '\n', '\t'], " "),
                    "Enter 复制 / Copy  ·  F8 清空 / Clear".into(),
                    Action::Text(s.clone()),
                )
            })
            .collect();
        if !enabled || rows.is_empty() {
            return vec![(
                if enabled {
                    "无匹配文本 / No matches"
                } else {
                    "剪贴板历史已关闭 / Disabled"
                }
                .into(),
                "F1 · 常规 / General".into(),
                Action::Ignore,
            )];
        }
        rows
    }
}
pub fn current(h: HWND) -> Option<String> {
    unsafe {
        if IsClipboardFormatAvailable(13) == 0 || OpenClipboard(h) == 0 {
            return None;
        }
        let read = || {
            for name in [
                w!("ExcludeClipboardContentFromMonitorProcessing"),
                w!("CanIncludeInClipboardHistory"),
                w!("Clipboard Viewer Ignore"),
            ] {
                if IsClipboardFormatAvailable(RegisterClipboardFormatW(name)) != 0 {
                    return None;
                }
            }
            let mem = GetClipboardData(13);
            if mem.is_null() {
                return None;
            }
            let len = GlobalSize(mem) / 2;
            let ptr = GlobalLock(mem);
            if ptr.is_null() {
                return None;
            }
            let data = std::slice::from_raw_parts(ptr.cast::<u16>(), len.min(4097));
            let text = data
                .iter()
                .position(|&x| x == 0)
                .and_then(|end| String::from_utf16(&data[..end]).ok());
            GlobalUnlock(mem);
            text
        };
        let result = read();
        CloseClipboard();
        result
    }
}
#[test]
fn clips() {
    let mut c = History::default();
    for i in 0..35 {
        c.push(format!("Text {i}"))
    }
    c.push("Text 33".into());
    c.push("X".repeat(4097));
    assert_eq!(c.0.len(), 30);
    assert_eq!(c.0[0], "Text 33");
    assert_eq!(c.rows("text 3", true).len(), 5);
    assert!(matches!(c.rows("", false)[0].2, Action::Ignore));
}
