use crate::{core::Action, tools::Row};
use windows_sys::{
    Win32::{
        Foundation::HWND,
        System::{DataExchange::*, Memory::*},
    },
    core::w,
};
#[derive(Default)]
// The first starred entries are kept when ordinary entries age out.
pub struct History(Vec<String>, usize);
impl History {
    pub fn listen(&mut self, h: HWND, on: bool) -> bool {
        unsafe {
            if on {
                return AddClipboardFormatListener(h) != 0;
            }
            RemoveClipboardFormatListener(h);
            *self = Self::default();
            true
        }
    }
    #[cfg(test)]
    pub fn push(&mut self, s: String) {
        self.push_with_limit(s, 30);
    }
    pub fn trim(&mut self, limit: usize) {
        self.0.truncate(limit);
        self.1 = self.1.min(self.0.len());
    }
    pub fn push_with_limit(&mut self, s: String, limit: usize) {
        if s.trim().is_empty() || s.encode_utf16().count() > 4096 {
            return;
        }
        if self.starred(&s) {
            return;
        }
        self.0.retain(|x| *x != s);
        self.0.insert(self.1, s);
        self.trim(limit);
    }
    pub fn starred(&self, s: &str) -> bool {
        self.0[..self.1].iter().any(|x| x == s)
    }
    pub fn edit(&mut self, text: &str, remove: bool, limit: usize) -> bool {
        let Some(i) = self.0.iter().position(|s| s == text) else {
            return false;
        };
        let was = i < self.1;
        if !remove && !was && self.1 >= limit.saturating_sub(1) {
            return false;
        }
        let value = self.0.remove(i);
        if was {
            self.1 -= 1
        }
        if !remove {
            if was {
                self.0.insert(self.1, value)
            } else {
                self.0.insert(0, value);
                self.1 += 1
            }
        }
        true
    }
    pub fn rows(&self, q: &str, enabled: bool) -> Vec<Row> {
        let term = q.trim().to_lowercase();
        let (only, term) = term
            .strip_prefix('*')
            .map_or((false, term.as_str()), |s| (true, s.trim()));
        let rows: Vec<_> = self
            .0
            .iter()
            .filter(|s| (!only || self.starred(s)) && s.to_lowercase().contains(term))
            .map(|s| {
                (
                    s.replace(['\r', '\n', '\t'], " "),
                    format!(
                        "{}Enter 复制  ·  Ctrl+D 收藏  ·  Ctrl+Del 删除  ·  F8 清空",
                        if self.starred(s) { "★  " } else { "" }
                    ),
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
                "设置 → 隐私与历史 / Settings → Privacy".into(),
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
    assert!(c.edit("Text 33", false, 30));
    for i in 0..40 {
        c.push(i.to_string())
    }
    assert!(c.starred("Text 33"));
    assert!(matches!(c.rows("*", true)[0].2, Action::Text(_)));
    assert!(c.edit("Text 33", true, 30));
    assert!(!c.starred("Text 33"));
    assert_eq!(c.0.len(), 29);
    c.trim(2);
    assert_eq!(c.0.len(), 2);
    c.push_with_limit("first".into(), 2);
    assert!(c.edit("first", false, 2));
    c.push_with_limit("second".into(), 2);
    assert!(!c.edit("second", false, 2));
    assert_eq!(c.0.len(), 2);
}
