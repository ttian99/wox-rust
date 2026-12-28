use super::History;
use crate::config::Config;
use std::{collections::HashMap, sync::Arc};
use windows_sys::Win32::{Foundation::HGLOBAL, System::Memory::*};

pub enum Sample {
    Text(String),
    Repeat(String),
    Binary(u32, String, Vec<u8>),
}
type Payload = (u32, Arc<Vec<u8>>);
#[derive(Default)]
pub(super) struct Cache {
    pub items: HashMap<String, Payload>,
}

// Only uncompressed RGB DIBs. Do not retain padding beyond the bitmap.
#[cfg(test)]
fn dib(data: &[u8]) -> Option<Sample> {
    Images {
        budget: usize::MAX,
        pinned: 0,
        items: vec![],
    }
    .parse(data)
}
#[derive(Default)]
pub struct Images {
    budget: usize,
    pinned: usize,
    items: Vec<(String, Arc<Vec<u8>>)>,
}
impl Images {
    fn parse(&self, data: &[u8]) -> Option<Sample> {
        if data.len() < 40 {
            return None;
        }
        let field = |i: usize| u32::from_le_bytes(data[i..i + 4].try_into().unwrap());
        let header = field(0) as usize;
        let width = field(4);
        let height = (field(8) as i32).unsigned_abs();
        let bits = u16::from_le_bytes([data[14], data[15]]);
        if !matches!(header, 40 | 108 | 124)
            || !(1..=32768).contains(&width)
            || !(1..=32768).contains(&height)
            || data[12..14] != [1, 0]
            || !matches!(bits, 24 | 32)
            || field(16) != 0
            || field(32) != 0
        {
            return None;
        }
        let size = header + (width as usize * bits as usize).div_ceil(32) * 4 * height as usize;
        let pixels = data.get(..size)?;
        if field(20) != 0 && field(20) as usize != size - header
            || header == 124 && (field(112) != 0 || field(116) != 0)
        {
            return None;
        }
        if let Some((key, _)) = self
            .items
            .iter()
            .find(|(_, bytes)| bytes.as_slice() == pixels)
        {
            return Some(Sample::Repeat(key.clone()));
        }
        if size > self.budget.saturating_sub(self.pinned) {
            return None;
        }
        Some(Sample::Binary(
            8,
            format!("图片 {width}×{height} · {} KB", size.div_ceil(1000)),
            pixels.to_vec(),
        ))
    }
    pub(super) fn enabled(&self) -> bool {
        self.budget != 0
    }
    pub(super) fn image(&self, mem: HGLOBAL) -> Option<Sample> {
        read(mem, self.budget, |data| self.parse(data))
    }
}
pub(super) fn files(mem: HGLOBAL) -> Option<Sample> {
    read(mem, 131072, file_list)
}
fn read(
    mem: HGLOBAL,
    budget: usize,
    parse: impl FnOnce(&[u8]) -> Option<Sample>,
) -> Option<Sample> {
    unsafe {
        if mem.is_null() {
            return None;
        }
        let len = GlobalSize(mem);
        if len > budget {
            return None;
        }
        let ptr = GlobalLock(mem);
        if ptr.is_null() {
            return None;
        }
        let result = parse(std::slice::from_raw_parts(ptr.cast(), len));
        GlobalUnlock(mem);
        result
    }
}
impl History {
    pub fn images(&self, cfg: &Config) -> Images {
        if !cfg.clip_images {
            return Images::default();
        }
        let mut images = Images {
            budget: cfg.image_mb * 1_000_000,
            ..Default::default()
        };
        for (i, key) in self.entries.iter().enumerate() {
            if let Some((8, data)) = self.cache.items.get(key) {
                if i < self.pinned {
                    images.pinned += data.len()
                }
                images.items.push((key.clone(), data.clone()))
            }
        }
        images
    }
    pub fn media(&self, key: &str) -> Option<Payload> {
        self.cache.items.get(key).cloned()
    }
    pub(super) fn prune(&mut self) {
        self.queue.retain(|k| self.entries.contains(k));
        self.groups
            .retain(|k, _| self.entries[..self.pinned.min(self.entries.len())].contains(k));
        self.cache.items.retain(|key, _| self.entries.contains(key))
    }
    pub fn adjust(&mut self, cfg: &Config) {
        let mut remaining = if cfg.clip_images {
            cfg.image_mb * 1_000_000
        } else {
            0
        };
        for i in 0..self.entries.len() {
            let key = &self.entries[i];
            if !cfg.clip_files && matches!(self.cache.items.get(key), Some((15, _))) {
                self.cache.items.remove(key);
            }
            if let Some((8, data)) = self.cache.items.get(key) {
                if let Some(left) = remaining.checked_sub(data.len()) {
                    remaining = left
                } else {
                    self.cache.items.remove(key);
                }
            }
        }
        for i in (0..self.entries.len()).rev() {
            if self.entries[i].starts_with('\0') && !self.cache.items.contains_key(&self.entries[i])
            {
                self.entries.remove(i);
                self.times.remove(i);
                if i < self.pinned {
                    self.pinned -= 1
                }
            }
        }
        self.prune();
    }
    pub fn capture(&mut self, sample: Sample, cfg: &Config) {
        match sample {
            Sample::Repeat(key) => {
                if self.cache.items.contains_key(&key) {
                    self.push_with_limit(key, cfg.clip_limit)
                }
            }
            Sample::Text(text) => self.push_with_limit(text, cfg.clip_limit),
            Sample::Binary(fmt, title, data) => {
                use std::sync::atomic::{AtomicU64, Ordering};
                static NEXT: AtomicU64 = AtomicU64::new(1);
                let key = self
                    .cache
                    .items
                    .iter()
                    .find(|(_, (f, d))| fmt != 8 && *f == fmt && d.as_slice() == data)
                    .map(|(k, _)| k.clone())
                    .unwrap_or_else(|| {
                        format!("\0{title} · #{}", NEXT.fetch_add(1, Ordering::Relaxed))
                    });
                self.cache.items.insert(key.clone(), (fmt, data.into()));
                self.push_with_limit(key, cfg.clip_limit);
                self.adjust(cfg)
            }
        }
    }
}
#[test]
fn bitmap_budget() {
    let mut bytes = vec![0; 40 + 800000];
    bytes[0] = 40;
    bytes[4..8].copy_from_slice(&400u32.to_le_bytes());
    bytes[8..12].copy_from_slice(&500u32.to_le_bytes());
    bytes[12] = 1;
    bytes[14] = 32;
    let mut h = History::default();
    let config = Config {
        clip_images: true,
        image_mb: 1,
        ..Default::default()
    };
    for i in 0..4 {
        bytes[40] = i;
        h.capture(dib(&bytes).unwrap(), &config);
    }
    assert_eq!(h.cache.items.len(), 1);
    assert_eq!(h.entries.len(), 1);
    h.adjust(&Config::default());
    assert!(h.entries.is_empty());
    assert!(dib(&bytes[..48]).is_none());
}

fn file_list(bytes: &[u8]) -> Option<Sample> {
    let offset = u32::from_le_bytes(bytes.get(..4)?.try_into().ok()?) as usize;
    if offset < 20 || bytes.get(16..20)? == [0; 4] {
        return None;
    }
    let mut paths = Vec::new();
    let mut units = Vec::new();
    for pair in bytes.get(offset..)?.chunks_exact(2) {
        let u = u16::from_le_bytes([pair[0], pair[1]]);
        if u != 0 {
            units.push(u);
            continue;
        }
        if units.is_empty() {
            let data = crate::panel::files::drop_bytes(&paths)?;
            let title = format!(
                "文件 ×{} · {}",
                paths.len(),
                paths.join(" | ").chars().take(960).collect::<String>()
            );
            return Some(Sample::Binary(15, title, data));
        }
        if paths.len() == 64 {
            return None;
        }
        paths.push(String::from_utf16(&units).ok()?);
        units.clear()
    }
    None
}
#[test]
fn files_roundtrip() {
    let bytes =
        crate::panel::files::drop_bytes(&[r"C:\项目 1.txt".into(), r"D:\🦀.rs".into()]).unwrap();
    assert!(matches!(file_list(&bytes),Some(Sample::Binary(15,_,b)) if b==bytes));
    assert!(file_list(&bytes[..bytes.len() - 2]).is_none());
}

impl History {
    fn kind(&self, key: &str) -> u32 {
        self.cache.items.get(key).map_or(13, |(fmt, _)| *fmt)
    }
    pub fn clear_kind(&mut self, kind: u32) {
        for i in (0..self.entries.len()).rev() {
            if self.kind(&self.entries[i]) == kind {
                self.entries.remove(i);
                self.times.remove(i);
                if i < self.pinned {
                    self.pinned -= 1
                }
            }
        }
        self.prune()
    }
    pub fn stats(&self, cfg: &Config) -> Vec<crate::tools::Row> {
        let disk =
            std::fs::metadata(crate::worker::home().join("clips.dpapi")).map_or(0, |m| m.len());
        let mut rows = vec![(
            format!(
                "历史 {} / {} · 置顶 {} · 图片预算 {} MB",
                self.entries.len(),
                cfg.clip_limit,
                self.pinned,
                cfg.image_mb
            ),
            format!("clips.dpapi · {disk} B · 下方按类型清理 / Clear by type"),
            crate::core::Action::Ignore,
        )];
        for (fmt, label) in [
            (13, "文本 / Text"),
            (8, "图片 / Images"),
            (15, "文件 / Files"),
        ] {
            let mut size = 0;
            let mut count = 0;
            for key in self.entries.iter().filter(|s| self.kind(s) == fmt) {
                size += self
                    .cache
                    .items
                    .get(key)
                    .map_or(key.len(), |(_, bytes)| bytes.len());
                count += 1;
            }
            rows.push((
                format!("{label} · {count} · {size} B"),
                "Enter 清除此类（含置顶） / Clear".into(),
                crate::core::Action::ClipClear(fmt),
            ))
        }
        rows
    }
}
#[test]
fn clean() {
    let mut h = History::default();
    h.push("a".into());
    h.group("a", "#code", 30);
    h.capture(
        Sample::Binary(15, "list".into(), vec![1]),
        &Config {
            clip_files: true,
            ..Default::default()
        },
    );
    h.clear_kind(13);
    assert_eq!(h.pinned, 0);
    assert_eq!(h.entries.len(), 1);
    assert!(h.groups.is_empty());
    h.clear_kind(15);
    assert!(h.cache.items.is_empty())
}

#[test]
fn mixed_burst() {
    let cfg = Config {
        clip_images: true,
        image_mb: 5,
        clip_limit: 100,
        ..Default::default()
    };
    let mut h = History::default();
    let mut bytes = vec![0; 40 + 1024 * 1024 * 4];
    bytes[0] = 40;
    bytes[5] = 4;
    bytes[9] = 4;
    bytes[12] = 1;
    bytes[14] = 32;
    let text = "界".repeat(4092);
    for i in 0..1000 {
        h.capture(Sample::Text(format!("{i:04}{text}")), &cfg);
        if i % 20 == 0 {
            bytes[40] = (i / 20) as u8;
            h.capture(dib(&bytes).unwrap(), &cfg);
            assert_eq!(h.cache.items.len(), 1)
        }
    }
    assert_eq!(h.entries.len(), 100);
    assert_eq!(h.rows("#text", true).len(), 99);
    assert!(matches!(
        h.rows("#image", true)[0].2,
        crate::core::Action::Media(_)
    ));
    h.adjust(&Config::default());
    assert!(h.cache.items.is_empty());
}

#[test]
fn repeat_without_copy() {
    let mut bytes = vec![0; 40 + 800000];
    bytes[0] = 40;
    bytes[4..8].copy_from_slice(&400u32.to_le_bytes());
    bytes[8..12].copy_from_slice(&500u32.to_le_bytes());
    bytes[12] = 1;
    bytes[14] = 32;
    let mut h = History::default();
    let cfg = Config {
        clip_images: true,
        image_mb: 1,
        ..Default::default()
    };
    h.capture(h.images(&cfg).parse(&bytes).unwrap(), &cfg);
    let key = h.entries[0].clone();
    h.edit(&key, false, 30);
    let before = h.media(&key).unwrap().1;
    for _ in 0..100 {
        let sample = h.images(&cfg).parse(&bytes).unwrap();
        assert!(matches!(sample, Sample::Repeat(_)));
        h.capture(sample, &cfg)
    }
    assert!(Arc::ptr_eq(&before, &h.media(&key).unwrap().1));
    bytes[40] = 1;
    assert!(h.images(&cfg).parse(&bytes).is_none());
}
