use crate::{core::Action, tools::Row};
use windows_sys::{
    Win32::{
        Foundation::HWND,
        System::{DataExchange::*, Memory::*},
    },
    core::w,
};
#[derive(Default, serde::Serialize, serde::Deserialize)]
// The first starred entries are kept when ordinary entries age out.
pub struct History(Vec<String>, usize, Vec<u64>);
fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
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
        self.2.truncate(limit);
        self.1 = self.1.min(self.0.len()).min(limit.saturating_sub(1));
    }
    pub fn push_with_limit(&mut self, s: String, limit: usize) {
        if s.trim().is_empty() || s.encode_utf16().count() > 4096 {
            return;
        }
        let normalized = s.replace("\r\n", "\n");
        if let Some(i) = self.0.iter().position(|x| {
            x == &normalized || (x.contains("\r\n") && x.replace("\r\n", "\n") == normalized)
        }) {
            if i < self.1 {
                self.2[i] = now();
                self.0[i] = s;
                return;
            }
            self.0.remove(i);
            self.2.remove(i);
        }
        self.2.insert(self.1, now());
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
        let stamp = self.2.remove(i);
        if was {
            self.1 -= 1
        }
        if !remove {
            if was {
                self.2.insert(self.1, stamp);
                self.0.insert(self.1, value)
            } else {
                self.2.insert(0, stamp);
                self.0.insert(0, value);
                self.1 += 1
            }
        }
        true
    }
    pub fn expire(&mut self, minutes: u32) -> bool {
        if minutes == 0 {
            return false;
        }
        let before = self.0.len();
        let at = now();
        for i in (self.1..before).rev() {
            if at.saturating_sub(self.2[i]) >= u64::from(minutes) * 60 {
                self.0.remove(i);
                self.2.remove(i);
            }
        }
        before != self.0.len()
    }
    pub fn rows(&self, q: &str, enabled: bool) -> Vec<Row> {
        let term = q.trim().to_lowercase();
        let (only, term) = term
            .strip_prefix('*')
            .map_or((false, term.as_str()), |s| (true, s.trim()));
        let words: Vec<_> = term.split_whitespace().collect();
        let rows: Vec<_> = self
            .0
            .iter()
            .take(if only{self.1}else{self.0.len()}).filter(|s|{let lower=s.to_lowercase();words.iter().all(|w|lower.contains(w))})
            .map(|s| {
                (
                    format!("{}{}",if self.starred(s){"★ "}else{""},s.replace(['\r','\n','\t']," ")),
                    format!(
                        "{}Enter 复制  ·  Ctrl+Enter 粘贴  ·  F3 预览  ·  Ctrl+D 置顶  ·  Ctrl+Del 删除  ·  F8 清空",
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
pub(crate) fn blocked(names: &str, source: Option<&str>) -> bool {
    if names.trim().is_empty() {
        return false;
    }
    let Some(source) = source else { return true };
    let name = source
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or_default()
        .to_lowercase();
    names
        .split([';', '；'])
        .any(|n| n.trim().to_lowercase() == name)
}
fn owner_path() -> Option<String> {
    use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(GetClipboardOwner(), &mut pid);
        crate::platform::process_path(pid)
    }
}
pub fn current(h: HWND, exclude: &str) -> Option<String> {
    unsafe {
        if IsClipboardFormatAvailable(13) == 0 || OpenClipboard(h) == 0 {
            return None;
        }
        let read = || {
            if GetClipboardOwner() == h
                || (!exclude.is_empty() && blocked(exclude, owner_path().as_deref()))
            {
                return None;
            }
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
fn dedup() {
    let mut c = History::default();
    c.push("hello\r\n世界".into());
    c.push("hello\n世界".into());
    assert_eq!(c.0.len(), 1);
    assert!(c.edit("hello\n世界", false, 30));
    c.push("hello\r\n世界".into());
    assert!(c.starred("hello\r\n世界"));
    assert_eq!(c.rows("* 世界 Hello", true).len(), 1);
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
    assert_eq!(c.rows("text 3", true).len(), 7);
    assert_eq!(c.rows("33 TEXT", true).len(), 1);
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

// DPAPI binds data to the current Windows account. Never stage plaintext on disk.
fn crypt(bytes: &[u8], protect: bool) -> std::io::Result<Vec<u8>> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{Foundation::LocalFree, Security::Cryptography::*};
    let input = CRYPT_INTEGER_BLOB {
        cbData: bytes.len() as u32,
        pbData: bytes.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: null_mut(),
    };
    unsafe {
        let ok = if protect {
            CryptProtectData(
                &input,
                null(),
                null(),
                null_mut(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                null(),
                null_mut(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if ok == 0 {
            return Err(std::io::Error::last_os_error());
        }
        let result = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(output.pbData.cast());
        Ok(result)
    }
}
impl History {
    pub fn load(dir: &std::path::Path) -> std::io::Result<Self> {
        let path = dir.join("clips.dpapi");
        if !path.try_exists()? {
            return Ok(Self::default());
        }
        if path.metadata()?.len() > 4 * 1024 * 1024 {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        let history: Self = serde_json::from_slice(&crypt(&std::fs::read(path)?, false)?)?;
        if history.0.len() != history.2.len()
            || history.1 > history.0.len()
            || history.0.len() > 100
            || history
                .0
                .iter()
                .any(|x| x.contains('\0') || x.encode_utf16().count() > 4096)
        {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        Ok(history)
    }
    pub fn store(&self, dir: &std::path::Path) -> std::io::Result<()> {
        let path = dir.join("clips.dpapi");
        let tmp = dir.join("clips.dpapi.tmp");
        if tmp.try_exists()? {
            std::fs::remove_file(&tmp)?;
        }
        if self.0.is_empty() {
            if path.try_exists()? {
                std::fs::remove_file(path)?;
            }
            return Ok(());
        }
        let encrypted = crypt(&serde_json::to_vec(self)?, true)?;
        std::fs::write(&tmp, encrypted)?;
        std::fs::rename(tmp, path)
    }
}
#[test]
fn encrypted_roundtrip() {
    let dir = std::env::temp_dir().join(format!("wox-clip-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let mut c = History::default();
    c.push("private sample".into());
    c.edit("private sample", false, 30);
    c.push("old".into());
    c.2.fill(0);
    c.store(&dir).unwrap();
    let path = dir.join("clips.dpapi");
    let bytes = std::fs::read(&path).unwrap();
    assert!(!bytes.windows(7).any(|x| x == b"private"));
    let mut restored = History::load(&dir).unwrap();
    assert!(restored.expire(1));
    assert!(restored.starred("private sample"));
    assert_eq!(restored.0.len(), 1);
    std::fs::write(&path, b"invalid").unwrap();
    assert!(History::load(&dir).is_err());
    History::default().store(&dir).unwrap();
    std::fs::remove_dir(dir).unwrap();
    assert!(blocked(
        "vault.exe; KEEPASS.exe",
        Some(r"C:\Tools\KeePass.EXE")
    ));
    assert!(blocked("vault.exe", None));
    assert!(!blocked("vault.exe", Some("notvault.exe")));
}

pub fn preview(s: &str, width: usize) -> Vec<String> {
    let mut rows = Vec::new();
    for line in s.replace("\r\n", "\n").replace('\r', "\n").split('\n') {
        let mut part = String::new();
        let mut used = 0;
        for ch in line.chars() {
            let cells = if ch == '\t' {
                4
            } else if ch.is_ascii() {
                1
            } else {
                2
            };
            if used + cells > width && !part.is_empty() {
                rows.push(std::mem::take(&mut part));
                used = 0;
            }
            if ch == '\t' {
                part.push_str("    ")
            } else {
                part.push(ch)
            }
            used += cells;
        }
        rows.push(part);
    }
    rows
}
#[test]
fn preview_preserves_unicode() {
    assert_eq!(preview("a中🙂\r\n\nb", 3), ["a中", "🙂", "", "b"]);
    assert_eq!(preview(&"中".repeat(4096), 40).concat(), "中".repeat(4096));
}

#[test]
fn encrypted_burst() {
    let dir = std::env::temp_dir().join(format!("wox-burst-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let start = std::time::Instant::now();
    let mut history = History::default();
    history.push("pinned".into());
    assert!(history.edit("pinned", false, 100));
    for i in 0..5000 {
        history.push_with_limit(format!("fixture-{i} {}", "数据".repeat(80)), 100);
        if i % 50 == 49 {
            history.store(&dir).unwrap();
            let saved = History::load(&dir).unwrap();
            assert_eq!(saved.0, history.0);
            assert_eq!(saved.2, history.2);
            assert!(saved.starred("pinned"));
        }
    }
    assert_eq!(history.0.len(), 100);
    assert!(history.0[1].starts_with("fixture-4999 "));
    History::default().store(&dir).unwrap();
    std::fs::remove_dir(dir).unwrap();
    println!(
        "5000 insertions + 100 encrypted round trips {:?}",
        start.elapsed()
    );
}

#[test]
fn expiry_and_exclusion() {
    let mut c = History::default();
    c.push("old".into());
    c.2.fill(0);
    c.push("new".into());
    assert!(!c.expire(0));
    assert!(c.expire(1));
    assert_eq!(c.0, ["new"]);
    assert!(!blocked("", None));
    assert!(blocked(
        "editor.exe；vault.exe",
        Some(r"C:\Tools\Vault.exe")
    ));
    assert!(blocked("editor.exe", None));
}
