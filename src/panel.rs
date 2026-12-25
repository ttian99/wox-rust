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
    indexed_at: Option<std::time::Instant>,
    everything: Option<bool>,
    work: Option<(i32, i32, usize)>,
    pointer: Option<isize>,
    hover: Option<usize>,
    wheel_delta: i32,
    clips: crate::clips::History,
    clips_dirty: bool,
    cfg: crate::config::Config,
    external: Vec<crate::tools::Row>,
    tools: Vec<Action>,
    overlay: Option<Overlay>,
    records: crate::records::Records,
    query: Query,
    idx: Index,
    rows_data: Vec<App>,
    files: Vec<String>,
    locked: bool,
    offline: bool,
    file_error: Option<i32>,
    pending: bool,
    deadline: Option<(u64, std::time::Instant)>,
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
    fn entering_args(&self) -> bool {
        self.overlay
            .as_ref()
            .is_some_and(|o| matches!(o.actions.as_slice(), [Action::RunArgs(_)]))
    }
    fn home_rows(&self) -> Vec<crate::tools::Row> {
        let mut seen = std::collections::HashSet::new();
        let mut rows = Vec::new();
        let mut recent = self
            .records
            .launches
            .iter()
            .filter(|_| !self.records.disabled);
        let mut favorites = self.records.favorites.iter();
        loop {
            let pair = [recent.next().map(|(id, name)| (id, name)), favorites.next()];
            if pair.iter().all(Option::is_none) {
                break;
            }
            for (id, name) in pair.into_iter().flatten() {
                if self.records.is_hidden(id) || !seen.insert(id.to_lowercase()) {
                    continue;
                }
                let favorite = self.records.favorites.contains_key(id);
                let tag = match (favorite, self.cfg.english) {
                    (true, true) => "Favorite",
                    (true, false) => "收藏",
                    (false, true) => "Recent",
                    (false, false) => "最近",
                };
                let app = App {
                    name: name.clone(),
                    id: id.clone(),
                    alias: String::new(),
                    source: if id.starts_with("shell:AppsFolder\\") {
                        Source::Packaged
                    } else {
                        Source::File
                    },
                };
                rows.push((name.clone(), format!("{tag}  ·  {id}"), Action::Open(app)));
                if rows.len() >= self.cfg.rows * 4 {
                    return rows;
                }
            }
        }
        rows
    }
    fn saved(&self, term: &str) -> Vec<crate::tools::Row> {
        let frequent = term.starts_with('*');
        let filter = term.trim_start_matches('*').trim().to_lowercase();
        let mut apps: Vec<_> = if frequent {
            self.idx
                .apps
                .iter()
                .filter(|a| self.records.counts.contains_key(&a.id))
                .cloned()
                .collect()
        } else {
            self.records
                .favorites
                .iter()
                .map(|(id, name)| App {
                    name: name.clone(),
                    id: id.clone(),
                    alias: String::new(),
                    source: if id.starts_with("shell:AppsFolder\\") {
                        Source::Packaged
                    } else {
                        Source::File
                    },
                })
                .collect()
        };
        apps.retain(|a| !self.records.is_hidden(&a.id));
        apps.retain(|a| {
            a.name.to_lowercase().contains(&filter) || a.id.to_lowercase().contains(&filter)
        });
        apps.sort_by_key(|a| {
            std::cmp::Reverse(self.records.counts.get(&a.id).copied().unwrap_or(0))
        });
        if apps.is_empty() {
            return vec![(
                "暂无匹配 · No matches".into(),
                "b 收藏 / Favorites  ·  b * 常用 / Frequent".into(),
                Action::Ignore,
            )];
        }
        apps.into_iter()
            .map(|a| (a.name.clone(), a.id.clone(), Action::Open(a)))
            .collect()
    }
    fn search(&mut self) {
        self.hover = None;
        if let Some(o) = &self.overlay {
            if let [Action::RunArgs(app)] = o.actions.as_slice() {
                self.selected = 0;
                self.top = 0;
                self.hits = vec![Hit {
                    index: 0,
                    score: 0,
                    marks: vec![],
                }];
                self.rows_data = vec![App {
                    name: format!("{}  ·  输入启动参数 / Arguments", app.name),
                    id: app.id.clone(),
                    source: app.source.clone(),
                    alias: String::new(),
                }];
                return;
            }
            self.rows_data = o.entries.clone();
            self.hits = Index::new(o.entries.clone(), false).find_or_all(&self.query.raw);
            self.selected = 0;
            self.top = 0;
            return;
        }
        self.tools.clear();
        if crate::core::arguments(&self.query.raw, ":clip").is_some()
            && self.clips.expire(self.cfg.clip_minutes)
        {
            self.save_clips();
        }
        let q = self.query.raw.trim();
        let rows = if let Some(term) = crate::core::arguments(q, ":plug") {
            if self.external.is_empty() {
                crate::plugins::rows(&self.cfg.plugins, term)
            } else {
                self.external.clone()
            }
        } else if crate::core::arguments(q, ":dir").is_some() {
            if self.external.is_empty() {
                vec![(
                    "读取常用目录 / Loading folders…".into(),
                    "cd @work".into(),
                    Action::Ignore,
                )]
            } else {
                self.external.clone()
            }
        } else if crate::core::arguments(q, ":bm").is_some() {
            if !self.cfg.links {
                vec![(
                    "链接已关闭 / Links disabled".into(),
                    "设置 → 搜索来源 / Settings → Sources".into(),
                    Action::Ignore,
                )]
            } else if self.external.is_empty() {
                vec![(
                    "读取书签 / Loading bookmarks…".into(),
                    "Chrome · Edge".into(),
                    Action::Ignore,
                )]
            } else {
                self.external.clone()
            }
        } else if q.is_empty() {
            self.home_rows()
        } else if let Some(filter) = crate::core::arguments(q, ":hidden") {
            let filter = filter.trim().to_lowercase();
            let mut rows: Vec<_> = self
                .records
                .hidden
                .iter()
                .filter(|(id, name)| id.contains(&filter) || name.to_lowercase().contains(&filter))
                .map(|(id, name)| {
                    (
                        format!("恢复 / Restore · {name}"),
                        id.clone(),
                        Action::Unhide(id.clone()),
                    )
                })
                .collect();
            if rows.is_empty() {
                rows.push((
                    "没有隐藏项 / No hidden matches".into(),
                    String::new(),
                    Action::Ignore,
                ));
            }
            rows
        } else if let Some(filter) = crate::core::arguments(q, ":clip") {
            self.clips.rows(filter, self.cfg.clips)
        } else if q.eq_ignore_ascii_case("b") || q.starts_with("b ") || q.starts_with("B ") {
            self.saved(q[1..].trim())
        } else if crate::worker::navigation(&self.query.raw).is_some() {
            let mut entries: Vec<_> = self
                .files
                .iter()
                .map(|id| {
                    let name = std::path::Path::new(id)
                        .file_name()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_else(|| id.clone());
                    (
                        name.clone(),
                        format!("{id}  ·  Ctrl+→ 浏览"),
                        Action::Open(App {
                            name,
                            id: id.clone(),
                            alias: String::new(),
                            source: Source::File,
                        }),
                    )
                })
                .collect();
            if entries.is_empty() {
                entries.push((
                    "目录导航 / Folders".into(),
                    if self.offline {
                        "目录不可访问"
                    } else if self.pending {
                        "正在读取…"
                    } else {
                        "cd C:\\  ·  Ctrl+↑ 上级  ·  无匹配目录"
                    }
                    .into(),
                    Action::Ignore,
                ))
            }
            entries
        } else {
            crate::tools::route(&self.query.raw, &self.cfg)
        };
        if !rows.is_empty() {
            self.hits.clear();
            self.rows_data.clear();
            self.selected = 0;
            self.top = 0;
            for (index, (name, id, action)) in rows.into_iter().enumerate() {
                let marks = file_marks(
                    &name,
                    q.split_once(char::is_whitespace)
                        .map_or(q, |(_, tail)| tail),
                );
                self.tools.push(action);
                self.rows_data.push(App {
                    name,
                    id,
                    alias: String::new(),
                    source: Source::File,
                });
                self.hits.push(Hit {
                    index,
                    score: 0,
                    marks,
                });
            }
            return;
        }
        let old = if self.locked {
            self.hits
                .get(self.selected)
                .map(|h| self.rows_data[h.index].id.clone())
        } else {
            None
        };
        self.rows_data.clear();
        self.hits = if self.cfg.programs && !crate::filters::explicit(q) {
            crate::worker::guarded(|| self.idx.candidates(&self.query.raw)).unwrap_or_default()
        } else {
            vec![]
        };
        let programs = &self.idx.apps;
        let mut files = Vec::with_capacity(self.files.len());
        let q = self.query.raw.trim();
        // Only absolute local paths participate in ordinary search. Commands stay behind @.
        if !self.cfg.aliases.is_empty()
            && self.cfg.programs
            && !crate::filters::explicit(q)
            && let Ok(aliases) = crate::tools::aliases(&self.cfg.aliases)
            && let Some(id) = aliases.get(&q.to_lowercase())
            && std::path::Path::new(id).is_absolute()
            && !id.starts_with(['\\', '/'])
        {
            if let Some(hit) = self
                .hits
                .iter_mut()
                .find(|hit| programs[hit.index].id.eq_ignore_ascii_case(id))
            {
                hit.score = 1200;
            } else {
                self.hits.push(Hit {
                    index: programs.len(),
                    marks: vec![],
                    score: 1200,
                });
                files.push(App {
                    name: std::path::Path::new(id)
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned(),
                    id: id.to_string(),
                    alias: String::new(),
                    source: Source::File,
                });
            }
        }
        for (n, id) in self.files.iter().enumerate() {
            let name = std::path::Path::new(id)
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let marks = file_marks(&name, q);
            let score = if name.eq_ignore_ascii_case(q) {
                850
            } else {
                300
            } - n as i32;
            self.hits.push(Hit {
                index: programs.len() + files.len(),
                marks,
                score,
            });
            files.push(App {
                name,
                id: id.clone(),
                source: Source::File,
                alias: String::new(),
            });
        }
        let app = |i: usize| {
            if i < programs.len() {
                &programs[i]
            } else {
                &files[i - programs.len()]
            }
        };
        self.hits
            .retain(|h| !self.records.is_hidden(&app(h.index).id));
        let pin = self.records.pins.get(&crate::records::keyword(q));
        let sorted = sorted_query(q);
        let preferred = self.records.preferred(q);
        for hit in &mut self.hits {
            if sorted {
                hit.score = -(hit.index as i32);
                continue;
            }
            let id = &app(hit.index).id;
            let count = self.records.counts.get(id).copied().unwrap_or_default();
            if !self.records.disabled && count > 0 {
                hit.score += usage_bonus(count, app(hit.index).source != Source::File);
                if let Some(pos) = self
                    .records
                    .launches
                    .iter()
                    .position(|(recent, _)| recent == id)
                {
                    hit.score += 40 - 2 * pos as i32;
                }
            }
            if preferred == Some(id) {
                hit.score += 65;
            }
            if pin == Some(id) {
                hit.score = 10000
            }
        }
        let rank = |h: &Hit| (-h.score, h.index);
        // Compare after scoring so an explicit pin wins over another source.
        if !files.is_empty() || self.idx.has_duplicates {
            let mut winners = std::collections::HashMap::with_capacity(self.hits.len());
            for h in &self.hits {
                let key = crate::search::identity(app(h.index));
                let priority = (old.as_ref() != Some(&app(h.index).id), rank(h));
                let best = winners.entry(key).or_insert(priority);
                *best = priority.min(*best);
            }
            if winners.len() != self.hits.len() {
                let keep: std::collections::HashSet<_> =
                    winners.values().map(|(_, (_, index))| *index).collect();
                self.hits.retain(|h| keep.contains(&h.index));
            }
        }
        let limit = self.cfg.rows * 4;
        if old.is_none() && self.hits.len() > limit {
            self.hits.select_nth_unstable_by_key(limit, rank);
            self.hits.truncate(limit);
        }
        self.hits.sort_unstable_by_key(rank);
        self.selected = 0;
        self.top = 0;
        if let Some(id) = old {
            if let Some(n) = self.hits.iter().position(|h| app(h.index).id == id) {
                if n >= self.cfg.rows * 4 {
                    let hit = self.hits.remove(n);
                    self.hits.insert(self.cfg.rows * 4 - 1, hit)
                }
                self.selected = n.min(self.cfg.rows * 4 - 1);
                self.top = self.selected.saturating_sub(self.rows() - 1);
            } else {
                self.error = "目标已变化，请重新输入".into();
                self.hits.clear()
            }
        }
        self.hits.truncate(limit);
        for hit in &mut self.hits {
            self.rows_data.push(app(hit.index).clone());
            hit.index = self.rows_data.len() - 1;
        }
    }
    fn expire_lookup(&mut self, now: std::time::Instant) -> bool {
        let Some((seq, limit)) = self.deadline else {
            return false;
        };
        if now < limit {
            return false;
        }
        self.deadline = None;
        if !self.pending || !self.query.current(seq) || self.overlay.is_some() {
            return false;
        }
        self.accept(seq, Err(25));
        self.query.seq = self.query.seq.wrapping_add(1);
        true
    }
    fn accept(&mut self, seq: u64, result: Result<Vec<String>, i32>) {
        if self.overlay.is_some() || !self.query.current(seq) {
            return;
        }
        self.pending = false;
        self.deadline = None;
        if crate::worker::navigation(&self.query.raw).is_none() {
            self.everything = Some(result.is_ok());
        }
        self.file_error = result.as_ref().err().copied();
        self.offline = result.is_err();
        self.files = result.unwrap_or_default();
        self.search()
    }
    fn divider(&self) -> i32 {
        if self.hits.is_empty()
            && self.error.is_empty()
            && self.overlay.is_none()
            && !self.busy
            && self.query.raw.trim().is_empty()
        {
            54
        } else {
            63 + 50 * self.rows() as i32
        }
    }
    fn rows(&self) -> usize {
        self.hits
            .len()
            .clamp(1, self.cfg.rows.min(self.work.map_or(usize::MAX, |w| w.2)))
    }
}
impl Panel {
    fn save_clips(&mut self) {
        self.clips_dirty = false;
        if self.cfg.clip_store
            && self.cfg.clips
            && self.clips.store(&crate::worker::home()).is_err()
        {
            self.clips_dirty = true;
            self.error = "剪贴板保存失败 / Clipboard storage failed".into();
        }
    }
}
pub unsafe fn clip_expire(h: HWND) {
    let changed = PANEL.with_borrow_mut(|p| {
        if !p.cfg.clips || !p.clips.expire(p.cfg.clip_minutes) {
            return false;
        }
        p.save_clips();
        let raw = p.overlay.as_ref().map_or(&p.query.raw, |o| &o.raw);
        if crate::core::arguments(raw, ":clip").is_none() {
            return false;
        }
        if p.overlay.is_none() {
            p.search();
        }
        true
    });
    if changed && !back(h) {
        refresh(h);
    }
}
pub fn flush_clips() {
    PANEL.with_borrow_mut(|p| {
        if p.clips_dirty {
            p.save_clips();
        }
    });
}
pub fn clip_update(h: HWND) {
    if PANEL.with_borrow(|p| p.cfg.clips) {
        if let Some(text) =
            crate::clips::current(h, &PANEL.with_borrow(|p| p.cfg.clip_exclude.clone()))
        {
            PANEL.with_borrow_mut(|p| {
                p.clips.push_with_limit(text, p.cfg.clip_limit);
                // Bound the wait from the first copy even during a continuous burst.
                if p.cfg.clip_store && !p.clips_dirty {
                    p.clips_dirty = true;
                    if unsafe { SetTimer(h, 93, 250, None) } == 0 {
                        p.save_clips();
                    }
                }
            });
        }
    }
}
pub unsafe fn init(h: HWND) {
    let addr = h as usize;
    PANEL.with_borrow_mut(|p| {
        let dir = crate::worker::home();
        let _ = std::fs::create_dir_all(&dir);
        match rusqlite::Connection::open(dir.join("records.sqlite"))
            .and_then(crate::records::Records::load)
        {
            Ok(r) => p.records = r,
            Err(_) => p.records.disabled = true,
        };
        p.cfg = crate::config::Config::load(&dir);
        if p.cfg.clips && !p.clips.listen(h, true) {
            p.cfg.clips = false;
            p.error = "无法监听剪贴板".into();
        }
        if p.cfg.clips && p.cfg.clip_store {
            match crate::clips::History::load(&dir) {
                Ok(history) => {
                    p.clips = history;
                    p.clips.trim(p.cfg.clip_limit);
                    if p.clips.expire(p.cfg.clip_minutes) {
                        p.save_clips();
                    }
                }
                Err(_) => {
                    p.cfg.clip_store = false;
                    p.error = "剪贴板解密失败，已暂停保存 / Decryption failed".into();
                }
            }
        }
        p.pinyin = p.cfg.pinyin;
        p.busy = true;
        p.worker = Some(Worker::start(move || {
            PostMessageW(addr as _, READY, 0, 0);
        }));
    })
}
const FOOTER: i32 = 26;
fn capacity(space: i32, dpi: i32) -> usize {
    ((space * 96 / dpi.max(1) - 63 - FOOTER) / 50).max(1) as usize
}
#[test]
fn compact_idle_panel() {
    let mut p = Panel::default();
    assert_eq!(p.divider() + FOOTER, 80);
    p.busy = true;
    assert_eq!(p.divider() + FOOTER, 139);
    p.busy = false;
    p.error = "error".into();
    assert_eq!(p.divider(), 113);
    p.error.clear();
    p.query.update("missing", &[]);
    assert_eq!(p.divider(), 113);
}
pub fn work_area(top: i32, bottom: i32, dpi: i32) {
    PANEL.with_borrow_mut(|p| {
        p.work = Some((top, bottom, capacity(bottom - top, dpi)));
        p.top = p
            .top
            .min(p.selected)
            .max(p.selected.saturating_sub(p.rows() - 1))
            .min(p.hits.len().saturating_sub(p.rows()));
    });
}
#[test]
fn compact_screen() {
    assert_eq!(capacity(600, 192), 4);
    assert_eq!(capacity(200, 192), 1);
    let mut p = Panel {
        work: Some((-600, 0, 2)),
        ..Default::default()
    };
    p.hits = (0..8)
        .map(|index| Hit {
            index,
            score: 0,
            marks: vec![],
        })
        .collect();
    p.navigate(3);
    assert_eq!(p.row_at(110), Some(3));
    assert_eq!(p.shortcut_row(49), Some(2));
    assert_eq!(p.shortcut_row(57), None);
    assert_eq!(p.row_at(160), None);
}
pub unsafe fn height(d: i32) -> i32 {
    PANEL.with_borrow(|p| {
        ((p.divider() + if p.cfg.footer { FOOTER } else { 0 }) * d / 96)
            .min(p.work.map_or(i32::MAX, |w| w.1 - w.0))
    })
}
unsafe fn refresh(h: HWND) {
    let edit = GetDlgItem(h, 100);
    if !edit.is_null() && GetWindowTextLengthW(edit) == 0 {
        InvalidateRect(edit, std::ptr::null(), 1);
    }
    let mut rect = zeroed();
    GetWindowRect(h, &mut rect);
    let size = height(GetDpiForWindow(h) as i32);
    if size != rect.bottom - rect.top && rect.right > rect.left {
        SetWindowPos(
            h,
            null_mut(),
            rect.left,
            PANEL.with_borrow(|p| {
                p.work
                    .map_or(rect.top, |w| rect.top.min(w.1 - size).max(w.0))
            }),
            rect.right - rect.left,
            size,
            SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOCOPYBITS,
        );
    }
    InvalidateRect(h, std::ptr::null(), 1);
}
fn command_width(query: &str) -> String {
    let s = query.trim_start();
    let Some(rest) = s.strip_prefix(['：', ':']) else {
        return query.into();
    };
    let mut out = String::from(":");
    for (i, c) in rest.char_indices() {
        if c.is_whitespace() {
            out.push(' ');
            out.push_str(&rest[i + c.len_utf8()..]);
            break;
        }
        out.push(if ('！'..='～').contains(&c) {
            char::from_u32(c as u32 - 0xfee0).unwrap()
        } else {
            c
        });
    }
    out
}
#[test]
fn ime_commands() {
    for (a, b) in [
        ("：", ":"),
        (" ：ｔｅｘｔ　b64 中文：Ａ📁", ":text b64 中文：Ａ📁"),
        ("报告：测试", "报告：测试"),
        (":plug echo Ａ：", ":plug echo Ａ："),
        ("：设置", ":设置"),
    ] {
        assert_eq!(command_width(a), b);
    }
}
pub unsafe fn changed(h: HWND) {
    let mut s = [0u16; 1025];
    let n = GetWindowTextW(GetDlgItem(h, 100), s.as_mut_ptr(), 1025);
    PANEL.with_borrow_mut(|p| {
        p.error.clear();
        p.files.clear();
        p.external.clear();
        p.locked = false;
        p.file_error = None;
        p.offline = false;
        let mut query = String::from_utf16_lossy(&s[..n as usize]);
        // Never rewrite filenames, arguments, clipboard text or overlay filters.
        if p.overlay.is_none() && query.trim_start().starts_with(['：', ':']) {
            query = command_width(&query);
        }
        if p.overlay.is_none() {
            if let Some(path) =
                crate::worker::navigation(&query).and_then(|s| crate::tools::expand_path(s, &p.cfg))
            {
                query = format!("cd {path}")
            }
        }
        p.query.update(&query, &[]);
        let navigating = crate::worker::navigation(&p.query.raw).is_some() && p.overlay.is_none();
        p.pending = navigating;
        p.search();
        p.pending = navigating
            || (p.overlay.is_none() && crate::core::arguments(&p.query.raw, ":dir").is_some())
            || (p.overlay.is_none()
                && p.cfg.links
                && crate::core::arguments(&p.query.raw, ":bm").is_some())
            || p.cfg.files
                && p.tools.is_empty()
                && p.overlay.is_none()
                && !p.query.raw.trim().is_empty();
        KillTimer(h, 94);
        p.deadline = None;
        if p.pending {
            if !navigating
                && ![":bm", ":dir"]
                    .iter()
                    .any(|key| crate::core::arguments(&p.query.raw, key).is_some())
            {
                p.deadline = Some((
                    p.query.seq,
                    std::time::Instant::now() + std::time::Duration::from_millis(1200),
                ));
                SetTimer(h, 94, 1200, None);
            }
            if let Some(w) = &p.worker {
                let request = p.query.raw.clone();
                let _ = w.files.send((p.query.seq, request));
            }
        }
    });
    refresh(h)
}
pub unsafe fn lookup_timer(h: HWND) {
    KillTimer(h, 94);
    let expired = PANEL.with_borrow_mut(|p| {
        let now = std::time::Instant::now();
        let expired = p.expire_lookup(now);
        if let Some((_, deadline)) = p.deadline {
            SetTimer(
                h,
                94,
                deadline.saturating_duration_since(now).as_millis().max(1) as u32,
                None,
            );
        }
        expired
    });
    if expired {
        refresh(h)
    }
}
pub unsafe fn ready(h: HWND) {
    let dirty = PANEL.with_borrow_mut(|p| {
        let mut dirty = false;
        while let Some(event) = p.worker.as_ref().and_then(|w| w.rx.try_recv().ok()) {
            // Stale replies must not repaint a newer result list.
            match &event {
                Event::Rows(seq, _) | Event::Files(seq, _)
                    if !p.query.current(*seq) || p.overlay.is_some() =>
                {
                    continue;
                }
                _ => {}
            }
            // Cache negative results without redrawing the same fallback glyph.
            if let Event::Icon(id, size, icon) = event {
                dirty |= icon.0 != 0;
                p.worker.as_mut().unwrap().insert(id, size, icon);
                continue;
            }
            dirty = true;
            match event {
                Event::Rows(seq, rows) => {
                    if p.query.current(seq) && p.overlay.is_none() {
                        p.pending = false;
                        p.external = rows;
                        p.search();
                    }
                }
                Event::Files(seq, result) => {
                    KillTimer(h, 94);
                    if !p.expire_lookup(std::time::Instant::now()) {
                        p.accept(seq, result);
                    }
                }
                Event::Icon(..) => unreachable!(),
                Event::Done(ok) => {
                    if ok {
                        p.indexed_at = Some(std::time::Instant::now());
                    }
                    p.busy = false;
                    if !ok {
                        p.error = "索引更新失败 · F5 重试".into()
                    }
                }
                Event::Snapshot(items) => {
                    if p.error == "索引更新失败 · F5 重试" {
                        p.error.clear()
                    }
                    p.idx = Index::new(items, p.pinyin);
                    if p.overlay.is_none() {
                        p.search();
                    }
                }
            }
        }
        dirty
    });
    if dirty {
        refresh(h)
    }
}
// Preserve the original file cap. Give frequent programs diminishing returns.
fn sorted_query(q: &str) -> bool {
    crate::filters::native(q).is_some()
        || crate::filters::request(q)
            .and_then(|term| crate::filters::plan(term).ok()?.1)
            .is_some()
}
fn usage_bonus(count: i32, program: bool) -> i32 {
    let n = count.max(0);
    if !program {
        return n.min(6) * 5;
    }
    n.min(5) * 5 + (n - 5).clamp(0, 15) * 2 + (n - 20).clamp(0, 100) / 5
}
#[test]
fn bounded_usage() {
    assert_eq!(usage_bonus(0, true), 0);
    assert!(usage_bonus(40, true) > usage_bonus(10, true));
    assert_eq!(usage_bonus(i32::MAX, true), 75);
    assert_eq!(usage_bonus(100, false), 30);
}
fn file_marks(name: &str, q: &str) -> Vec<usize> {
    let mut marks = vec![];
    let lower = name.to_lowercase();
    let map: Vec<_> = name
        .chars()
        .enumerate()
        .flat_map(|(i, c)| c.to_lowercase().map(move |_| i))
        .collect();
    for word in q.split_whitespace() {
        let needle = word.to_lowercase();
        for (at, _) in lower.match_indices(&needle) {
            let i = lower[..at].chars().count();
            marks.extend_from_slice(&map[i..i + needle.chars().count()]);
        }
    }
    marks.sort_unstable();
    marks.dedup();
    marks
}
#[test]
fn file_highlight() {
    assert_eq!(
        file_marks("📚计划ABCabc.pdf", "计划 Ab"),
        [1, 2, 3, 4, 6, 7]
    );
}
struct Font(HFONT);
impl Drop for Font {
    fn drop(&mut self) {
        unsafe {
            DeleteObject(self.0);
        }
    }
}
// Only used by immediate-mode drawing. Edit controls own their own fonts.
thread_local! {static FONTS:RefCell<Vec<(i32,bool,Font)>>=const{RefCell::new(Vec::new())};}
pub fn release_fonts() {
    FONTS.with_borrow_mut(Vec::clear);
}
unsafe fn draw_font(size: i32, symbol: bool) -> HFONT {
    FONTS.with_borrow_mut(|fonts| {
        if let Some((_, _, font)) = fonts.iter().find(|(s, g, _)| *s == size && *g == symbol) {
            return font.0;
        }
        let face = if symbol {
            w!("Segoe MDL2 Assets")
        } else {
            w!("Microsoft YaHei UI")
        };
        let font = CreateFontW(-size, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, face);
        if !font.is_null() {
            if fonts.len() >= 12 {
                fonts.remove(0);
            }
            fonts.push((size, symbol, Font(font)));
        }
        font
    })
}
// Clip explicitly instead of using DrawTextW's end-ellipsis path on shell filenames.
fn utf16_boundary(text: &[u16], limit: usize) -> usize {
    let end = limit.min(text.len());
    if end > 0 && (0xd800..=0xdbff).contains(&text[end - 1]) {
        end - 1
    } else {
        end
    }
}
fn marked_runs<'a>(
    s: &'a str,
    marks: &'a [usize],
    end: usize,
) -> impl Iterator<Item = std::ops::Range<usize>> + 'a {
    let mut chars = s.chars().enumerate().peekable();
    let mut marked = marks.iter().copied().peekable();
    let mut offset = 0;
    std::iter::from_fn(move || {
        while marked.peek().is_some() {
            let (i, ch) = chars.next()?;
            let start = offset;
            offset += ch.len_utf16();
            if offset > end {
                return None;
            }
            if marked.peek() != Some(&i) {
                continue;
            }
            marked.next();
            while let Some(&(i, ch)) = chars.peek() {
                if marked.peek() != Some(&i) || offset + ch.len_utf16() > end {
                    break;
                }
                chars.next();
                marked.next();
                offset += ch.len_utf16();
            }
            return Some(start..offset);
        }
        None
    })
}
#[test]
fn highlight_runs() {
    let text = "文📁件：test";
    assert_eq!(
        marked_runs(text, &[0, 1, 2, 4, 5, 6], 7).collect::<Vec<_>>(),
        [0..4, 5..7]
    );
    assert_eq!(marked_runs(text, &[0, 1], 2).next(), Some(0..1));
}
// Keep the filename and nearest directory before sacrificing the root.
fn short_path(s: &str, fits: impl Fn(&str) -> bool) -> std::borrow::Cow<'_, str> {
    use std::borrow::Cow;
    if !std::path::Path::new(s).is_absolute() || fits(s) {
        return Cow::Borrowed(s);
    }
    let trimmed = s.trim_end_matches(['\\', '/']);
    let Some((parent, name)) = trimmed.rsplit_once(['\\', '/']) else {
        return Cow::Borrowed(s);
    };
    let dir = parent.rsplit(['\\', '/']).next().unwrap_or_default();
    let root = s.split(['\\', '/']).next().unwrap_or_default();
    if !dir.is_empty() && dir != root {
        let tail = format!(r"…\{dir}\{name}");
        if !root.is_empty() {
            let rooted = format!(r"{root}\{tail}");
            if fits(&rooted) {
                return Cow::Owned(rooted);
            }
        }
        if fits(&tail) {
            return Cow::Owned(tail);
        }
    }
    let tail = format!(r"…\{name}");
    if fits(&tail) {
        return Cow::Owned(tail);
    }
    Cow::Borrowed(name)
}
#[test]
fn compact_paths() {
    let path = r"C:\long-folder\工作\📁.txt";
    assert_eq!(
        short_path(path, |s| s.chars().count() <= 13),
        r"C:\…\工作\📁.txt"
    );
    assert_eq!(short_path(path, |s| s.chars().count() <= 7), r"…\📁.txt");
    assert_eq!(
        short_path("https://example.org", |_| false),
        "https://example.org"
    );
}
unsafe fn line(dc: HDC, rect: RECT, size: i32, color: u32, s: &str, marks: &[usize]) {
    draw_text(dc, rect, size, color, s, marks, crate::ui::colors().accent)
}
unsafe fn draw_text(
    dc: HDC,
    mut rect: RECT,
    size: i32,
    color: u32,
    s: &str,
    marks: &[usize],
    accent: u32,
) {
    let width = rect.right - rect.left;
    if s.is_empty() || width <= 0 || rect.top >= rect.bottom {
        return;
    }
    let old = SelectObject(dc, draw_font(size, false));
    let mut text: Vec<u16> = s.encode_utf16().take(8192).collect();
    let cap = utf16_boundary(&text, 8191);
    let mut fit = 0;
    let mut bounds = zeroed();
    let mut advances = vec![0; cap + 1];
    if GetTextExtentExPointW(
        dc,
        text.as_ptr(),
        cap as i32,
        width,
        &mut fit,
        advances[1..].as_mut_ptr(),
        &mut bounds,
    ) == 0
    {
        SelectObject(dc, old);
        return;
    }
    rect.top += ((rect.bottom - rect.top - bounds.cy) / 2).max(0);
    let mut end = utf16_boundary(&text[..cap], fit.max(0) as usize);
    if end < text.len() {
        let mut ellipsis = zeroed();
        GetTextExtentPoint32W(dc, w!("…"), 1, &mut ellipsis);
        while end > 0 && advances[end] + ellipsis.cx > width {
            end = utf16_boundary(&text, end - 1);
        }
        text.truncate(end);
        text.push('…' as u16);
    }
    SetTextColor(dc, color);
    ExtTextOutW(
        dc,
        rect.left,
        rect.top,
        ETO_CLIPPED,
        &rect,
        text.as_ptr(),
        text.len() as _,
        std::ptr::null(),
    );
    if !marks.is_empty() {
        SetTextColor(dc, accent);
        for run in marked_runs(s, marks, end) {
            let left = rect.left + advances[run.start];
            ExtTextOutW(
                dc,
                left,
                rect.top,
                ETO_CLIPPED,
                &rect,
                text[run.start..].as_ptr(),
                run.len() as _,
                std::ptr::null(),
            );
        }
    }
    SelectObject(dc, old);
}
#[test]
fn truncate_unicode() {
    let text: Vec<_> = "报告：📁文档".encode_utf16().collect();
    assert_eq!(utf16_boundary(&text, 4), 3);
    assert_eq!(utf16_boundary(&text, 5), 5);
    assert_eq!(utf16_boundary(&text, 0), 0);
}
fn symbol(action: Option<&Action>, q: &str, file: bool) -> u16 {
    match action {
        Some(Action::Switch(_)) => 0xe7f4,
        Some(Action::Elevate(_)) => 0xea18,
        Some(Action::Settings | Action::SystemPage(_)) => 0xe713,
        Some(Action::Exit) => 0xe7e8,
        Some(Action::Rebuild) => 0xe72c,
        Some(Action::Browse(_)) => 0xe774,
        Some(Action::Cmd(..)) => 0xe756,
        Some(Action::Favorite(_)) => 0xe734,
        Some(Action::Pin(_)) => 0xe718,
        Some(Action::Copy(_)) => 0xe8c8,
        Some(Action::Locate(_)) => 0xe8b7,
        Some(Action::Restore(prefix)) if crate::core::arguments(q, ":").is_some() => {
            match prefix.trim() {
                "@" => 0xe756,
                "cd" => 0xe8b7,
                "b" => 0xe734,
                "b *" => 0xe823,
                ":clip" => 0xe77f,
                ":file" => 0xe71c,
                ":win" => 0xe7f4,
                ":set" => 0xe713,
                ":dir" => 0xe8b7,
                ":bm" => 0xe734,
                ":sys" => 0xe713,
                _ => 0xe71d,
            }
        }
        Some(Action::Restore(_)) => 0xe823,
        Some(Action::Text(_)) if q.starts_with(":clip") => 0xe77f,
        Some(Action::Text(_)) => 0xe8ef,
        _ if q.starts_with("cd ") => 0xe8b7,
        _ if file => 0xe8a5,
        _ => 0xe71d,
    }
}
pub fn edit_size() -> i32 {
    PANEL.with_borrow(|p| p.cfg.font)
}
unsafe fn glyph(dc: HDC, r: RECT, ch: u16, size: i32, accent: u32) {
    let old = SelectObject(dc, draw_font(size, true));
    let mut extent = zeroed();
    GetTextExtentPoint32W(dc, &ch, 1, &mut extent);
    SetTextColor(dc, accent);
    ExtTextOutW(
        dc,
        (r.left + r.right - extent.cx) / 2,
        (r.top + r.bottom - extent.cy) / 2,
        ETO_CLIPPED,
        &r,
        &ch,
        1,
        std::ptr::null(),
    );
    SelectObject(dc, old);
}
pub(crate) unsafe fn pill(dc: HDC, r: RECT, radius: i32, color: u32) {
    let old = SelectObject(dc, GetStockObject(DC_BRUSH));
    let pen = SelectObject(dc, GetStockObject(NULL_PEN));
    SetDCBrushColor(dc, color);
    RoundRect(dc, r.left, r.top, r.right, r.bottom, radius, radius);
    SelectObject(dc, pen);
    SelectObject(dc, old);
}
pub unsafe fn paint_placeholder(edit: HWND, dc: HDC) {
    PANEL.with_borrow(|p| {
        if p.overlay.is_some() {
            return;
        }
        let hint = if p.cfg.english {
            format!("Search {} apps, files and commands", p.idx.apps.len())
        } else {
            format!("搜索 {} 个程序、文件或快捷命令", p.idx.apps.len())
        };
        let mut rect = zeroed();
        GetClientRect(edit, &mut rect);
        let dpi = GetDpiForWindow(edit) as i32;
        rect.left = 4 * dpi / 96;
        rect.bottom = (p.cfg.font + 14) * dpi / 96;
        let saved = SaveDC(dc);
        SetBkMode(dc, TRANSPARENT as _);
        line(
            dc,
            rect,
            16 * dpi / 96,
            if crate::ui::colors().input != crate::ui::colors().bg {
                crate::ui::colors().query
            } else {
                crate::ui::colors().muted
            },
            &hint,
            &[],
        );
        RestoreDC(dc, saved);
    });
}
pub unsafe fn paint(h: HWND, dc: HDC) {
    let mut rc: RECT = zeroed();
    GetClientRect(h, &mut rc);
    let dpi = GetDpiForWindow(h) as i32;
    let scale = |n: i32| n * dpi / 96;
    SetBkMode(dc, TRANSPARENT as _);
    PANEL.with_borrow_mut(|p| {
        let box_at = |x, y, b| RECT {
            left: scale(x),
            top: scale(y),
            bottom: scale(b),
            right: rc.right - scale(14),
        };
        let colors = crate::ui::colors();
        if colors.input != colors.bg {
            SetDCBrushColor(dc, colors.input);
            FillRect(
                dc,
                &RECT {
                    left: scale(10),
                    top: scale(3),
                    right: rc.right - scale(10),
                    bottom: scale(52),
                },
                GetStockObject(DC_BRUSH),
            );
        }
        let footer = p.divider();
        SetDCBrushColor(dc, colors.edge);
        for pos in [54, footer]
            .into_iter()
            .take(if footer == 54 { 1 } else { 2 })
        {
            FillRect(
                dc,
                &RECT {
                    left: scale(16),
                    top: scale(pos),
                    right: rc.right - scale(16),
                    bottom: scale(pos) + 1,
                },
                GetStockObject(DC_BRUSH),
            );
        }
        if p.cfg.footer {
            let hint = if p.offline && !p.hits.is_empty() && p.overlay.is_none() {
                if p.cfg.english {
                    "Everything offline · Local results only"
                } else {
                    "Everything 离线 · 仅显示本地结果"
                }
            } else if p.pending && !p.hits.is_empty() && p.overlay.is_none() {
                if p.cfg.english {
                    "Searching files…"
                } else {
                    "文件搜索中…"
                }
            } else if p.entering_args() {
                "Enter  运行 / Run      Esc  取消 / Cancel"
            } else if p.overlay.is_none() && crate::core::arguments(&p.query.raw, ":").is_some() {
                if p.cfg.english {
                    ": space + keyword      Enter  Select      Esc  Hide"
                } else {
                    ": 空格 + 关键词筛选      Enter  进入      Esc  隐藏"
                }
            } else if p.overlay.is_none() && crate::core::arguments(&p.query.raw, ":clip").is_some()
            {
                if p.cfg.english {
                    "F3  Preview     Ctrl+Enter  Paste     Ctrl+D  Pin"
                } else {
                    "F3  预览      Ctrl+Enter  粘贴      Ctrl+D  置顶"
                }
            } else if p.overlay.is_some() {
                "Esc  返回 / Back    ·    Enter  确认 / Select"
            } else if !p.hits.is_empty()
                && matches!(
                    p.action(p.selected),
                    Some(Action::Open(_) | Action::Cmd(..))
                )
            {
                if p.cfg.english {
                    "Enter  Open      Ctrl+O  Actions"
                } else {
                    "Enter  打开      Ctrl+O  更多操作"
                }
            } else if p.cfg.english {
                ":  Commands      Ctrl+H  History"
            } else {
                ":  快捷入口      Ctrl+H  历史"
            };
            line(
                dc,
                RECT {
                    right: rc.right - scale(if p.hits.len() > 1 { 96 } else { 20 }),
                    ..box_at(22, footer + 1, footer + FOOTER)
                },
                scale(12),
                colors.muted,
                hint,
                &[],
            );
            if p.hits.len() > 1 && p.error.is_empty() {
                let count = format!("{} / {}", p.selected + 1, p.hits.len());
                line(
                    dc,
                    RECT {
                        left: rc.right - scale(82),
                        ..box_at(0, footer + 1, footer + FOOTER)
                    },
                    scale(11),
                    colors.muted,
                    &count,
                    &[],
                );
            }
        }
        if footer == 54 {
            return;
        }
        if !p.error.is_empty() || p.hits.is_empty() {
            let label = |cn, en| if p.cfg.english { en } else { cn };
            let (icon, note, detail) = if !p.error.is_empty() {
                (
                    0xe7ba,
                    p.error.as_str(),
                    label(
                        "请检查输入或目标后重试",
                        "Check the input or target and try again",
                    ),
                )
            } else if p.overlay.is_some() {
                (
                    0xe721,
                    label("无匹配记录", "No entries"),
                    label("按 Esc 返回", "Press Esc to go back"),
                )
            } else if p.busy {
                (
                    0xe895,
                    label("正在建立程序索引…", "Indexing apps…"),
                    label("完成后自动更新结果", "Results refresh automatically"),
                )
            } else if p.pending {
                (
                    0xe721,
                    label("正在搜索文件…", "Searching files…"),
                    label("可以继续输入", "Keep typing to refine your search"),
                )
            } else if p.offline {
                (
                    0xe7ba,
                    label("Everything 不可用", "Everything unavailable"),
                    match p.file_error {
                        Some(20 | 21) => label(
                            "请检查程序旁的 Everything64.dll",
                            "Check Everything64.dll next to the launcher",
                        ),
                        Some(25) => label(
                            "查询超时，请缩小搜索范围后重试",
                            "Query timed out. Narrow the search and retry",
                        ),
                        _ => label("请启动 Everything 后重新输入", "Start Everything and retry"),
                    },
                )
            } else {
                (
                    0xe721,
                    label("没有匹配结果", "No results"),
                    label(
                        "试试更短的关键词，或输入 : 查看命令",
                        "Try fewer words or type : for commands",
                    ),
                )
            };
            glyph(
                dc,
                RECT {
                    right: scale(54),
                    ..box_at(22, 60, 109)
                },
                icon,
                scale(21),
                colors.accent,
            );
            line(
                dc,
                box_at(66, 61, 86),
                scale(p.cfg.font),
                colors.text,
                note,
                &[],
            );
            line(
                dc,
                box_at(66, 86, 108),
                scale(p.cfg.path_font),
                colors.subtitle,
                detail,
                &[],
            );
            return;
        }
        for (i, hit) in p.hits.iter().enumerate().skip(p.top).take(p.rows()) {
            let y = 60 + 50 * (i - p.top) as i32;
            let selected = i == p.selected;
            let accent = if selected {
                colors.highlight
            } else {
                colors.accent
            };
            if p.hover == Some(i) && !selected {
                pill(
                    dc,
                    RECT {
                        left: scale(8),
                        right: rc.right - scale(8),
                        top: scale(y),
                        bottom: scale(y + 49),
                    },
                    scale(16),
                    colors.side,
                );
            }
            if i == p.selected {
                pill(
                    dc,
                    RECT {
                        left: scale(8),
                        top: scale(y),
                        right: rc.right - scale(8),
                        bottom: scale(y + 49),
                    },
                    scale(16),
                    colors.selection,
                );
                pill(
                    dc,
                    RECT {
                        left: scale(10),
                        top: scale(y + 12),
                        right: scale(14),
                        bottom: scale(y + 37),
                    },
                    scale(4),
                    accent,
                );
            }
            let app = &p.rows_data[hit.index];
            let action = if let Some(o) = &p.overlay {
                o.actions.get(hit.index)
            } else {
                p.tools.get(hit.index)
            };
            let target = match action {
                Some(Action::Open(target)) => Some(target),
                None => Some(app),
                _ => None,
            };
            let icon = target
                .and_then(|a| p.worker.as_mut().map(|w| w.icon(&a.id, scale(32))))
                .unwrap_or_default();
            if let Some(Action::Swatch(_, color)) = action {
                let mut rect = RECT {
                    left: scale(22),
                    right: scale(54),
                    top: scale(y + 9),
                    bottom: scale(y + 41),
                };
                pill(dc, rect, scale(9), accent);
                InflateRect(&mut rect, -scale(1), -scale(1));
                pill(dc, rect, scale(8), *color);
            } else if icon != 0 {
                DrawIconEx(
                    dc,
                    scale(22),
                    scale(y + 9),
                    icon as _,
                    scale(32),
                    scale(32),
                    0,
                    null_mut(),
                    DI_NORMAL,
                );
            } else {
                glyph(
                    dc,
                    RECT {
                        left: scale(22),
                        top: scale(y),
                        bottom: scale(y + 49),
                        right: scale(54),
                    },
                    symbol(action, &p.query.raw, app.source == Source::File),
                    scale(22),
                    accent,
                );
            }
            let text_right = if i - p.top < 9 {
                let mut key = box_at(0, y + 12, y + 38);
                key.left = rc.right - scale(70);
                if i == p.selected {
                    pill(
                        dc,
                        RECT {
                            left: key.left - scale(7),
                            top: key.top + scale(2),
                            right: rc.right - scale(22),
                            bottom: key.bottom - scale(2),
                        },
                        scale(10),
                        colors.bg,
                    );
                }
                line(
                    dc,
                    key,
                    scale(13),
                    if i == p.selected {
                        colors.accent
                    } else {
                        colors.muted
                    },
                    &format!("Alt+{}", i - p.top + 1),
                    &[],
                );
                key.left - scale(8)
            } else {
                rc.right - scale(20)
            };
            draw_text(
                dc,
                RECT {
                    right: text_right,
                    ..box_at(66, y + 2, y + 26)
                },
                scale(p.cfg.font),
                if selected { colors.active } else { colors.text },
                &app.name,
                &hit.marks,
                accent,
            );
            let path_size = scale(p.cfg.path_font);
            let old = SelectObject(dc, draw_font(path_size, false));
            let subtitle = short_path(&app.id, |part| {
                let wide: Vec<_> = part.encode_utf16().take(8192).collect();
                let mut bounds = zeroed();
                GetTextExtentPoint32W(dc, wide.as_ptr(), wide.len() as i32, &mut bounds) != 0
                    && bounds.cx <= text_right - scale(66)
            });
            SelectObject(dc, old);
            line(
                dc,
                RECT {
                    right: text_right,
                    ..box_at(66, y + 26, y + 48)
                },
                scale(p.cfg.path_font),
                if selected && colors.active != colors.text {
                    colors.active
                } else {
                    colors.subtitle
                },
                &subtitle,
                &[],
            );
        }
    });
}
use crate::core::{Action, App, Source};
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::{Input::KeyboardAndMouse::*, Shell::ShellExecuteW};
impl Panel {
    fn navigate(&mut self, delta: isize) {
        self.hover = None;
        self.locked = true;
        self.selected = self
            .selected
            .saturating_add_signed(delta)
            .min(self.hits.len().saturating_sub(1));
        self.top = self
            .top
            .min(self.selected)
            .max(self.selected.saturating_sub(self.rows() - 1));
    }
    fn action(&self, n: usize) -> Option<Action> {
        if !self.error.is_empty() {
            return None;
        }
        let index = self.hits.get(n)?.index;
        if let Some(o) = &self.overlay {
            return o.actions.get(self.hits[n].index).cloned();
        }
        if !self.tools.is_empty() {
            return self.tools.get(self.hits[n].index).cloned();
        }
        Some(Action::Open(self.rows_data[index].clone()))
    }
}
fn open(app: &App) -> bool {
    if app.source == Source::Packaged {
        if !app.id.starts_with("shell:AppsFolder\\") || !app.id.contains('!') {
            return false;
        }
    } else {
        let path = std::path::Path::new(&app.id);
        if !path.is_absolute() || !path.exists() {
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
        Some(Action::Cmd(cmd, admin)) => {
            if crate::tools::command(&cmd, admin) {
                PANEL.with_borrow_mut(|p| p.overlay = None);
                input(h, "");
                ShowWindow(h, SW_HIDE);
            } else {
                failure()
            }
        }
        Some(Action::Switch(target)) => {
            if target.activate() {
                ShowWindow(h, SW_HIDE);
            } else {
                PANEL.with_borrow_mut(|p| {
                    p.error = "窗口已关闭或无法切换 / Window unavailable".into()
                })
            }
        }
        Some(Action::SystemPage(key)) => {
            let uri: Vec<_> = format!("ms-settings:{key}")
                .encode_utf16()
                .chain([0])
                .collect();
            if ShellExecuteW(
                h,
                w!("open"),
                uri.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                SW_SHOWNORMAL,
            ) as usize
                > 32
            {
                ShowWindow(h, SW_HIDE);
            } else {
                failure()
            }
        }
        Some(Action::Plugin(path, query)) => PANEL.with_borrow_mut(|p| {
            let sent = p.worker.as_ref().is_some_and(|w| {
                w.plugins
                    .try_send((
                        p.query.seq,
                        path.clone(),
                        query,
                        crate::plugins::generation(),
                        p.cfg.plugin_hashes.get(&path).cloned().unwrap_or_default(),
                    ))
                    .is_ok()
            });
            p.external = vec![(
                if sent {
                    "运行中 / Running…"
                } else {
                    "插件忙，请重试 / Busy"
                }
                .into(),
                ":plug".into(),
                Action::Ignore,
            )];
            p.search();
        }),
        Some(Action::Settings) => {
            PostMessageW(h, WM_APP + 3, 0, 0);
        }
        Some(Action::Exit) => {
            PostMessageW(h, WM_CLOSE, 0, 0);
        }
        Some(Action::Ignore) => (),
        Some(Action::Text(text) | Action::Swatch(text, _)) => {
            if clipboard(h, &text) {
                back(h);
                ShowWindow(h, SW_HIDE);
            } else {
                failure()
            }
        }
        Some(Action::Browse(url)) => {
            let wide: Vec<_> = url.encode_utf16().chain([0]).collect();
            if crate::tools::valid(&url)
                && ShellExecuteW(
                    h,
                    w!("open"),
                    wide.as_ptr(),
                    std::ptr::null(),
                    std::ptr::null(),
                    SW_SHOWNORMAL,
                ) as usize
                    > 32
            {
                ShowWindow(h, SW_HIDE);
            } else {
                failure()
            }
        }
        Some(Action::Restore(q)) => {
            PANEL.with_borrow_mut(|p| p.overlay = None);
            input(h, &q);
            if q == "@" || q.ends_with(" ") || crate::worker::navigation(&q).is_some() {
                SendMessageW(GetDlgItem(h, 100), 0xb1, q.encode_utf16().count(), -1);
            }
        }
        Some(Action::Preview(text)) => {
            let text: std::sync::Arc<str> = text.into();
            PANEL.with_borrow_mut(|p| {
                let raw = p
                    .overlay
                    .take()
                    .map_or_else(|| p.query.raw.clone(), |o| o.raw);
                let width = ((p.cfg.width - 130) / p.cfg.font.max(1)).max(8) as usize;
                let lines = crate::clips::preview(&text, width);
                let n = lines.len();
                let entries = lines
                    .into_iter()
                    .enumerate()
                    .map(|(i, name)| App {
                        name,
                        id: format!(
                            "{} / {n}   ·   Enter 复制全文 / Copy all   ·   Esc 返回",
                            i + 1
                        ),
                        source: Source::File,
                        alias: String::new(),
                    })
                    .collect();
                p.overlay = Some(Overlay {
                    raw,
                    entries,
                    files: vec![],
                    selected: String::new(),
                    actions: vec![Action::PreviewCopy(text); n],
                });
            });
            input(h, "");
        }
        Some(Action::PreviewCopy(text)) => {
            if clipboard(h, &text) {
                back(h);
                ShowWindow(h, SW_HIDE);
            } else {
                failure()
            }
        }
        Some(Action::Paste(text)) => {
            if let Some(target) = crate::ui::paste_target() {
                back(h);
                if !crate::ui::paste_text(h, target, &text) {
                    PANEL.with_borrow_mut(|p| {
                        p.error =
                            "无法粘贴，请按 Enter 复制 / Paste failed, press Enter to copy".into()
                    });
                    ShowWindow(h, SW_SHOW);
                }
            } else {
                failure()
            }
        }
        Some(Action::ClipEdit(text, remove)) => {
            let pos = PANEL.with_borrow(|p| p.selected);
            let ok = PANEL.with_borrow_mut(|p| {
                let ok = p.clips.edit(&text, remove, p.cfg.clip_limit);
                if ok {
                    p.save_clips();
                }
                ok
            });
            if !back(h) {
                PANEL.with_borrow_mut(|p| {
                    p.search();
                    if remove {
                        p.selected = pos.min(p.hits.len().saturating_sub(1));
                        p.top = p.selected.saturating_sub(p.rows().saturating_sub(1));
                    }
                })
            }
            refresh(h);
            if !ok {
                PANEL.with_borrow_mut(|p| p.error = "收藏已满或记录已变化 / Full or expired".into())
            }
        }
        Some(Action::Favorite(app)) => {
            PANEL.with_borrow_mut(|p| p.records.favorite(app.id, app.name));
            if !back(h) {
                PANEL.with_borrow_mut(|p| {
                    p.locked = false;
                    p.search()
                });
                refresh(h);
            }
        }
        Some(Action::Hide(app)) => {
            PANEL.with_borrow_mut(|p| p.records.hide(&app.id, Some(app.name)));
            back(h);
        }
        Some(Action::Unhide(id)) => {
            PANEL.with_borrow_mut(|p| {
                p.records.hide(&id, None);
                p.search();
            });
            refresh(h);
        }
        Some(Action::Pin(id)) => {
            PANEL.with_borrow_mut(|p| {
                if let Some(o) = &p.overlay {
                    p.records.pin(&o.raw, &id)
                }
            });
            back(h);
        }
        Some(Action::CopyFile(app)) => {
            if copy_file(&app.id).is_ok() {
                back(h);
                ShowWindow(h, SW_HIDE);
            } else {
                failure()
            }
        }
        Some(Action::Copy(app)) => {
            if copy(h, &app.id) {
                back(h);
                ShowWindow(h, SW_HIDE);
            } else {
                failure()
            }
        }
        Some(Action::Locate(app)) => {
            if locate(&app.id) {
                back(h);
                ShowWindow(h, SW_HIDE);
            } else {
                failure()
            }
        }
        Some(Action::PromptArgs(app)) => {
            PANEL.with_borrow_mut(|p| {
                if let Some(o) = p.overlay.as_mut() {
                    o.actions = vec![Action::RunArgs(app)]
                }
            });
            input(h, "");
        }
        Some(Action::RunArgs(app)) => {
            let params = PANEL.with_borrow(|p| p.query.raw.clone());
            if crate::program::launch(&app, Some(&params)) {
                ShowWindow(h, SW_HIDE);
            } else {
                failure()
            }
        }
        Some(Action::Elevate(app)) => {
            if crate::program::launch(&app, None) {
                back(h);
                ShowWindow(h, SW_HIDE);
            } else {
                PANEL.with_borrow_mut(|p| {
                    p.error = "已取消或无法以管理员身份启动 / Cancelled or unavailable".into()
                });
            }
        }
        Some(Action::Open(app)) => {
            if open(&app) {
                PANEL.with_borrow_mut(|p| {
                    let q = p.overlay.as_ref().map_or(&p.query.raw, |o| &o.raw);
                    p.records.launched(q, &app.id, &app.name)
                });
                back(h);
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
impl Panel {
    fn shortcut_row(&self, key: u16) -> Option<usize> {
        let offset = key.checked_sub(49)? as usize;
        (offset < 9 && offset < self.rows() && self.top + offset < self.hits.len())
            .then_some(self.top + offset)
    }
    fn row_at(&self, y: i32) -> Option<usize> {
        if y < 60 || !self.error.is_empty() {
            return None;
        }
        let row = (y as usize - 60) / 50;
        (row < self.rows() && self.top + row < self.hits.len()).then_some(self.top + row)
    }
    fn wheel(&mut self, delta: i32) -> bool {
        self.hover = None;
        self.wheel_delta += delta;
        let steps = self.wheel_delta / 120;
        self.wheel_delta %= 120;
        if steps == 0 || self.hits.is_empty() {
            return false;
        }
        let old = (self.selected, self.top);
        if self.hits.len() <= self.rows() {
            self.navigate(-steps as isize)
        } else {
            let offset = self.selected.saturating_sub(self.top);
            self.top = self
                .top
                .saturating_add_signed(-steps as isize)
                .min(self.hits.len() - self.rows());
            self.selected = self.top + offset;
            self.locked = true;
        }
        old != (self.selected, self.top)
    }
}
unsafe fn mouse_y(h: HWND, b: isize) -> i32 {
    (b >> 16) as i16 as i32 * 96 / GetDpiForWindow(h) as i32
}
pub unsafe fn leave(h: HWND) {
    if PANEL.with_borrow_mut(|p| {
        p.pointer = None;
        p.hover.take().is_some()
    }) {
        InvalidateRect(h, std::ptr::null(), 1);
    }
}
pub unsafe fn pointer(h: HWND, b: isize) {
    let changed = PANEL.with_borrow_mut(|p| {
        if p.pointer.replace(b) == Some(b) {
            return false;
        }
        let next = p.row_at(mouse_y(h, b));
        let changed = next != p.hover;
        p.hover = next;
        if changed && next.is_some() {
            TrackMouseEvent(&mut TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as _,
                dwFlags: TME_LEAVE,
                hwndTrack: h,
                dwHoverTime: 0,
            });
        }
        changed
    });
    if changed {
        InvalidateRect(h, std::ptr::null(), 1);
    }
}
pub unsafe fn wheel(h: HWND, a: usize) {
    if PANEL.with_borrow_mut(|p| p.wheel((a >> 16) as i16 as i32)) {
        InvalidateRect(h, std::ptr::null(), 1);
    }
}
thread_local! {
    static DRAG:RefCell<Option<(isize,String)>>=const{RefCell::new(None)};
}
pub fn drag_cancel() {
    DRAG.take();
}
pub unsafe fn drag_start(h: HWND, b: isize) {
    drag_cancel();
    let action = PANEL.with_borrow(|p| p.action(p.row_at(mouse_y(h, b))?));
    if let Some(Action::Open(app)) = action
        && app.source == Source::File
        && std::path::Path::new(&app.id).is_absolute()
    {
        windows_sys::Win32::UI::Input::KeyboardAndMouse::SetCapture(h);
        DRAG.set(Some((b, app.id)));
    }
}
pub unsafe fn drag_move(h: HWND, b: isize) {
    use windows::Win32::{
        Foundation::HWND as Window, System::Ole::DROPEFFECT_COPY, UI::Shell::SHDoDragDrop,
    };
    if !DRAG.with_borrow(|state| {
        state.as_ref().is_some_and(|(start, _)| {
            (*start as i16 as i32 - b as i16 as i32).abs() >= GetSystemMetrics(SM_CXDRAG)
                || ((*start >> 16) as i16 as i32 - (b >> 16) as i16 as i32).abs()
                    >= GetSystemMetrics(SM_CYDRAG)
        })
    }) {
        return;
    }
    if let Some((_, id)) = DRAG.take() {
        windows_sys::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture();
        if let Ok(data) = file_data(&id) {
            let _ = SHDoDragDrop(Some(Window(h)), &data, None, DROPEFFECT_COPY);
        }
    }
}
pub unsafe fn click(h: HWND, b: isize) {
    if let Some((_, id)) = DRAG.take() {
        windows_sys::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture();
        if !PANEL.with_borrow(|p|matches!(p.row_at(mouse_y(h,b)).and_then(|n|p.action(n)),Some(Action::Open(app)) if app.id==id)){return;}
    }
    let action = PANEL.with_borrow(|p| p.action(p.row_at(mouse_y(h, b))?));
    if action.is_some() {
        execute(h, action)
    }
}
#[test]
fn mouse_rows() {
    let mut p = Panel::default();
    p.cfg.rows = 3;
    p.hits = (0..6)
        .map(|index| Hit {
            index,
            score: 0,
            marks: vec![],
        })
        .collect();
    assert_eq!(p.row_at(59), None);
    assert_eq!(p.row_at(60), Some(0));
    assert_eq!(p.row_at(210), None);
    assert!(!p.wheel(-60));
    assert!(p.wheel(-60));
    assert_eq!(p.row_at(60), Some(1));
    p.wheel(-1200);
    assert_eq!(p.row_at(209), Some(5));
    p.wheel(1200);
    assert_eq!(p.top, 0);
}
fn quick_action(app: App, key: u16, shift: bool) -> Option<Action> {
    match key {
        VK_D if !shift => Some(Action::Favorite(app)),
        VK_C if shift && app.source != Source::Packaged => Some(Action::Copy(app)),
        VK_E if shift && app.source != Source::Packaged => Some(Action::Locate(app)),
        _ => None,
    }
}
#[test]
fn quick_keys() {
    let mut a = App {
        name: "test".into(),
        id: "test.exe".into(),
        alias: String::new(),
        source: Source::Menu,
    };
    assert!(quick_action(a.clone(), VK_C, false).is_none());
    assert!(matches!(
        quick_action(a.clone(), VK_C, true),
        Some(Action::Copy(_))
    ));
    assert!(matches!(
        quick_action(a.clone(), VK_E, true),
        Some(Action::Locate(_))
    ));
    a.source = Source::Packaged;
    assert!(quick_action(a.clone(), VK_E, true).is_none());
    assert!(matches!(
        quick_action(a, VK_D, false),
        Some(Action::Favorite(_))
    ));
}
pub unsafe fn key(h: HWND, key: u16, alt: bool) -> bool {
    let shift = GetKeyState(VK_SHIFT as i32) < 0;
    if (key == VK_RETURN && GetKeyState(VK_CONTROL as i32) < 0 || key == VK_F3)
        && !alt
        && !shift
        && let Some(Action::Text(text)) = PANEL.with_borrow(|p| {
            (p.overlay.is_none() && crate::core::arguments(&p.query.raw, ":clip").is_some())
                .then(|| p.action(p.selected))
                .flatten()
        })
    {
        execute(
            h,
            Some(if key == VK_F3 {
                Action::Preview(text)
            } else {
                Action::Paste(text)
            }),
        );
        return true;
    }
    if !alt && (key == VK_APPS || (shift && key == VK_F10)) {
        menu(h, None);
        return true;
    }
    if !alt && GetKeyState(VK_CONTROL as i32) < 0 && matches!(key, VK_C | VK_E | VK_D) {
        let action = PANEL.with_borrow(|p| {
            if p.overlay.is_some() {
                return None;
            }
            let Action::Open(app) = p.action(p.selected)? else {
                return None;
            };
            quick_action(app, key, shift)
        });
        if action.is_some() {
            execute(h, action);
            return true;
        }
    }
    if !alt && GetKeyState(VK_CONTROL as i32) < 0 && matches!(key, VK_D | VK_DELETE) {
        let clip = PANEL.with_borrow(|p| {
            if p.overlay.is_none() && crate::core::arguments(&p.query.raw, ":clip").is_some() {
                p.action(p.selected)
            } else {
                None
            }
        });
        if let Some(Action::Text(s)) = clip {
            execute(h, Some(Action::ClipEdit(s, key == VK_DELETE)));
            return true;
        }
    }
    if !alt && GetKeyState(VK_CONTROL as i32) < 0 && matches!(key, VK_RIGHT | VK_UP) {
        let next = PANEL.with_borrow(|p| {
            if p.overlay.is_some() {
                return None;
            }
            let Some(raw) = crate::worker::navigation(&p.query.raw) else {
                if key != VK_RIGHT {
                    return None;
                }
                let Action::Open(app) = p.action(p.selected)? else {
                    return None;
                };
                if app.source != Source::File {
                    return None;
                }
                return Some(format!(
                    "cd {}",
                    std::path::Path::new(&app.id).parent()?.display()
                ));
            };
            let selected = || match p.action(p.selected)? {
                Action::Open(app) => Some(app.id),
                _ => None,
            };
            let dest = if key == VK_UP {
                let path = if raw.is_empty() || raw == "~" {
                    selected()?
                } else {
                    raw.to_string()
                };
                std::path::Path::new(&path).parent()?.display().to_string()
            } else {
                selected()?
            };
            Some(format!("cd {}\\", dest.trim_end_matches(['\\', '/'])))
        });
        if let Some(q) = next {
            input(h, &q);
            SendMessageW(GetDlgItem(h, 100), 0xb1, q.encode_utf16().count(), -1);
            return true;
        }
    }
    if !alt
        && key == VK_F8
        && PANEL.with_borrow(|p| {
            crate::core::arguments(&p.query.raw, ":clip").is_some() && p.overlay.is_none()
        })
    {
        PANEL.with_borrow_mut(|p| {
            p.clips = Default::default();
            p.save_clips();
            p.search()
        });
        refresh(h);
        return true;
    }
    if !alt && key == VK_H && GetKeyState(VK_CONTROL as i32) < 0 {
        history(h);
        return true;
    }
    if !alt && key == VK_F6 {
        PANEL.with_borrow_mut(|p| {
            p.records.toggle();
            if p.query.raw.trim().is_empty() {
                p.search()
            }
        });
        refresh(h);
        return true;
    }
    if !alt && key == VK_F7 {
        if MessageBoxW(
            h,
            w!("清空查询历史和使用次数？置顶项将保留。"),
            w!("Wox Rust"),
            MB_YESNO | MB_DEFBUTTON2,
        ) == IDYES
        {
            PANEL.with_borrow_mut(|p| {
                p.records.clear();
                p.overlay = None;
            });
            input(h, "");
            ShowWindow(h, SW_SHOW);
        }
        return true;
    }
    if !alt
        && ((key == VK_RETURN && GetKeyState(VK_SHIFT as i32) < 0)
            || (key == VK_O && GetKeyState(VK_CONTROL as i32) < 0))
    {
        menu(h, None);
        return true;
    }
    if alt {
        if (49..=57).contains(&key) {
            if let Some(action) = PANEL.with_borrow(|p| p.action(p.shortcut_row(key)?)) {
                execute(h, Some(action));
            }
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
                p.cfg.pinyin = p.pinyin;
                let _ = p.cfg.save(&crate::worker::home());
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
                VK_NEXT => PANEL.with_borrow(|p| p.rows() as isize),
                VK_PRIOR => -(PANEL.with_borrow(|p| p.rows() as isize)),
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
fn local_routes() {
    let mut p = Panel::default();
    p.cfg.clips = true;
    p.clips.push("sample text".into());
    p.query.update(":clip SAMPLE", &[]);
    p.search();
    assert!(matches!(p.action(0),Some(Action::Text(s)) if s=="sample text"));
    p.query.update("cd C:\\", &[]);
    p.search();
    assert!(matches!(p.action(0), Some(Action::Ignore)));
    p.accept(p.query.seq, Ok(vec!["C:\\Test".into()]));
    assert!(matches!(p.action(0),Some(Action::Open(a)) if a.name=="Test"));
    p.idx = Index::new(p.rows_data.clone(), false);
    p.records.record("query", &p.idx.apps[0].id);
    p.query.update("b *", &[]);
    p.search();
    assert!(matches!(p.action(0), Some(Action::Open(_))));
}
#[test]
fn argument_mode() {
    let mut p = Panel::default();
    let app = App {
        name: "Example".into(),
        id: "C:\\example.exe".into(),
        source: Source::File,
        alias: String::new(),
    };
    p.overlay = Some(Overlay {
        raw: "example".into(),
        selected: app.id.clone(),
        entries: vec![],
        actions: vec![Action::RunArgs(app)],
        files: vec![],
    });
    p.query.update("> echo not-a-command", &[]);
    p.search();
    assert!(p.entering_args());
    assert!(matches!(p.action(0), Some(Action::RunArgs(_))));
    assert!(p.records.recent.is_empty());
}
#[test]
fn home_order() {
    let mut p = Panel::default();
    p.records.launched("a", "A", "First");
    p.records.launched("", "B", "Last");
    p.records.favorite("A".into(), "First".into());
    p.search();
    assert_eq!(p.hits.len(), 2);
    assert_eq!(p.rows_data[0].name, "Last");
    assert_eq!(p.records.recent, ["a"]);
    p.records.toggle();
    p.search();
    assert_eq!(p.hits.len(), 1);
    assert_eq!(p.rows_data[0].name, "First");
}
#[test]
fn favorites_search() {
    let mut p = Panel::default();
    p.records.favorite("demo".into(), "我的工具".into());
    p.query.update("b 工具", &[]);
    p.search();
    assert!(matches!(p.action(0), Some(Action::Open(_))));
    p.records.favorite("demo".into(), "我的工具".into());
    p.search();
    assert!(matches!(p.action(0), Some(Action::Ignore)));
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
        let path = std::path::PathBuf::from(
            std::env::var_os("WOX_FIXTURES").expect("run scripts/verify-launch.ps1"),
        )
        .join(format!("fixture{i}.lnk"));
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
pub unsafe fn cancel(h: HWND) {
    KillTimer(h, 94);
    PANEL.with_borrow_mut(|p| {
        p.deadline = None;
        p.query.seq += 1;
        p.wheel_delta = 0;
        p.pointer = None;
    });
    if PANEL.with_borrow(|p| p.entering_args()) {
        PANEL.with_borrow_mut(|p| p.overlay = None);
        SetWindowTextW(GetDlgItem(h, 100), w!(""));
    }
}
#[test]
fn delayed_file_response() {
    let mut p = Panel::default();
    p.query.update("old", &[]);
    let now = std::time::Instant::now();
    p.pending = true;
    p.deadline = Some((1, now));
    assert!(!p.expire_lookup(now - std::time::Duration::from_millis(1)));
    assert!(p.expire_lookup(now));
    p.accept(1, Ok(vec!["stale".into()]));
    assert!(p.files.is_empty() && !p.pending && p.file_error == Some(25));
    p.query.update("new", &[]);
    p.accept(p.query.seq, Ok(vec!["new".into()]));
    assert_eq!(p.files, ["new"]);
}
#[test]
fn everything_reconnect() {
    let mut p = Panel::default();
    p.query.update("x", &[]);
    for code in [20, 21, 22, 25] {
        p.accept(1, Err(code));
        assert_eq!(p.file_error, Some(code));
        assert!(p.offline && !p.pending);
    }
    assert!(p.offline && !p.pending);
    p.query.update("xy", &[]);
    p.accept(2, Ok(vec![r"C:\xy".into()]));
    p.accept(1, Err(25));
    assert!(p.file_error.is_none());
    assert!(!p.offline && p.everything == Some(true) && p.hits.len() == 1);
}
#[test]
fn mixed_order() {
    let mut p = Panel::default();
    p.query.update("x", &[]);
    p.accept(1, Ok(vec!["C:\\x1".into(), "C:\\x2".into()]));
    p.navigate(1);
    p.accept(
        1,
        Ok(vec!["C:\\x".into(), "C:\\x2".into(), "C:\\X2".into()]),
    );
    assert_eq!(p.hits.len(), 2);
    assert!(matches!(p.action(p.selected),Some(Action::Open(a)) if a.id.ends_with("x2")));
    p.accept(0, Ok(vec![]));
    assert_eq!(p.hits.len(), 2);
    p.accept(1, Ok(vec![]));
    assert!(p.action(0).is_none())
}
struct Overlay {
    files: Vec<String>,
    raw: String,
    selected: String,
    entries: Vec<App>,
    actions: Vec<Action>,
}
impl Index {
    fn find_or_all(&self, q: &str) -> Vec<Hit> {
        if !q.trim().is_empty() {
            return self.find(q);
        }
        (0..self.apps.len())
            .map(|index| Hit {
                index,
                score: 0,
                marks: vec![],
            })
            .collect()
    }
}
fn failure() {
    PANEL.with_borrow_mut(|p| p.error = "操作失败，请检查路径".into())
}
unsafe fn input(h: HWND, text: &str) {
    let edit = GetDlgItem(h, 100);
    let wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
    SetWindowTextW(edit, wide.as_ptr());
    changed(h);
    SetFocus(edit);
    SendMessageW(edit, 0xb1, 0, -1);
}
pub unsafe fn back(h: HWND) -> bool {
    let old = PANEL.with_borrow_mut(|p| p.overlay.take());
    if let Some(o) = old {
        input(h, &o.raw);
        PANEL.with_borrow_mut(|p| {
            p.files = o.files;
            p.search();
            if let Some(n) = p
                .hits
                .iter()
                .position(|hit| p.rows_data[hit.index].id == o.selected || matches!(p.tools.get(hit.index),Some(Action::Open(app)) if app.id==o.selected))
            {
                p.selected = n;
                p.top = n.saturating_sub(p.rows() - 1);
                p.locked = true
            }
        });
        refresh(h);
        true
    } else {
        false
    }
}
pub unsafe fn menu(h: HWND, mouse: Option<isize>) {
    let overlay = PANEL.with_borrow(|p| {
        if p.overlay.is_some() {
            return None;
        }
        let n = if let Some(b) = mouse {
            p.row_at(mouse_y(h, b))?
        } else {
            p.selected
        };
        if crate::core::arguments(&p.query.raw, ":clip").is_some() {
            let Action::Text(s) = p.action(n)? else {
                return None;
            };
            let label = if p.clips.starred(&s) {
                "取消置顶 / Unpin"
            } else {
                "置顶 / Pin"
            };
            let entries = [
                "复制 / Copy",
                &format!("{label}    Ctrl+D"),
                "删除 / Delete    Ctrl+Delete",
                "纯文本粘贴 / Paste text    Ctrl+Enter",
                "预览全文 / Preview    F3",
            ]
            .into_iter()
            .map(|name| App {
                name: name.into(),
                id: "剪贴板 / Clipboard".into(),
                source: Source::File,
                alias: String::new(),
            })
            .collect();
            return Some(Overlay {
                files: vec![],
                raw: p.query.raw.clone(),
                selected: String::new(),
                entries,
                actions: vec![
                    Action::Text(s.clone()),
                    Action::ClipEdit(s.clone(), false),
                    Action::ClipEdit(s.clone(), true),
                    Action::Paste(s.clone()),
                    Action::Preview(s),
                ],
            });
        }
        if let Action::Cmd(cmd, false) = p.action(n)? {
            let entries = ["运行 / Run", "以管理员身份运行 / Run as administrator"]
                .into_iter()
                .map(|s| App {
                    name: s.into(),
                    id: cmd.clone(),
                    source: Source::File,
                    alias: String::new(),
                })
                .collect();
            return Some(Overlay {
                files: vec![],
                raw: p.query.raw.clone(),
                selected: String::new(),
                entries,
                actions: vec![Action::Cmd(cmd.clone(), false), Action::Cmd(cmd, true)],
            });
        }
        let Action::Open(app) = p.action(n)? else {
            return None;
        };
        let en = p.cfg.english;
        let mut options = vec![(if en { "Open" } else { "打开" }, Action::Open(app.clone()))];
        if app.source != Source::Packaged {
            options.push((
                if en {
                    "Show and select in Explorer"
                } else {
                    "打开所在文件夹并选中"
                },
                Action::Locate(app.clone()),
            ));
            options.push((
                if en { "Copy path" } else { "复制路径" },
                Action::Copy(app.clone()),
            ));
        }
        if p.tools.is_empty() && !sorted_query(&p.query.raw) {
            let pinned =
                p.records.pins.get(&crate::records::keyword(&p.query.raw)) == Some(&app.id);
            options.push((
                if pinned && en {
                    "Unpin"
                } else if en {
                    "Pin for this query"
                } else if pinned {
                    "取消置顶"
                } else {
                    "当前查询置顶"
                },
                Action::Pin(app.id.clone()),
            ));
        }
        options.push((
            if en { "Copy name" } else { "复制名称" },
            Action::Text(app.name.clone()),
        ));
        if app.source != Source::Packaged {
            options.push((
                if en {
                    "Copy quoted path"
                } else {
                    "复制带引号路径"
                },
                Action::Text(format!("\"{}\"", app.id)),
            ));
            if let Some(parent) = std::path::Path::new(&app.id).parent() {
                options.push((
                    if en {
                        "Copy folder path"
                    } else {
                        "复制所在目录路径"
                    },
                    Action::Text(parent.display().to_string()),
                ));
                options.push((
                    if en {
                        "Browse parent"
                    } else {
                        "浏览所在目录"
                    },
                    Action::Restore(format!("cd {parent}", parent = parent.display())),
                ));
            }
        }
        if crate::program::candidate(&app) {
            options.insert(
                1,
                (
                    if en {
                        "Launch with arguments…"
                    } else {
                        "附加启动参数…"
                    },
                    Action::PromptArgs(app.clone()),
                ),
            );
            options.insert(
                1,
                (
                    if en {
                        "Run as administrator"
                    } else {
                        "以管理员身份运行"
                    },
                    Action::Elevate(app.clone()),
                ),
            );
        }
        let saved = p.records.favorites.contains_key(&app.id);
        options.push((
            match (en, saved) {
                (true, true) => "Remove favorite",
                (true, false) => "Add favorite",
                (false, true) => "取消收藏",
                (false, false) => "添加收藏",
            },
            Action::Favorite(app.clone()),
        ));
        if p.tools.is_empty() {
            options.push((
                if en {
                    "Hide · :hidden to restore"
                } else {
                    "隐藏 · 输入 :hidden 恢复"
                },
                Action::Hide(app.clone()),
            ));
        }
        if app.source == Source::File && std::path::Path::new(&app.id).is_absolute() {
            options.push((
                if en {
                    "Copy file or folder"
                } else {
                    "复制文件或目录"
                },
                Action::CopyFile(app.clone()),
            ));
            options.push((
                if en {
                    "Search within parent"
                } else {
                    "在所在目录中搜索"
                },
                Action::Restore(format!(
                    r#":file in:"{}" "#,
                    std::path::Path::new(&app.id)
                        .parent()
                        .unwrap_or(std::path::Path::new(&app.id))
                        .display()
                )),
            ));
        }
        let (entries, actions) = options
            .into_iter()
            .map(|(name, action)| {
                let shortcut = match &action {
                    Action::Locate(_) => "Ctrl+Shift+E",
                    Action::Copy(_) => "Ctrl+Shift+C",
                    Action::Favorite(_) => "Ctrl+D",
                    _ => "",
                };
                let title = if shortcut.is_empty() {
                    name.to_owned()
                } else {
                    format!("{name}     {shortcut}")
                };
                (
                    App {
                        name: title,
                        id: app.id.clone(),
                        source: app.source.clone(),
                        alias: String::new(),
                    },
                    action,
                )
            })
            .unzip();
        Some(Overlay {
            files: p.files.clone(),
            raw: p.query.raw.clone(),
            selected: app.id,
            entries,
            actions,
        })
    });
    if let Some(o) = overlay {
        PANEL.with_borrow_mut(|p| p.overlay = Some(o));
        input(h, "")
    }
}
fn file_data(id: &str) -> windows::core::Result<windows::Win32::System::Com::IDataObject> {
    use windows::Win32::UI::Shell::*;
    unsafe {
        let item: IShellItem =
            SHCreateItemFromParsingName(&windows::core::HSTRING::from(id), None)?;
        item.BindToHandler(None, &BHID_DataObject)
    }
}
fn copy_file(id: &str) -> windows::core::Result<()> {
    use windows::Win32::System::Ole::*;
    let data = file_data(id)?;
    unsafe {
        OleSetClipboard(&data)?;
        OleFlushClipboard()
    }
}
fn locate(id: &str) -> bool {
    if !std::path::Path::new(id).is_absolute() || !std::path::Path::new(id).exists() {
        return false;
    }
    unsafe {
        let wide: Vec<_> = id.encode_utf16().chain([0]).collect();
        let pidl = windows_sys::Win32::UI::Shell::ILCreateFromPathW(wide.as_ptr());
        if pidl.is_null() {
            return false;
        }
        let ok =
            windows_sys::Win32::UI::Shell::SHOpenFolderAndSelectItems(pidl, 0, std::ptr::null(), 0)
                >= 0;
        windows_sys::Win32::System::Com::CoTaskMemFree(pidl.cast());
        ok
    }
}
unsafe fn copy(h: HWND, id: &str) -> bool {
    if !std::path::Path::new(id).exists() {
        return false;
    }
    clipboard(h, id)
}
pub(crate) unsafe fn clipboard(h: HWND, id: &str) -> bool {
    use windows_sys::Win32::System::{DataExchange::*, Memory::*};
    let data: Vec<_> = id.encode_utf16().chain([0]).collect();
    let mem = GlobalAlloc(GMEM_MOVEABLE, data.len() * 2);
    if mem.is_null() {
        return false;
    }
    let dst = GlobalLock(mem);
    if dst.is_null() {
        GlobalFree(mem);
        return false;
    }
    std::ptr::copy_nonoverlapping(data.as_ptr(), dst.cast(), data.len());
    GlobalUnlock(mem);
    if OpenClipboard(h) != 0 {
        let ok = EmptyClipboard() != 0 && !SetClipboardData(13, mem).is_null();
        CloseClipboard();
        if ok {
            return true;
        }
    }
    GlobalFree(mem);
    false
}
#[test]
fn missing_target() {
    assert!(!locate("Z:\\missing-wox-fixture-74\\absent"));
    assert!(!open(&App {
        name: String::new(),
        id: String::new(),
        source: Source::File,
        alias: String::new()
    }))
}

unsafe fn history(h: HWND) {
    if PANEL.with_borrow(|p| p.overlay.is_some()) {
        back(h);
        return;
    }
    PANEL.with_borrow_mut(|p| {
        let selected = p
            .hits
            .get(p.selected)
            .map(|hit| p.rows_data[hit.index].id.clone())
            .unwrap_or_default();
        let (entries, actions) = p
            .records
            .recent
            .iter()
            .map(|q| {
                (
                    App {
                        name: q.clone(),
                        id: "历史查询 · 回车恢复".into(),
                        alias: String::new(),
                        source: Source::File,
                    },
                    Action::Restore(q.clone()),
                )
            })
            .unzip();
        p.overlay = Some(Overlay {
            files: p.files.clone(),
            raw: p.query.raw.clone(),
            selected,
            entries,
            actions,
        })
    });
    input(h, "")
}
pub fn shutdown() {
    crate::plugins::reload();
    flush_clips();
    PANEL.with_borrow_mut(|p| *p = Panel::default());
}
#[test]
fn mixed_ranking() {
    let mut p = Panel::default();
    let mut apps = vec![];
    for i in 0..10 {
        for (name, id) in [
            (format!("Editor {i}"), format!("edit{i}")),
            (format!("工具{i}"), format!("tool{i}")),
            (format!("Profile {i}"), format!("param{i}")),
            (format!("Profile {i}"), format!("other{i}")),
        ] {
            apps.push(App {
                name,
                id,
                source: Source::Menu,
                alias: String::new(),
            });
        }
    }
    p.idx = Index::new(apps, true);
    for i in 0..10 {
        for (q, goal) in [
            (format!("ed{i}"), format!("edit{i}")),
            (format!("工具{i}"), format!("tool{i}")),
            (format!("gj{i}"), format!("tool{i}")),
            (format!("Editor {i}"), format!("edit{i}")),
            (format!("Profile {i}"), format!("param{i}")),
        ] {
            p.query.update(&q, &[]);
            p.accept(
                p.query.seq,
                Ok(vec![format!("C:\\{q}"), format!("C:\\{q}.txt")]),
            );
            assert!(
                p.hits
                    .iter()
                    .take(3)
                    .any(|h| p.rows_data[h.index].id == goal),
                "{q}"
            );
            if q.starts_with("Editor") {
                assert_eq!(p.rows_data[p.hits[0].index].id, goal)
            }
        }
    }
    p.query.update("Profile 1", &[]);
    p.files.clear();
    for _ in 0..10 {
        p.records.record("Profile 1", "other1")
    }
    p.search();
    let first = p.hits[0].score;
    assert_eq!(p.rows_data[p.hits[0].index].id, "other1");
    assert_eq!(first - p.hits[1].score, 35 + 65 + 40);
    p.records.toggle();
    p.search();
    assert_eq!(p.hits[0].score - p.hits[1].score, 0);
    p.records.toggle();
    p.records.pin("Profile 1", "param1");
    p.search();
    assert_eq!(p.rows_data[p.hits[0].index].id, "param1");
    p.records.pin("Profile 1", "param1");
    p.search();
    assert_eq!(p.hits[0].score, first);
}
#[test]
fn history_and_pin() {
    unsafe {
        let h = CreateWindowExW(
            0,
            w!("STATIC"),
            std::ptr::null(),
            WS_POPUP,
            0,
            0,
            400,
            120,
            null_mut(),
            null_mut(),
            null_mut(),
            std::ptr::null(),
        );
        assert!(!h.is_null());
        let edit = CreateWindowExW(
            0,
            w!("EDIT"),
            std::ptr::null(),
            WS_CHILD,
            0,
            0,
            200,
            30,
            h,
            100 as _,
            null_mut(),
            std::ptr::null(),
        );
        assert!(!edit.is_null());
        PANEL.with_borrow_mut(|p| {
            p.records.record("first", "one");
            p.records.record("second", "two");
        });
        history(h);
        input(h, "fir");
        let action = PANEL.with_borrow(|p| p.action(0));
        assert!(matches!(&action,Some(Action::Restore(q)) if q=="first"));
        execute(h, action);
        PANEL.with_borrow_mut(|p| {
            assert_eq!(p.query.raw, "first");
            assert_eq!(p.records.recent, ["second", "first"]);
            p.accept(
                p.query.seq,
                Ok(vec![r"C:\file1".into(), r"C:\file2".into()]),
            );
            p.navigate(1);
        });
        menu(h, None);
        assert!(PANEL.with_borrow(|p| matches!(p.action(4),Some(Action::Text(s)) if s=="file2")));
        let pin = PANEL.with_borrow(|p| p.action(3));
        assert!(matches!(&pin, Some(Action::Pin(_))));
        execute(h, pin);
        PANEL.with_borrow(|p| assert_eq!(p.rows_data[p.hits[0].index].id, r"C:\file2"));
        input(h, "different");
        PANEL.with_borrow_mut(|p| {
            p.accept(
                p.query.seq,
                Ok(vec![r"C:\file1".into(), r"C:\file2".into()]),
            );
            assert_eq!(p.rows_data[p.hits[0].index].id, r"C:\file1");
        });
        input(h, "example");
        PANEL.with_borrow_mut(|p| p.accept(p.query.seq, Ok(vec![r"C:\Example.exe".into()])));
        menu(h, None);
        let prompt = PANEL.with_borrow(|p| {
            assert!(matches!(p.action(1), Some(Action::Elevate(_))));
            p.action(2)
        });
        assert!(matches!(prompt, Some(Action::PromptArgs(_))));
        execute(h, prompt);
        input(h, "--private test");
        PANEL.with_borrow(|p| {
            assert!(p.entering_args());
            assert!(!p.pending);
            assert!(matches!(p.action(0), Some(Action::RunArgs(_))))
        });
        assert!(back(h));
        PANEL.with_borrow_mut(|p| {
            p.cfg.clips = true;
            p.clips.push("Hello\n世界".into());
        });
        input(h, ":clip 世界 hello");
        menu(h, None);
        let preview = PANEL.with_borrow(|p| p.action(4));
        assert!(matches!(preview, Some(Action::Preview(_))));
        execute(h, preview);
        PANEL.with_borrow(|p| {
            assert_eq!(p.hits.len(), 2);
            assert!(!p.pending);
            assert!(matches!(p.action(1),Some(Action::PreviewCopy(raw)) if &*raw=="Hello\n世界"));
        });
        assert!(back(h));
        assert!(key(h, VK_F8, false));
        PANEL.with_borrow(|p| assert!(matches!(p.action(0), Some(Action::Ignore))));
        input(h, "example");
        PANEL.with_borrow(|p| {
            assert_eq!(p.query.raw, "example");
            assert_eq!(p.records.recent, ["second", "first"])
        });
        DestroyWindow(h);
        shutdown();
    }
}

pub fn appearance<T>(get: impl FnOnce(&crate::config::Config) -> T) -> T {
    PANEL.with_borrow(|p| get(&p.cfg))
}
pub fn config() -> (crate::config::Config, bool) {
    PANEL.with_borrow(|p| (p.cfg.clone(), !p.records.disabled))
}
pub fn source_status(en: bool) -> String {
    PANEL.with_borrow(|p| {
        let state = match (p.everything, en) {
            (Some(true), true) => "Online",
            (Some(true), false) => "已连接",
            (Some(false), true) => "Offline",
            (Some(false), false) => "不可用",
            (None, true) => "Not queried",
            (None, false) => "尚未查询",
        };
        let (stage, count) = crate::catalog::progress();
        if stage > 0 {
            let source = if en {
                ["", "Start menu", "Registry", "Store apps", "Folders"]
            } else {
                ["", "开始菜单", "注册表", "商店应用", "目录"]
            };
            return format!(
                "{}  {stage}/4   ·   {}   ·   {count} {}",
                if en { "Indexing" } else { "正在索引" },
                source[stage],
                if en { "found" } else { "项已发现" }
            );
        }
        let age = if p.busy {
            if en { "Indexing…" } else { "索引中…" }.to_owned()
        } else if let Some(t) = p.indexed_at {
            let m = t.elapsed().as_secs() / 60;
            if en {
                format!("Updated {m} min ago")
            } else {
                format!("{m} 分钟前更新")
            }
        } else {
            if en {
                "No update yet"
            } else {
                "尚未完成更新"
            }
            .to_owned()
        };
        format!(
            "{} {}   ·   {age}   ·   Everything  {state}",
            p.idx.apps.len(),
            if en { "apps" } else { "个程序" }
        )
    })
}
pub fn rebuild_index() {
    PANEL.with_borrow_mut(|p| {
        if !p.busy {
            if let Some(worker) = &p.worker {
                p.busy = true;
                worker.rebuild()
            }
        }
    })
}
pub fn clear_history(clipboard: bool, ranking: bool) {
    PANEL.with_borrow_mut(|p| {
        if clipboard {
            p.clips = Default::default();
            p.save_clips();
            let raw = p.overlay.as_ref().map_or(&p.query.raw, |o| &o.raw);
            if crate::core::arguments(raw, ":clip").is_some() {
                p.overlay = None;
                p.tools.clear();
                p.hits.clear();
                p.rows_data.clear();
            }
        } else if ranking {
            p.records.clear_ranking()
        } else {
            p.records.clear_history()
        }
    });
}
pub unsafe fn apply(h: HWND, c: crate::config::Config, logging: bool) {
    PANEL.with_borrow_mut(|p| {
        if p.cfg.index != c.index {
            if let Some(worker) = &p.worker {
                p.busy = true;
                worker.rebuild()
            }
        }
        if p.cfg.clips && !c.clips {
            p.clips.listen(h, false);
        }
        p.clips.trim(c.clip_limit);
        p.clips.expire(c.clip_minutes);
        crate::plugins::reload();
        p.cfg = c;
        p.save_clips();
        p.overlay = None;
        if logging == p.records.disabled {
            p.records.toggle()
        }
        if p.pinyin != p.cfg.pinyin {
            p.pinyin = p.cfg.pinyin;
            p.idx = Index::new(std::mem::take(&mut p.idx.apps), p.pinyin);
        }
    });
    crate::ui::sync_clip_timer(h);
    crate::ui::update_theme(h);
    SendMessageW(h, WM_SIZE, 0, 0);
    input(h, "")
}
#[cfg(test)]
pub mod bench {
    use super::*;
    pub fn font_count() -> usize {
        FONTS.with_borrow(Vec::len)
    }
    pub fn opacity(n: u8) {
        PANEL.with_borrow_mut(|p| p.cfg.opacity = n);
    }
    pub fn cursor() -> (usize, Option<usize>) {
        PANEL.with_borrow(|p| (p.selected, p.hover))
    }
    pub fn clipboard_fixture() {
        PANEL.with_borrow_mut(|p| {
            p.cfg.clips = true;
            p.cfg.clip_key = true;
            p.clips.push("纯文本 🦀".into());
        });
    }
    pub unsafe fn paste_fixture(h: HWND) {
        let Some(Action::Text(text)) = PANEL.with_borrow(|p| p.action(p.selected)) else {
            panic!("expected selected clipboard item");
        };
        super::execute(h, Some(Action::Paste(text)));
    }
    pub fn fixture() {
        PANEL.with_borrow_mut(|p| {
            p.idx = Index::new(
                (0..5000)
                    .map(|n| App {
                        name: format!("Sample App {n}"),
                        id: format!("C:\\sample-app-{n}.exe"),
                        source: Source::Menu,
                        alias: String::new(),
                    })
                    .collect(),
                false,
            );
            p.cfg.files = false;
        });
    }
    pub fn first_path() -> Option<String> {
        PANEL.with_borrow(|p| p.files.first().cloned())
    }
    pub fn status() -> (bool, bool, usize) {
        PANEL.with_borrow(|p| (p.busy, p.pending, p.hits.len()))
    }
    pub fn enable(on: bool) {
        PANEL.with_borrow_mut(|p| p.cfg.files = on)
    }
    pub fn stale() {
        PANEL.with_borrow_mut(|p| {
            let before = p.hits.len();
            p.accept(p.query.seq - 1, Ok(vec!["C:\\STALE".into()]));
            assert_eq!(before, p.hits.len());
            assert!(p.files.is_empty());
            assert!(matches!(p.action(0),Some(Action::Open(a)) if a.name==p.query.raw));
        })
    }
}

#[test]
fn search_preferences() {
    let mut p = Panel::default();
    p.cfg.aliases = r"ps C:\Tools\Photoshop.exe
unsafe > echo hello
web https://example.org"
        .into();
    for q in ["unsafe", "web"] {
        p.query.update(q, &[]);
        p.search();
        assert!(p.hits.is_empty());
    }
    p.query.update("PS", &[]);
    p.search();
    let id = r"C:\Tools\Photoshop.exe";
    assert_eq!(p.rows_data[p.hits[0].index].id, id);
    p.records.hide(id, Some("Photoshop".into()));
    p.search();
    assert!(p.hits.is_empty());
    p.query.update(":hidden", &[]);
    p.search();
    assert!(matches!(p.action(0), Some(Action::Unhide(_))));
    p.records.hide(id, None);
    p.idx = Index::new(
        vec![
            App {
                name: "Photo".into(),
                id: r"C:\Photo.lnk".into(),
                alias: id.into(),
                source: Source::Menu,
            },
            App {
                name: "Photo".into(),
                id: r"C:\Profile.lnk".into(),
                alias: "Photoshop".into(),
                source: Source::Menu,
            },
            App {
                name: "Photo".into(),
                id: id.into(),
                alias: String::new(),
                source: Source::Registry,
            },
        ],
        true,
    );
    p.query.update("photo", &[]);
    p.files = vec!["c:/tools/photoshop.exe".into()];
    p.records.pin(" PHOTO ", id);
    p.search();
    assert_eq!(p.hits.len(), 2);
    assert_eq!(p.rows_data[p.hits[0].index].id, id);
    p.records.pin("photo", id);
    p.search();
    assert_eq!(p.rows_data[p.hits[0].index].id, r"C:\Photo.lnk");
}
#[test]
fn broad_query_retains_pins_and_bounds_copies() {
    let mut p = Panel {
        idx: Index::new(
            (0..5000)
                .map(|i| App {
                    name: format!("Sample App {i}"),
                    id: i.to_string(),
                    source: Source::Menu,
                    alias: String::new(),
                })
                .collect(),
            false,
        ),
        ..Default::default()
    };
    p.query.update("sam", &[]);
    p.records.pin("sam", "4999");
    p.search();
    assert_eq!(p.rows_data.len(), 4 * p.cfg.rows);
    assert_eq!(p.rows_data[p.hits[0].index].id, "4999");
    assert_eq!(p.rows_data[p.hits[1].index].id, "0");
}

#[test]
fn shell_transfer_format() {
    use windows::Win32::System::{Com::*, Ole::*};
    unsafe {
        OleInitialize(None).unwrap();
        for path in [
            std::env::current_dir().unwrap(),
            std::env::current_dir().unwrap().join("Cargo.toml"),
        ] {
            let data = file_data(path.to_str().unwrap()).unwrap();
            let spec = FORMATETC {
                cfFormat: CF_HDROP.0,
                dwAspect: DVASPECT_CONTENT.0,
                lindex: -1,
                tymed: TYMED_HGLOBAL.0 as u32,
                ..Default::default()
            };
            data.QueryGetData(&spec).ok().unwrap();
            // Inspect the real shell transfer payload without touching the user's clipboard.
            use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};
            let mut medium = data.GetData(&spec).unwrap();
            let mut buf = [0u16; 32768];
            let count = DragQueryFileW(HDROP(medium.u.hGlobal.0), 0, Some(&mut buf));
            ReleaseStgMedium(&mut medium);
            assert_eq!(
                std::path::PathBuf::from(String::from_utf16(&buf[..count as usize]).unwrap()),
                path
            );
        }
        OleUninitialize();
    }
}
#[test]
fn sdk_order_survives_personalization() {
    let mut p = Panel::default();
    p.cfg.files = true;
    for q in [":es file:", ":file sort:-size"] {
        p.query.update(q, &[]);
        p.records.pin(q, r"C:\second.txt");
        p.files = vec![r"C:\first.txt".into(), r"C:\second.txt".into()];
        p.search();
        assert!(matches!(p.action(0),Some(Action::Open(app)) if app.id==r"C:\first.txt"));
    }
}

#[test]
fn locate_rejects_invalid_targets() {
    assert!(!locate("Cargo.toml"));
    assert!(!locate(
        std::env::current_dir()
            .unwrap()
            .join("missing-p141-test.tmp")
            .to_str()
            .unwrap()
    ));
}

#[test]
#[ignore = "run scripts/verify-transfer.ps1 with an isolated target"]
fn shell_drop_and_locate() {
    use windows::{
        Win32::{
            System::{Ole::*, SystemServices::MK_CONTROL},
            UI::Shell::*,
        },
        core::HSTRING,
    };
    let root = std::path::PathBuf::from(std::env::var_os("WOX_DROP_TEST").unwrap());
    assert!(root.starts_with(std::env::current_dir().unwrap().join("target")));
    let src = root.join("文档 sample.txt");
    let dest = root.join("copy");
    std::fs::create_dir(&dest).unwrap();
    std::fs::write(&src, b"transfer fixture").unwrap();
    unsafe {
        OleInitialize(None).unwrap();
        {
            let item: IShellItem =
                SHCreateItemFromParsingName(&HSTRING::from(dest.as_os_str()), None).unwrap();
            let target: IDropTarget = item.BindToHandler(None, &BHID_SFUIObject).unwrap();
            let data = file_data(src.to_str().unwrap()).unwrap();
            let mut effect = DROPEFFECT_COPY;
            target
                .DragEnter(&data, MK_CONTROL, Default::default(), &mut effect)
                .unwrap();
            assert_eq!(effect, DROPEFFECT_COPY);
            target.DragLeave().unwrap();
            use windows::Win32::System::Com::*;
            let operation: IFileOperation =
                CoCreateInstance(&FileOperation, None, CLSCTX_INPROC_SERVER).unwrap();
            operation.SetOperationFlags(FOF_NO_UI).unwrap();
            operation.CopyItems(&data, &item).unwrap();
            operation.PerformOperations().unwrap();
            assert_eq!(
                std::fs::read(dest.join(src.file_name().unwrap())).unwrap(),
                std::fs::read(&src).unwrap()
            );
            assert!(locate(src.to_str().unwrap()));
        }
        OleUninitialize();
    }
}
