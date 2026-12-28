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
    preview: preview::Pane,
    marked: Vec<String>,
    compact: bool,
    grouped: bool,
    refine: Option<String>,
    candidates: Vec<Hit>,
    recall: Option<(String, usize)>,
    indexed_at: Option<std::time::Instant>,
    everything: Option<bool>,
    work: Option<(i32, i32, usize)>,
    pointer: Option<isize>,
    hover: Option<usize>,
    wheel_delta: i32,
    clips: crate::clips::History,
    clip_sequence: u32,
    clips_dirty: bool,
    clips_paused: bool,
    run: Option<crate::workflow::Run>,
    flow_log: std::collections::VecDeque<String>,
    flow_keys: std::collections::BTreeMap<usize, String>,
    flows: Option<crate::workflow::Book>,
    snippets: Option<crate::snippets::Book>,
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
        if self.cfg.home_mode == 1 {
            return Vec::new();
        }
        let mut seen = std::collections::HashSet::new();
        let mut rows = Vec::new();
        let mut recent = self
            .records
            .launches
            .iter()
            .filter(|_| self.cfg.home_mode == 0 && !self.records.disabled);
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
                rows.push(self.saved_row(app, &format!("{tag}  ·  ")));
                if rows.len() >= self.cfg.rows * 4 {
                    return rows;
                }
            }
        }
        rows
    }
    fn saved(&self, term: &str) -> Vec<crate::tools::Row> {
        let only_searches = crate::core::arguments(&self.query.raw, ":saved").is_some();
        let frequent = !only_searches && term.starts_with('*');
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
        if only_searches {
            apps.retain(|a| {
                a.id.strip_prefix("wox:query:")
                    .is_some_and(crate::filters::explicit)
            })
        }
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
                if only_searches {
                    "Ctrl+S 保存文件搜索 / Save file search".into()
                } else {
                    "b 收藏 / Favorites  ·  b * 常用 / Frequent".into()
                },
                Action::Ignore,
            )];
        }
        apps.into_iter().map(|a| self.saved_row(a, "")).collect()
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
            let min = if self.preview_path().is_some() {
                self.work.map_or(5, |w| w.2.min(5))
            } else {
                1
            };
            63 + 50 * self.rows().max(min) as i32
        }
    }
    fn rows(&self) -> usize {
        if self.compact && self.overlay.is_none() {
            return 1;
        }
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
    let seq = unsafe { windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber() };
    if PANEL.with_borrow(|p| p.cfg.clips && !p.clips_paused && (seq == 0 || seq != p.clip_sequence))
    {
        if let Some(sample) = {
            let (exclude, files, limit) = PANEL.with_borrow(|p| {
                (
                    p.cfg.clip_exclude.clone(),
                    p.cfg.clip_files,
                    p.clips.images(&p.cfg),
                )
            });
            crate::clips::current(h, &exclude, limit, files)
        } {
            PANEL.with_borrow_mut(|p| {
                if p.clips_paused || !p.cfg.clips {
                    return;
                }
                p.clip_sequence = seq;
                p.clips.capture(sample, &p.cfg);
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
        p.cfg = if crate::safe_mode() {
            crate::config::Config {
                check_updates: false,
                clips: false,
                ..Default::default()
            }
        } else {
            crate::config::Config::load(&dir)
        };
        if !crate::safe_mode() {
            p.flows = crate::workflow::Book::load(&dir).ok();
            p.snippets = crate::snippets::Book::load(&dir).ok();
        }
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
            reason: "",
            personalized: false,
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
    p.compact = true;
    p.navigate(0);
    assert_eq!((p.rows(), p.row_at(60), p.row_at(110)), (1, Some(3), None));
    assert_eq!(p.divider(), 113);
}
pub unsafe fn height(d: i32) -> i32 {
    PANEL.with_borrow(|p| {
        ((p.divider() + if p.cfg.footer { FOOTER } else { 0 }) * d / 96)
            .min(p.work.map_or(i32::MAX, |w| w.1 - w.0))
    })
}
unsafe fn refresh(h: HWND) {
    PANEL.with_borrow(|p| {
        p.preview.request(
            h,
            if IsWindowVisible(h) != 0 {
                p.preview_path()
            } else {
                None
            },
        )
    });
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
        p.wheel_delta = 0;
        p.recall = None;
        if p.overlay.is_none() && p.refine.is_some() {
            p.refine = Some(String::from_utf16_lossy(&s[..n as usize]));
            p.locked = false;
            p.hover = None;
            p.error.clear();
            p.hits.clone_from(&p.candidates);
            p.selected = 0;
            p.top = 0;
            p.filter_results();
            return;
        }
        p.error.clear();
        p.files.clear();
        if p.overlay.is_none() {
            p.external.clear();
        }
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
        if p.overlay.is_none()
            && let Some(folder) = crate::core::arguments(&query, ":folder")
        {
            query = format!(":file {} type:folder", folder.trim());
        }
        if p.overlay.is_none() && query != p.query.raw {
            p.marked.clear()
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
                && crate::core::arguments(&p.query.raw, ":app").is_none()
                && p.tools.is_empty()
                && p.overlay.is_none()
                && !p.query.raw.trim().is_empty();
        KillTimer(h, 94);
        p.deadline = None;
        if p.pending {
            let timeout = if navigating
                || [":bm", ":dir"]
                    .iter()
                    .any(|key| crate::core::arguments(&p.query.raw, key).is_some())
            {
                3000
            } else {
                1200
            };
            p.deadline = Some((
                p.query.seq,
                std::time::Instant::now() + std::time::Duration::from_millis(timeout),
            ));
            if SetTimer(h, 94, timeout as u32, None) == 0 {
                p.expire_lookup(p.deadline.unwrap().1);
                return;
            }
            if let Some(w) = &p.worker {
                let request = p.query.raw.clone();
                #[cfg(test)]
                crate::worker::lookup_trace::start(p.query.seq);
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
                Event::Rows(seq, _) | Event::Files(seq, _) | Event::Local(seq, _)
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
                Event::Rows(_, rows) => {
                    KillTimer(h, 94);
                    if !p.expire_lookup(std::time::Instant::now()) {
                        p.deadline = None;
                        p.pending = false;
                        p.external = rows;
                        p.search();
                    }
                }
                Event::Local(seq, items) => {
                    KillTimer(h, 94);
                    if !p.expire_lookup(std::time::Instant::now()) {
                        p.accept(seq, Ok(items));
                        p.everything = Some(false);
                        p.file_error = Some(27);
                        p.offline = true;
                    }
                }
                Event::Files(seq, result) => {
                    #[cfg(test)]
                    crate::worker::lookup_trace::mark(seq, "ui");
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
                    p.idx = Index::configured(items, p.pinyin, &p.cfg.search);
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
        Some(Action::Copy(_) | Action::BatchFiles) => 0xe8c8,
        Some(Action::Restore(s)) if s.starts_with(":file ") => 0xe71c,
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
        let hint = if let Some(overlay) = &p.overlay {
            if overlay.kind == OverlayKind::Filters {
                if p.cfg.english {
                    "Find a file filter".into()
                } else {
                    "搜索文件筛选条件".into()
                }
            } else if overlay.kind == OverlayKind::Batch {
                if p.cfg.english {
                    format!("Copy {} selected items", p.marked.len())
                } else {
                    format!("复制选中的 {} 项", p.marked.len())
                }
            } else {
                return;
            }
        } else if p.refine.is_some() {
            if p.cfg.english {
                "Filter these results".into()
            } else {
                "在当前结果中筛选".into()
            }
        } else if p.cfg.english {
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
        if GetFocus() == GetDlgItem(h, 100) {
            let focus = RECT {
                left: scale(20),
                top: scale(52),
                right: rc.right - scale(20),
                bottom: scale(54),
            };
            SetDCBrushColor(dc, colors.accent);
            FillRect(dc, &focus, GetStockObject(DC_BRUSH));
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
            let count;
            let hint = if !p.marked.is_empty() && p.overlay.is_none() {
                count = if p.cfg.english {
                    format!("{} selected    Ctrl+K Actions    Esc Clear", p.marked.len())
                } else {
                    format!("已选 {} 项    Ctrl+K 操作    Esc 清除", p.marked.len())
                };
                &count
            } else if p.refine.is_some() && p.overlay.is_none() {
                "Esc  返回 / Back     Ctrl+K  操作 / Actions"
            } else if p.overlay.is_none()
                && !p.offline
                && crate::filters::explicit(&p.query.raw)
                && p.records
                    .favorites
                    .contains_key(&format!("wox:query:{}", p.query.raw.trim()))
            {
                if p.cfg.english {
                    "Saved · Ctrl+S Remove    Ctrl+L Filters    F3 Preview"
                } else {
                    "已保存 · Ctrl+S 取消保存    Ctrl+L 筛选    F3 预览"
                }
            } else if p.file_error == Some(27) && p.overlay.is_none() {
                if p.cfg.english {
                    "Offline · Limited folder search · Up to 30 results"
                } else {
                    "离线 · 仅检索指定目录的有限范围 · 最多 30 项"
                }
            } else if p.offline && !p.hits.is_empty() && p.overlay.is_none() {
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
            } else if p.file_at(p.selected).is_some()
                || crate::filters::request(&p.query.raw).is_some()
            {
                if p.cfg.english {
                    "F3 Preview    Ins Select    Ctrl+L Filters    Ctrl+K Actions"
                } else {
                    "F3 预览    Ins 多选    Ctrl+L 筛选    Ctrl+K 操作"
                }
            } else if !p.hits.is_empty()
                && matches!(
                    p.action(p.selected),
                    Some(Action::Open(_) | Action::Cmd(..) | Action::Browse(_))
                )
            {
                if p.cfg.english {
                    "Ctrl+K  Actions     Ctrl+G  Group     Tab  Category"
                } else {
                    "Ctrl+K  操作      Ctrl+G  分组      Tab  分类"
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
                scale(p.cfg.path_font.clamp(12, 16)),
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
                        Some(27) => label("限定范围内未找到匹配项", "No matches in limited scope"),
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
        let mut rc = rc;
        if let Some(id) = p.preview_path() {
            let split = preview::split(rc.right, dpi);
            p.preview.draw(
                dc,
                RECT {
                    left: split,
                    top: scale(56),
                    right: rc.right,
                    bottom: scale(footer),
                },
                id,
                dpi,
                p.cfg.english,
            );
            rc.right = split;
        }
        let box_at = |x, y, b| RECT {
            left: scale(x),
            top: scale(y),
            bottom: scale(b),
            right: rc.right - scale(14),
        };
        for (i, hit) in p.hits.iter().enumerate().skip(p.top).take(p.rows()) {
            let y = 60 + 50 * (i - p.top) as i32;
            let selected = i == p.selected;
            let checked = !p.marked.is_empty()
                && p.file_at(i)
                    .is_some_and(|path| p.marked.iter().any(|id| id == path));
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
            if checked {
                let badge = RECT {
                    left: scale(26),
                    right: scale(50),
                    top: scale(y + 13),
                    bottom: scale(y + 37),
                };
                pill(dc, badge, scale(10), accent);
                glyph(
                    dc,
                    badge,
                    0xe73e,
                    scale(16),
                    if selected {
                        colors.selection
                    } else {
                        colors.bg
                    },
                );
            } else if let Some(Action::Swatch(_, color)) = action {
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
            let mut reason = match hit.reason.split_once('/') {
                Some((zh, en)) if p.cfg.search.explain => {
                    let tag = if p.cfg.english { en } else { zh };
                    let boost = match (hit.personalized, p.cfg.english) {
                        (true, true) => " + History",
                        (true, false) => " + 历史",
                        _ => "",
                    };
                    format!("{tag}{boost} · ")
                }
                _ => String::new(),
            };
            if p.grouped && p.overlay.is_none() && !sorted_query(&p.query.raw) {
                reason = format!("{} · {reason}", p.category(hit.index).label(p.cfg.english));
            }
            let fits = |part: &str| {
                let wide: Vec<_> = part.encode_utf16().take(8192).collect();
                let mut bounds = zeroed();
                GetTextExtentPoint32W(dc, wide.as_ptr(), wide.len() as i32, &mut bounds);
                bounds.cx
            };
            let available = text_right - scale(66) - fits(&reason);
            let path = short_path(&app.id, |part| fits(part) <= available);
            let subtitle = reason + &path;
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
        self.locked = !self.hits.is_empty();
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
mod actions;
pub(crate) mod flow;
pub(crate) use flow::{save_flow, save_step};
pub(crate) mod files;
mod navigation;
mod preview;
mod results;
use actions::execute;
impl Panel {
    fn shortcut_row(&self, key: u16) -> Option<usize> {
        let offset = key.checked_sub(49)? as usize;
        (offset < 9 && offset < self.rows() && self.top + offset < self.hits.len())
            .then_some(self.top + offset)
    }
    fn press_target(&self, n: usize) -> Option<(u64, usize, App)> {
        Some((
            self.query.seq,
            n,
            self.rows_data.get(self.hits.get(n)?.index)?.clone(),
        ))
    }
    unsafe fn mouse_row(&self, h: HWND, b: isize) -> Option<usize> {
        let mut r = zeroed();
        GetClientRect(h, &mut r);
        let x = b as i16 as i32;
        if x < 0
            || x >= r.right
            || (self.preview_path().is_some()
                && x >= preview::split(r.right, GetDpiForWindow(h) as i32))
        {
            return None;
        }
        self.row_at(mouse_y(h, b))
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
        let next = p.mouse_row(h, b);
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
        refresh(h);
    }
}
thread_local! {
    static PRESS:RefCell<Option<(u64,usize,App)>>=const{RefCell::new(None)};
    static DRAG:RefCell<Option<(isize,String)>>=const{RefCell::new(None)};
}
pub fn drag_cancel() {
    PRESS.take();
    DRAG.take();
}
pub unsafe fn drag_start(h: HWND, b: isize) {
    drag_cancel();
    let action = PANEL.with_borrow_mut(|p| {
        let n = p.mouse_row(h, b)?;
        let action = p.action(n)?;
        if GetKeyState(VK_CONTROL as i32) < 0 && p.toggle_file(n) {
            p.navigate(n as isize - p.selected as isize);
            return Some(Action::Ignore);
        }
        p.navigate(n as isize - p.selected as isize);
        PRESS.set(p.press_target(n));
        Some(action)
    });
    if action.is_some() {
        refresh(h);
    }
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
        PRESS.take();
        windows_sys::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture();
        if let Ok(data) = file_data(&id) {
            let _ = SHDoDragDrop(Some(Window(h)), &data, None, DROPEFFECT_COPY);
        }
    }
}
pub unsafe fn click(h: HWND, b: isize) {
    let pressed = PRESS.take();
    if let Some((_, id)) = DRAG.take() {
        windows_sys::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture();
        if !PANEL.with_borrow(|p|matches!(p.mouse_row(h,b).and_then(|n|p.action(n)),Some(Action::Open(app)) if app.id==id)){return;}
    }
    let action = PANEL.with_borrow(|p| {
        let n = p.mouse_row(h, b)?;
        if pressed.is_none() || p.press_target(n) != pressed {
            return None;
        }
        p.action(n)
    });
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
            reason: "",
            personalized: false,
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
    let ctrl = GetKeyState(VK_CONTROL as i32) < 0;
    key_with_modifiers(h, key, alt, shift, ctrl)
}
unsafe fn key_with_modifiers(h: HWND, key: u16, alt: bool, shift: bool, ctrl: bool) -> bool {
    if !alt
        && !ctrl
        && shift
        && matches!(key, VK_NEXT | VK_PRIOR)
        && PANEL.with_borrow(|p| p.preview_path().is_some() && p.preview.scroll(key == VK_NEXT))
    {
        InvalidateRect(h, std::ptr::null(), 0);
        return true;
    }
    if !alt && ctrl && !shift && key == VK_S {
        let save = PANEL.with_borrow(|p| {
            let menu = p.overlay.as_ref()?;
            (menu.kind == OverlayKind::Filters)
                .then(|| menu.actions.first())
                .flatten()
                .filter(|a| matches!(a, Action::Favorite(_)))
                .cloned()
        });
        if save.is_some() {
            execute(h, save);
            return true;
        }
        if let Some(app) = PANEL.with_borrow(Panel::saved_search) {
            PANEL.with_borrow_mut(|p| p.records.favorite(app.id, app.name));
            refresh(h);
            return true;
        }
        return false;
    }
    if !alt && ctrl && !shift && key == VK_L {
        let menu = PANEL.with_borrow(|p| p.filter_menu());
        if let Some(menu) = menu {
            PANEL.with_borrow_mut(|p| p.overlay = Some(menu));
            input(h, "")
        }
        return true;
    }
    if !alt
        && !shift
        && (key == VK_INSERT && !ctrl || key == VK_RETURN && ctrl)
        && PANEL.with_borrow(|p| {
            p.overlay.is_none() && crate::core::arguments(&p.query.raw, ":clip").is_some()
        })
    {
        if ctrl {
            if let Some(text) = PANEL.with_borrow(|p| p.clips.sequence()) {
                execute(h, Some(Action::Paste(text)));
                return true;
            }
        } else if let Some(Action::Text(text)) = PANEL.with_borrow(|p| p.action(p.selected)) {
            PANEL.with_borrow_mut(|p| {
                let pos = p.selected;
                p.clips.toggle(text);
                p.search();
                p.navigate(pos as isize);
            });
            refresh(h);
            return true;
        }
    }
    if !alt && !ctrl && key == VK_INSERT && PANEL.with_borrow_mut(|p| p.toggle_file(p.selected)) {
        refresh(h);
        return true;
    }
    if !alt
        && !shift
        && !ctrl
        && key == VK_F3
        && PANEL.with_borrow(|p| {
            p.file_at(p.selected).is_some()
                || (p.overlay.is_none()
                    && p.preview.enabled
                    && crate::core::arguments(&p.query.raw, ":clip").is_none())
        })
    {
        PANEL.with_borrow_mut(|p| {
            if p.compact {
                p.compact = false;
                p.preview.enabled = true;
                p.navigate(0);
            } else {
                p.preview.enabled = !p.preview.enabled
            }
        });
        refresh(h);
        return true;
    }
    if !alt && ctrl && key == VK_F {
        if PANEL.with_borrow(|p| {
            p.overlay.is_none() && p.refine.is_none() && p.error.is_empty() && !p.hits.is_empty()
        }) {
            PANEL.with_borrow_mut(|p| {
                p.candidates.clone_from(&p.hits);
                p.refine = Some(String::new())
            });
            set_edit(h, "");
        } else if PANEL.with_borrow(|p| p.overlay.is_none() && p.refine.is_some()) {
            back(h);
        }
        return true;
    }
    if !alt && ctrl && !shift && matches!(key, VK_HOME | VK_END) {
        PANEL.with_borrow_mut(|p| {
            p.navigate(if key == VK_HOME {
                isize::MIN
            } else {
                isize::MAX
            })
        });
        refresh(h);
        return true;
    }
    if !alt && key == VK_G && ctrl {
        PANEL.with_borrow_mut(|p| {
            if p.overlay.is_none() && !sorted_query(&p.query.raw) {
                let tool = p
                    .hits
                    .get(p.selected)
                    .filter(|_| !p.tools.is_empty())
                    .map(|h| h.index);
                p.grouped = !p.grouped;
                p.locked = !p.hits.is_empty();
                p.search();
                if let Some(index) = tool
                    && let Some(n) = p.hits.iter().position(|h| h.index == index)
                {
                    p.navigate(n as isize - p.selected as isize)
                }
            }
        });
        refresh(h);
        return true;
    }
    if key == VK_RETURN
        && ctrl
        && !alt
        && !shift
        && let Some(Action::Snippet(name, _)) = PANEL.with_borrow(|p| p.action(p.selected))
    {
        execute(h, Some(Action::Snippet(name, true)));
        return true;
    }
    if (key == VK_RETURN && ctrl || key == VK_F3)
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
    if !alt && ctrl && matches!(key, VK_C | VK_E | VK_D) {
        let action = PANEL.with_borrow(|p| {
            if p.overlay.is_some() {
                return None;
            }
            if key == VK_D
                && !shift
                && let Some(app) = p.query_favorite(p.selected)
            {
                return Some(Action::Favorite(app));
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
    if !alt && ctrl && matches!(key, VK_D | VK_DELETE) {
        let clip = PANEL.with_borrow(|p| {
            if p.overlay.is_none() && crate::core::arguments(&p.query.raw, ":clip").is_some() {
                p.action(p.selected)
            } else {
                None
            }
        });
        if let Some(Action::Text(s) | Action::Media(s)) = clip {
            execute(h, Some(Action::ClipEdit(s, key == VK_DELETE)));
            return true;
        }
    }
    if !alt && ctrl && matches!(key, VK_RIGHT | VK_UP) {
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
    if !alt && key == VK_H && ctrl {
        history(h);
        return true;
    }
    if !alt && key == VK_F6 {
        PANEL.with_borrow_mut(|p| {
            p.records.toggle();
            p.recall = None;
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
    if !alt && ((key == VK_RETURN && shift) || (matches!(key, VK_O | VK_K) && ctrl)) {
        menu(h, None);
        return true;
    }
    if alt {
        if matches!(key, VK_UP | VK_DOWN) {
            let state = PANEL.with_borrow(|p| p.history_step(key == VK_UP));
            if let Some((q, cursor)) = state {
                input(h, &q);
                PANEL.with_borrow_mut(|p| p.recall = cursor);
            }
            return true;
        }
        if key == VK_LEFT {
            return back(h);
        }
        if key == VK_RIGHT {
            menu(h, None);
            return true;
        }
        if (49..=57).contains(&key) {
            if let Some(action) = PANEL.with_borrow(|p| p.action(p.shortcut_row(key)?)) {
                execute(h, Some(action));
            }
            return true;
        }
        return false;
    }
    match key {
        VK_F4 => {
            PANEL.with_borrow_mut(|p| {
                if p.overlay.is_none() {
                    p.compact = !p.compact;
                    p.navigate(0);
                    p.top = p.top.min(p.hits.len().saturating_sub(p.rows()))
                }
            });
            refresh(h)
        }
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
                p.idx = Index::configured(std::mem::take(&mut p.idx.apps), p.pinyin, &p.cfg.search);
                p.search();
            });
            refresh(h)
        }
        VK_TAB => {
            if !shift
                && !ctrl
                && let Some(q) = PANEL.with_borrow(Panel::complete_folder)
            {
                execute(h, Some(Action::Restore(q)));
                return true;
            }
            PANEL.with_borrow_mut(|p| p.tab(shift));
            refresh(h)
        }
        VK_UP | VK_DOWN | VK_NEXT | VK_PRIOR => {
            let delta = match key {
                VK_UP => -1,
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
        kind: OverlayKind::Standard,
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
    p.cfg.home_mode = 0;
    p.records.launched("a", "A", "First");
    p.records.launched("", "B", "Last");
    p.records.favorite("A".into(), "First".into());
    p.search();
    assert_eq!(p.hits.len(), 2);
    assert_eq!(p.rows_data[0].name, "Last");
    assert_eq!(p.records.recent, ["a"]);
    p.cfg.home_mode = 1;
    p.search();
    assert!(p.hits.is_empty());
    p.cfg.home_mode = 2;
    p.search();
    assert_eq!(p.hits.len(), 1);
    p.cfg.home_mode = 0;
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
                reason: "",
                personalized: false,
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
    drag_cancel();
    if PANEL.with_borrow(|p| {
        p.overlay
            .as_ref()
            .is_some_and(|o| o.kind == OverlayKind::Batch)
    }) {
        PANEL.with_borrow_mut(|p| {
            p.overlay = None;
            p.refine = None
        });
        SetWindowTextW(GetDlgItem(h, 100), w!(""));
    }
    KillTimer(h, 94);
    PANEL.with_borrow_mut(|p| {
        p.preview.request(h, None);
        p.marked.clear();
        p.clips.reset_sequence();
        p.deadline = None;
        p.pending = false;
        p.query.seq = p.query.seq.wrapping_add(1);
        if let Some(w) = &p.worker {
            let _ = w.files.send((p.query.seq, String::new()));
        }
        p.wheel_delta = 0;
        p.pointer = None;
    });
    if PANEL.with_borrow(|p| p.entering_args() || (p.refine.is_some() && p.cfg.mode == 2)) {
        PANEL.with_borrow_mut(|p| {
            p.overlay = None;
            p.refine = None
        });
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
#[derive(Clone, Copy, PartialEq, Eq)]
enum OverlayKind {
    Standard,
    Filters,
    Batch,
}
struct Overlay {
    kind: OverlayKind,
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
                reason: "",
                personalized: false,
                index,
                score: 0,
                marks: vec![],
            })
            .collect()
    }
}
pub(crate) use actions::save_snippet;
fn failure() {
    PANEL.with_borrow_mut(|p| p.error = "操作失败，请检查路径".into())
}
unsafe fn input(h: HWND, text: &str) {
    PANEL.with_borrow_mut(|p| {
        if p.overlay.is_none() {
            p.refine = None
        }
    });
    set_edit(h, text)
}
unsafe fn set_edit(h: HWND, text: &str) {
    let edit = GetDlgItem(h, 100);
    let wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
    SetWindowTextW(edit, wide.as_ptr());
    changed(h);
    SetFocus(edit);
    SendMessageW(edit, 0xb1, 0, -1);
}
pub unsafe fn back(h: HWND) -> bool {
    if PANEL.with_borrow_mut(|p| {
        if p.overlay.is_none() && !p.marked.is_empty() {
            p.marked.clear();
            true
        } else {
            false
        }
    }) {
        refresh(h);
        return true;
    }
    let state = PANEL.with_borrow_mut(|p| {
        let (raw, files, selected, filter) = if let Some(o) = p.overlay.take() {
            (o.raw, o.files, Some(o.selected), p.refine.take())
        } else {
            p.refine.take()?;
            let selected = p
                .hits
                .get(p.selected)
                .map(|h| p.rows_data[h.index].id.clone());
            (
                p.query.raw.clone(),
                std::mem::take(&mut p.files),
                selected,
                None,
            )
        };
        Some((
            raw,
            files,
            selected,
            filter,
            std::mem::take(&mut p.external),
        ))
    });
    let Some((raw, files, selected, filter, external)) = state else {
        return false;
    };
    let marked = PANEL.with_borrow_mut(|p| std::mem::take(&mut p.marked));
    input(h, &raw);
    PANEL.with_borrow_mut(|p| {
        p.marked = marked;
        p.files = files;
        p.external = external;
        p.refine = filter.clone();
        p.search()
    });
    if let Some(s) = filter {
        set_edit(h, &s)
    }
    PANEL.with_borrow_mut(|p| {
        if let Some(id) = selected
            && !id.is_empty()
            && let Some(n) = p.hits.iter().position(|hit| {
                p.rows_data[hit.index].id == id
                    || matches!(p.tools.get(hit.index),Some(Action::Open(app)) if app.id==id)
            })
        {
            p.selected = n;
            p.top = n.saturating_sub(p.rows() - 1);
            p.locked = true;
        }
    });
    refresh(h);
    true
}
pub unsafe fn menu(h: HWND, mouse: Option<isize>) {
    let overlay = PANEL.with_borrow(|p| {
        if p.overlay.is_some() {
            return None;
        }
        let n = if let Some(b) = mouse {
            p.mouse_row(h, b)?
        } else {
            p.selected
        };
        if !p.marked.is_empty() {
            return Some(p.batch_menu());
        }
        if p.hits.is_empty() || !p.error.is_empty() {
            return p.tool_menu(n);
        }
        if let Some(Action::Snippet(name, _)) = p.action(n) {
            use crate::snippets::Op;
            return Some(p.choice_menu(
                OverlayKind::Standard,
                vec![
                    (
                        "编辑 / Edit".into(),
                        name.clone(),
                        Action::Manage(Op::Edit(Some(name.clone()))),
                    ),
                    (
                        "删除 / Delete".into(),
                        name.clone(),
                        Action::Manage(Op::Delete(name)),
                    ),
                ],
            ));
        }
        if crate::core::arguments(&p.query.raw, ":clip").is_some() {
            let act = p.action(n)?;
            let (Action::Text(s) | Action::Media(s)) = &act else {
                return None;
            };
            let mut choices = vec![];
            let mut item = |title: &str, action| {
                choices.push((title.to_owned(), "剪贴板 / Clipboard".into(), action))
            };
            item("复制 / Copy", act.clone());
            item(
                if p.clips.starred(s) {
                    "取消置顶 / Unpin"
                } else {
                    "置顶 / Pin"
                },
                Action::ClipEdit(s.clone(), false),
            );
            item("删除 / Delete", Action::ClipEdit(s.clone(), true));
            if matches!(act, Action::Text(_)) {
                item("纯文本粘贴 / Paste text", Action::Paste(s.clone()));
                item("预览全文 / Preview", Action::Preview(s.clone()));
                for (name, value) in crate::clips::formats(s) {
                    item(name, Action::Paste(value));
                }
            }
            for (label, name) in [
                ("工作 #work", "#work"),
                ("个人 #personal", "#personal"),
                ("代码 #code", "#code"),
                ("取消分组 / Ungroup", ""),
            ] {
                if !name.is_empty() || p.clips.starred(s) {
                    item(label, Action::ClipGroup(s.clone(), name));
                }
            }
            return Some(p.choice_menu(OverlayKind::Standard, choices));
        }
        let Some(Action::Open(app)) = p.action(n) else {
            return p.tool_menu(n);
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
            kind: OverlayKind::Standard,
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
    let data: Vec<_> = id
        .encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect();
    set_clipboard(h, 13, &data)
}
pub(crate) unsafe fn private_clipboard(h: HWND, text: &str) -> bool {
    let bytes: Vec<_> = text
        .encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect();
    write_clipboard(h, 13, &bytes, true)
}
unsafe fn private_marker() -> bool {
    use windows_sys::Win32::System::{DataExchange::*, Memory::*};
    let fmt = RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing"));
    if fmt == 0 {
        return false;
    }
    let mem = GlobalAlloc(GMEM_MOVEABLE, 4);
    if mem.is_null() {
        return false;
    }
    let p = GlobalLock(mem);
    if p.is_null() {
        GlobalFree(mem);
        return false;
    }
    p.cast::<u32>().write(1);
    GlobalUnlock(mem);
    if SetClipboardData(fmt, mem).is_null() {
        GlobalFree(mem);
        return false;
    }
    true
}
unsafe fn set_clipboard(h: HWND, format: u32, data: &[u8]) -> bool {
    write_clipboard(h, format, data, false)
}
unsafe fn write_clipboard(h: HWND, format: u32, data: &[u8], private: bool) -> bool {
    use windows_sys::Win32::System::{DataExchange::*, Memory::*};
    let mem = GlobalAlloc(GMEM_MOVEABLE, data.len());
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
        #[cfg(test)]
        if CountClipboardFormats() != 0 {
            CloseClipboard();
            GlobalFree(mem);
            return false;
        }
        let ok = EmptyClipboard() != 0
            && (!private || private_marker())
            && !SetClipboardData(format, mem).is_null();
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
                        id: if p.cfg.english {
                            "History · Enter to restore"
                        } else {
                            "历史查询 · 回车恢复"
                        }
                        .into(),
                        alias: String::new(),
                        source: Source::File,
                    },
                    Action::Restore(q.clone()),
                )
            })
            .unzip();
        p.overlay = Some(Overlay {
            kind: OverlayKind::Standard,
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
        assert!(key_with_modifiers(h, VK_F, false, false, true));
        set_edit(h, "file2");
        PANEL.with_borrow(|p| assert_eq!(p.hits.len(), 1));
        assert!(key_with_modifiers(h, VK_K, false, false, true));
        assert!(back(h));
        PANEL.with_borrow(|p| {
            assert_eq!(p.refine.as_deref(), Some("file2"));
            assert_eq!(p.hits.len(), 1)
        });
        assert!(back(h));
        PANEL.with_borrow(|p| {
            assert_eq!(p.query.raw, "first");
            assert_eq!(p.hits.len(), 2)
        });
        assert!(key_with_modifiers(h, VK_END, false, false, true));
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
        for (q, expected) in [(":clip /pause", true), (":clip /resume", false)] {
            input(h, q);
            let act = PANEL.with_borrow(|p| p.action(0));
            execute(h, act);
            PANEL.with_borrow(|p| assert_eq!(p.clips_paused, expected));
        }
        PANEL.with_borrow_mut(|p| p.snippets = Some(Default::default()));
        input(h, ":snip ");
        PANEL.with_borrow(|p| assert!(matches!(p.action(0), Some(Action::Manage(_)))));
        flow::exercise(h);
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
pub fn refresh_if_stale() {
    PANEL.with_borrow(|p| {
        if let Some(w) = &p.worker {
            w.refresh_if_stale();
        }
    });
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
                p.refine = None;
                p.candidates.clear();
                p.tools.clear();
                p.hits.clear();
                p.rows_data.clear();
            }
        } else if ranking {
            p.records.clear_ranking()
        } else {
            p.recall = None;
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
            p.clips_paused = false;
            p.clips.listen(h, false);
        }
        p.clips.adjust(&c);
        p.clips.trim(c.clip_limit);
        p.clips.expire(c.clip_minutes);
        crate::plugins::reload();
        let reindex = p.cfg.search != c.search;
        p.cfg = c;
        p.refine = None;
        p.save_clips();
        p.overlay = None;
        if logging == p.records.disabled {
            p.records.toggle()
        }
        if reindex || p.pinyin != p.cfg.pinyin {
            p.pinyin = p.cfg.pinyin;
            p.idx = Index::configured(std::mem::take(&mut p.idx.apps), p.pinyin, &p.cfg.search);
        }
    });
    flow::bind(h);
    crate::ui::sync_clip_timer(h);
    crate::ui::update_theme(h);
    SendMessageW(h, WM_SIZE, 0, 0);
    input(h, "")
}
#[cfg(test)]
pub mod bench {
    use super::*;
    pub fn preview_fixture() {
        let root = if std::env::var_os("WOX_RENDER_TEST").is_some() {
            std::path::PathBuf::from(r"C:\Projects\WoxRust")
        } else {
            std::env::current_dir().unwrap()
        };
        PANEL.with_borrow_mut(|p| {
            p.accept(
                p.query.seq,
                Ok([
                    "docs/images/color-tools.png",
                    "src/core.rs",
                    "src",
                    "docs/guide.md",
                    "src/main.rs",
                ]
                .into_iter()
                .map(|x| root.join(x.replace('/', "\\")).display().to_string())
                .collect()),
            )
        });
    }
    pub fn scroll(down: bool) -> bool {
        PANEL.with_borrow(|p| p.preview.scroll(down))
    }
    pub fn preview_status() -> (bool, usize, bool) {
        PANEL.with_borrow(|p| (p.preview.ready(), p.marked.len(), p.overlay.is_some()))
    }
    pub unsafe fn press(h: HWND, key: u16, ctrl: bool) {
        assert!(key_with_modifiers(h, key, false, false, ctrl))
    }
    pub fn font_count() -> usize {
        FONTS.with_borrow(Vec::len)
    }
    pub fn opacity(n: u8) {
        PANEL.with_borrow_mut(|p| p.cfg.opacity = n);
    }
    pub fn cursor() -> (usize, Option<usize>) {
        PANEL.with_borrow(|p| (p.selected, p.hover))
    }
    pub fn p251_fixture() {
        PANEL.with_borrow_mut(|p| {
            p.cfg.clips = true;
            for line in [
                "git status --short",
                "项目需求评审 · 周四 14:00",
                "https://example.org/guide",
                "版本发布前检查文档和截图",
            ] {
                p.clips.push(line.into())
            }
            p.clips.group("git status --short", "#code", 30);
            p.clips.group("项目需求评审 · 周四 14:00", "#work", 30);
            p.clips.toggle("版本发布前检查文档和截图".into());
            p.clips.toggle("项目需求评审 · 周四 14:00".into());
            let mut b: crate::workflow::Book =
                serde_json::from_str(include_str!("../examples/workflows.json")).unwrap();
            b.flows[1].enabled = true;
            p.flows = Some(b);
        })
    }
    pub fn clipboard_fixture() {
        PANEL.with_borrow_mut(|p| {
            p.cfg.clips = true;
            p.cfg.clip_key = true;
            p.clips.push("纯文本 🦀".into());
        });
    }
    pub unsafe fn order_fixture(h: HWND) -> String {
        let Some(Action::Text(text)) = PANEL.with_borrow(|p| p.action(p.selected)) else {
            panic!("expected selected clipboard item");
        };
        assert_eq!(text, "纯文本 🦀");
        key_with_modifiers(h, VK_INSERT, false, false, false);
        PANEL.with_borrow_mut(|p| {
            p.clips.push("下一行".into());
            p.search()
        });
        key_with_modifiers(h, VK_INSERT, false, false, false);
        PANEL.with_borrow(|p| p.clips.sequence().unwrap())
    }
    pub unsafe fn paste_fixture(h: HWND) {
        order_fixture(h);
        key_with_modifiers(h, VK_RETURN, false, false, true);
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
    pub fn file_error() -> Option<i32> {
        PANEL.with_borrow(|p| p.file_error)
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

#[test]
fn delayed_directory_response() {
    for query in [":dir test", ":bm test"] {
        let mut p = Panel::default();
        p.query.update(query, &[]);
        let seq = p.query.seq;
        p.pending = true;
        let now = std::time::Instant::now();
        p.deadline = Some((seq, now));
        assert!(p.expire_lookup(now));
        assert!(!p.query.current(seq) && !p.pending && p.everything.is_none());
    }
}

#[test]
fn scope_and_aliases() {
    let mut panel = Panel::default();
    panel.cfg.aliases = "dev C:\\Dev\ndev2 C:\\Dev\ndev3 D:\\Dev\ndev4 > echo ignored".into();
    panel.query.update("dev", &[]);
    panel.search();
    assert_eq!(panel.hits.len(), 2);
    assert_eq!(panel.rows_data[0].id, "C:\\Dev");
    panel.files.push("D:\\test".into());
    panel.idx = Index::new(
        vec![App {
            name: "Google Chrome".into(),
            id: "chrome".into(),
            alias: String::new(),
            source: Source::Menu,
        }],
        true,
    );
    panel.query.update(":app 浏览器", &[]);
    panel.search();
    assert_eq!(panel.hits.len(), 1);
    assert_eq!(panel.hits[0].reason, "同义词/Synonym");
}
