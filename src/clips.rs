use crate::{core::Action, tools::Row};
use windows_sys::{
    Win32::{
        Foundation::HWND,
        System::{DataExchange::*, Memory::*},
    },
    core::w,
};
mod media;
pub use media::Sample;
#[derive(Default, serde::Deserialize)]
// The first starred entries are kept when ordinary entries age out.
pub struct History {
    entries: Vec<String>,
    pinned: usize,
    times: Vec<u64>,
    #[serde(skip)]
    cache: media::Cache,
    #[serde(default)]
    groups: std::collections::BTreeMap<String, String>,
    #[serde(skip)]
    queue: Vec<String>,
}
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
        self.entries.truncate(limit);
        self.times.truncate(limit);
        self.pinned = self
            .pinned
            .min(self.entries.len())
            .min(limit.saturating_sub(1));
        self.prune();
    }
    pub fn push_with_limit(&mut self, s: String, limit: usize) {
        if s.trim().is_empty() || s.encode_utf16().take(4097).count() > 4096 {
            return;
        }
        let normalized = s.replace("\r\n", "\n");
        if let Some(i) = self.entries.iter().position(|x| {
            x == &normalized
                || (normalized.contains('\n')
                    && x.contains("\r\n")
                    && x.replace("\r\n", "\n") == normalized)
        }) {
            if let Some(queued) = self.queue.iter_mut().find(|key| **key == self.entries[i]) {
                queued.clone_from(&s)
            }
            if i < self.pinned {
                self.times[i] = now();
                if let Some(group) = self.groups.remove(&self.entries[i]) {
                    self.groups.insert(s.clone(), group);
                }
                self.entries[i] = s;
                return;
            }
            self.entries.remove(i);
            self.times.remove(i);
        }
        self.times.insert(self.pinned, now());
        self.entries.insert(self.pinned, s);
        self.trim(limit);
    }
    pub fn starred(&self, s: &str) -> bool {
        self.entries[..self.pinned].iter().any(|x| x == s)
    }
    pub fn edit(&mut self, text: &str, remove: bool, limit: usize) -> bool {
        let Some(i) = self.entries.iter().position(|s| s == text) else {
            return false;
        };
        let was = i < self.pinned;
        if !remove && !was && self.pinned >= limit.saturating_sub(1) {
            return false;
        }
        let value = self.entries.remove(i);
        let stamp = self.times.remove(i);
        if was {
            self.groups.remove(text);
            self.pinned -= 1
        }
        if !remove {
            if was {
                self.times.insert(self.pinned, stamp);
                self.entries.insert(self.pinned, value)
            } else {
                self.times.insert(0, stamp);
                self.entries.insert(0, value);
                self.pinned += 1
            }
        }
        self.prune();
        true
    }
    pub fn expire(&mut self, minutes: u32) -> bool {
        if minutes == 0 {
            return false;
        }
        let before = self.entries.len();
        let at = now();
        for i in (self.pinned..before).rev() {
            if at.saturating_sub(self.times[i]) >= u64::from(minutes) * 60 {
                self.entries.remove(i);
                self.times.remove(i);
            }
        }
        if before != self.entries.len() {
            self.prune();
            true
        } else {
            false
        }
    }
    pub fn toggle(&mut self, text: String) {
        if let Some(i) = self.queue.iter().position(|v| v == &text) {
            self.queue.remove(i);
        } else if self.entries.contains(&text) && !self.cache.items.contains_key(&text) {
            self.queue.push(text)
        }
    }
    pub fn sequence(&self) -> Option<String> {
        (!self.queue.is_empty()).then(|| self.queue.join("\r\n"))
    }
    pub fn reset_sequence(&mut self) {
        self.queue.clear()
    }
    pub fn group(&mut self, key: &str, name: &str, limit: usize) -> bool {
        if !self.starred(key) && !self.edit(key, false, limit) {
            return false;
        }
        if name.is_empty() {
            self.groups.remove(key);
        } else {
            self.groups.insert(key.into(), name.into());
        }
        true
    }
    pub fn rows(&self, q: &str, enabled: bool) -> Vec<Row> {
        let term = q.trim().to_lowercase();
        let (only, term) = term
            .strip_prefix('*')
            .map_or((false, term.as_str()), |s| (true, s.trim()));
        let words: Vec<_> = term.split_whitespace().collect();
        let mut rows = Vec::new();
        for s in self.entries.iter().take(if only {
            self.pinned
        } else {
            self.entries.len()
        }) {
            let lower = s.to_lowercase();
            let media = self.cache.items.get(s);
            let group = self.groups.get(s);
            let matches = words.iter().all(|w| match *w {
                "#image" => matches!(media, Some((8, _))),
                "#file" => matches!(media, Some((15, _))),
                "#text" => media.is_none(),
                "#link" => {
                    lower.trim_start().starts_with("http://")
                        || lower.trim_start().starts_with("https://")
                }
                "#work" | "#personal" | "#code" => group.is_some_and(|g| g == w),
                _ => lower.contains(w),
            });
            if !matches {
                continue;
            }
            let mut title = String::new();
            if let Some(i) = self.queue.iter().position(|x| x == s) {
                title.push_str(&format!("[{}] ", i + 1))
            }
            if self.starred(s) {
                title.push_str("★ ")
            }
            if let Some(name) = group {
                title.push_str(name);
                title.push(' ')
            }
            title.push_str(&s.trim_start_matches('\0').replace(['\r', '\n', '\t'], " "));
            let (hint, action) = if media.is_some() {
                (
                    "Enter 复制原格式 · Ctrl+D 置顶 · Ctrl+Del 删除 · 仅内存",
                    Action::Media(s.clone()),
                )
            } else {
                (
                    "Enter 复制 · Ctrl+Enter 粘贴 · Insert 排序 · Ctrl+D 置顶 · Ctrl+Del 删除 · F8 清空",
                    Action::Text(s.clone()),
                )
            };
            rows.push((title, hint.into(), action))
        }
        if !enabled || rows.is_empty() {
            return vec![(
                if enabled {
                    "无匹配记录 / No matches"
                } else {
                    "剪贴板历史已关闭 / Disabled"
                }
                .into(),
                "设置 → 隐私与历史 · #text #link #image #file".into(),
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
pub fn current(h: HWND, exclude: &str, images: media::Images, files: bool) -> Option<Sample> {
    unsafe {
        if OpenClipboard(h) == 0 {
            return None;
        }
        let read = || {
            if (!h.is_null() && GetClipboardOwner() == h)
                || (!exclude.is_empty() && blocked(exclude, owner_path().as_deref()))
            {
                return None;
            }
            for name in [
                w!("ExcludeClipboardContentFromMonitorProcessing"),
                w!("CanIncludeInClipboardHistory"),
                w!("Clipboard Viewer Ignore"),
            ] {
                let format = RegisterClipboardFormatW(name);
                if format == 0 || IsClipboardFormatAvailable(format) != 0 {
                    return None;
                }
            }
            if IsClipboardFormatAvailable(15) != 0 {
                return if files {
                    media::files(GetClipboardData(15))
                } else {
                    None
                };
            }
            if images.enabled() && IsClipboardFormatAvailable(8) != 0 {
                return images.image(GetClipboardData(8));
            }
            if IsClipboardFormatAvailable(13) == 0 {
                return None;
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
            text.map(Sample::Text)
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
    assert_eq!(c.entries.len(), 1);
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
    assert_eq!(c.entries.len(), 30);
    assert_eq!(c.entries[0], "Text 33");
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
    assert_eq!(c.entries.len(), 29);
    c.trim(2);
    assert_eq!(c.entries.len(), 2);
    c.push_with_limit("first".into(), 2);
    assert!(c.edit("first", false, 2));
    c.push_with_limit("second".into(), 2);
    assert!(!c.edit("second", false, 2));
    assert_eq!(c.entries.len(), 2);
}

// DPAPI binds data to the current Windows account. Never stage plaintext on disk.
pub(crate) fn crypt(bytes: &[u8], protect: bool) -> std::io::Result<Vec<u8>> {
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
        // At most 100 entries plus their group keys, including JSON escaping.
        if path.metadata()?.len() > 5 * 1024 * 1024 {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        let history: Self = serde_json::from_slice(&crypt(&std::fs::read(path)?, false)?)?;
        if history.entries.len() != history.times.len()
            || history.pinned > history.entries.len()
            || history.groups.iter().any(|(k, v)| {
                !history.starred(k) || !matches!(v.as_str(), "#work" | "#personal" | "#code")
            })
            || history.entries.len() > 100
            || history
                .entries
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
        let mut disk = Self::default();
        for (i, key) in self.entries.iter().enumerate() {
            if !self.cache.items.contains_key(key) {
                if let Some(g) = self.groups.get(key) {
                    disk.groups.insert(key.clone(), g.clone());
                }
                disk.entries.push(key.clone());
                disk.times.push(self.times[i]);
                disk.pinned += usize::from(i < self.pinned)
            }
        }
        if disk.entries.is_empty() {
            if path.try_exists()? {
                std::fs::remove_file(path)?;
            }
            return Ok(());
        }
        let encrypted = crypt(
            &serde_json::to_vec(&(disk.entries, disk.pinned, disk.times, disk.groups))?,
            true,
        )?;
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
    assert!(c.group("private sample", "#work", 30));
    c.push("old".into());
    c.times.fill(0);
    c.store(&dir).unwrap();
    let path = dir.join("clips.dpapi");
    let bytes = std::fs::read(&path).unwrap();
    assert!(!bytes.windows(7).any(|x| x == b"private"));
    let mut restored = History::load(&dir).unwrap();
    assert!(restored.expire(1));
    assert!(matches!(restored.rows("#work", true)[0].2, Action::Text(_)));
    assert!(restored.starred("private sample"));
    assert_eq!(restored.entries.len(), 1);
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
            assert_eq!(saved.entries, history.entries);
            assert_eq!(saved.times, history.times);
            assert!(saved.starred("pinned"));
        }
    }
    assert_eq!(history.entries.len(), 100);
    assert!(history.entries[1].starts_with("fixture-4999 "));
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
    c.times.fill(0);
    c.push("new".into());
    assert!(!c.expire(0));
    assert!(c.expire(1));
    assert_eq!(c.entries, ["new"]);
    assert!(!blocked("", None));
    assert!(blocked(
        "editor.exe；vault.exe",
        Some(r"C:\Tools\Vault.exe")
    ));
    assert!(blocked("editor.exe", None));
}
#[test]
fn classify() {
    let mut h = History::default();
    h.push("Hello".into());
    h.push("https://example.org".into());
    assert_eq!(h.rows("#text", true).len(), 2);
    assert!(matches!(&h.rows("#link",true)[0].2,Action::Text(s) if s.starts_with("https")));
    assert!(matches!(h.rows("#image", true)[0].2, Action::Ignore));
}

pub fn formats(text: &str) -> [(&'static str, String); 5] {
    let mut seen = std::collections::HashSet::new();
    [
        (
            "粘贴为单行 / Single line",
            text.split_whitespace().collect::<Vec<_>>().join(" "),
        ),
        ("粘贴去首尾空白 / Trim", text.trim().to_owned()),
        (
            "粘贴去重复行 / Unique lines",
            text.lines()
                .filter(|line| seen.insert(*line))
                .collect::<Vec<_>>()
                .join("\r\n"),
        ),
        ("粘贴大写 / Uppercase", text.to_uppercase()),
        ("粘贴小写 / Lowercase", text.to_lowercase()),
    ]
}
#[test]
fn transforms() {
    let f = formats(" 中文  X\r\nY\r\nY");
    assert_eq!(f[0].1, "中文 X Y Y");
    assert_eq!(f[2].1, " 中文  X\r\nY");
    assert!(f[4].1.ends_with('y'));
}

#[test]
fn ordered() {
    let mut h = History::default();
    for v in ["a", "b", "c"] {
        h.push(v.into());
    }
    for v in ["b", "c", "a", "c"] {
        h.toggle(v.into());
    }
    assert_eq!(h.sequence().unwrap(), "b\r\na");
    h.edit("a", true, 30);
    assert_eq!(h.sequence().unwrap(), "b");
}

#[test]
fn legacy_and_ram_only() {
    let mut h: History = serde_json::from_str(r#"[["old"],1,[1]]"#).unwrap();
    let cfg = crate::config::Config {
        clip_files: true,
        ..Default::default()
    };
    h.capture(
        Sample::Binary(15, "private paths".into(), vec![2; 20]),
        &cfg,
    );
    let dir = std::env::temp_dir().join(format!("wox-legacy-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    h.store(&dir).unwrap();
    let stored = History::load(&dir).unwrap();
    assert_eq!(stored.entries, ["old"]);
    assert_eq!(stored.pinned, 1);
    History::default().store(&dir).unwrap();
    std::fs::remove_dir(dir).unwrap();
}
