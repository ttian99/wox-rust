use super::*;
use std::path::Path;
impl Panel {
    pub(super) fn toggle_file(&mut self, n: usize) -> bool {
        let Some(path) = self.file_at(n) else {
            return false;
        };
        if let Some(i) = self.marked.iter().position(|item| item == path) {
            self.marked.remove(i);
        } else if self.marked.len() < 64 {
            self.marked.push(path.to_owned());
        }
        true
    }
}
#[test]
fn selection_tracks_paths() {
    let mut p = Panel::default();
    p.query.update("work", &[]);
    p.accept(1, Ok(vec![r"C:\work.txt".into(), r"C:\work2.txt".into()]));
    assert!(p.toggle_file(1));
    p.accept(1, Ok(vec![r"C:\work2.txt".into(), r"C:\work.txt".into()]));
    assert_eq!(p.marked, [r"C:\work2.txt"]);
    assert!(p.toggle_file(0));
    assert!(p.marked.is_empty());
}

impl Panel {
    pub(super) fn choice_menu(
        &self,
        kind: OverlayKind,
        choices: Vec<(String, String, Action)>,
    ) -> Overlay {
        let (entries, actions) = choices
            .into_iter()
            .map(|(name, id, a)| {
                (
                    App {
                        name,
                        id,
                        alias: String::new(),
                        source: Source::File,
                    },
                    a,
                )
            })
            .unzip();
        Overlay {
            kind,
            raw: self.query.raw.clone(),
            files: self.files.clone(),
            selected: self.file_at(self.selected).unwrap_or_default().to_owned(),
            entries,
            actions,
        }
    }
    pub(super) fn batch_menu(&self) -> Overlay {
        let names = self
            .marked
            .iter()
            .map(|s| {
                Path::new(s)
                    .file_name()
                    .and_then(|x| x.to_str())
                    .unwrap_or(s)
            })
            .collect::<Vec<_>>()
            .join("\r\n");
        let detail = format!("{} · {}", self.marked.len(), self.marked[0]);
        self.choice_menu(
            OverlayKind::Batch,
            vec![
                (
                    "复制文件 / Copy files".into(),
                    detail.clone(),
                    Action::BatchFiles,
                ),
                (
                    "复制完整路径 / Copy paths".into(),
                    detail.clone(),
                    Action::Text(self.marked.join("\r\n")),
                ),
                ("复制名称 / Copy names".into(), detail, Action::Text(names)),
            ],
        )
    }
}
pub(super) fn drop_bytes(paths: &[String]) -> Option<Vec<u8>> {
    if paths.is_empty() || paths.len() > 64 {
        return None;
    }
    // DROPFILES header: byte offset, POINT, fNC, fWide. Paths form a UTF-16 MULTI_SZ.
    let mut out = vec![0; 20];
    out[0] = 20;
    out[16] = 1;
    for path in paths {
        if !Path::new(path).is_absolute() || path.contains('\0') {
            return None;
        }
        out.extend(path.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
    }
    out.extend([0, 0]);
    Some(out)
}
#[test]
fn shell_batch_payload() {
    use windows_sys::Win32::{System::Memory::*, UI::Shell::DragQueryFileW};
    let mut p = Panel::default();
    p.marked
        .extend([r"C:\文 档.txt".into(), r"D:\a\🦀.rs".into()]);
    let menu = p.batch_menu();
    assert!(matches!(&menu.actions[2],Action::Text(s) if s=="文 档.txt\r\n🦀.rs"));
    let bytes = drop_bytes(&p.marked).unwrap();
    unsafe {
        let mem = GlobalAlloc(GMEM_MOVEABLE, bytes.len());
        assert!(!mem.is_null());
        let dst = GlobalLock(mem);
        assert!(!dst.is_null());
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), dst.cast(), bytes.len());
        GlobalUnlock(mem);
        assert_eq!(DragQueryFileW(mem, u32::MAX, null_mut(), 0), 2);
        let mut buf = [0; 128];
        let n = DragQueryFileW(mem, 1, buf.as_mut_ptr(), 128);
        GlobalFree(mem);
        assert_eq!(String::from_utf16_lossy(&buf[..n as usize]), p.marked[1]);
    }
}

fn group(word: &str) -> &str {
    let key = word.split_once(':').map_or("", |p| p.0);
    match key {
        "ext" => "type",
        "dm" => "modified",
        "parent" => "in",
        _ => key,
    }
}
fn change_filter(term: &str, value: &str) -> Option<String> {
    let key = group(value);
    let mut active = false;
    let mut parts = Vec::new();
    for part in crate::filters::words(term).ok()? {
        let lower = part.to_ascii_lowercase();
        if group(&lower) == key {
            active |= part.eq_ignore_ascii_case(value);
        } else {
            parts.push(part)
        }
    }
    if !active {
        parts.push(value)
    }
    let q = format!(":file {} ", parts.join(" "));
    (q.encode_utf16().count() <= 1024).then_some(q)
}
impl Panel {
    pub(super) fn filter_menu(&self) -> Option<Overlay> {
        if self.overlay.is_some() || !self.cfg.files {
            return None;
        }
        let raw = self.query.raw.trim();
        let term = crate::filters::request(raw).unwrap_or_else(|| {
            if self.tools.is_empty() && !raw.starts_with([':', '@', '>']) {
                raw
            } else {
                ""
            }
        });
        let mut choices = vec![];
        for (label, value) in [
            ("文档 / Documents", "type:doc"),
            ("图片 / Images", "type:image"),
            ("源码 / Code", "type:code"),
            ("目录 / Folders", "type:folder"),
            ("文本 / Text", "type:text"),
            ("视频 / Video", "type:video"),
            ("今天修改 / Today", "modified:today"),
            ("本周修改 / This week", "modified:thisweek"),
            ("至少 1 MB / Minimum", "min:1mb"),
            ("不超过 10 MB / Smaller", "max:10mb"),
            ("最新优先 / Newest", "sort:-time"),
            ("最大优先 / Largest", "sort:-size"),
            ("名称排序 / Name", "sort:name"),
        ] {
            if let Some(q) = change_filter(term, value) {
                let active = crate::filters::words(term)
                    .is_ok_and(|words| words.iter().any(|word| word.eq_ignore_ascii_case(value)));
                choices.push((
                    format!("{} {label}", if active { "✓" } else { "＋" }),
                    q.clone(),
                    Action::Restore(q),
                ));
            }
        }
        if let Some(parent) = self
            .file_at(self.selected)
            .and_then(|p| Path::new(p).parent())
            && let Some(q) = change_filter(term, &format!(r#"in:"{}""#, parent.display()))
        {
            choices.push((
                "限定所在目录 / Within parent".into(),
                q.clone(),
                Action::Restore(q),
            ));
        }
        if let Some(app) = self.saved_search() {
            let name = if self.records.favorites.contains_key(&app.id) {
                "取消保存 / Remove search"
            } else {
                "保存搜索 / Save search"
            };
            choices.insert(
                0,
                (
                    format!("{name}    Ctrl+S"),
                    app.name.clone(),
                    Action::Favorite(app),
                ),
            );
        }
        choices.push((
            "清空条件 / Reset".into(),
            ":file".into(),
            Action::Restore(":file ".into()),
        ));
        Some(self.choice_menu(OverlayKind::Filters, choices))
    }
}
#[test]
fn filter_preserves_scope() {
    let term = r#"图 in:"C:\Some Folder" ext:txt sort:name"#;
    let q = change_filter(term, "type:image").unwrap();
    assert_eq!(q, r#":file 图 in:"C:\Some Folder" sort:name type:image "#);
    let next = change_filter(crate::filters::request(&q).unwrap(), "sort:name").unwrap();
    assert!(!next.contains("sort:"));
    assert!(change_filter("in:\"bad", "sort:name").is_none());
}

impl Panel {
    pub(super) fn saved_search(&self) -> Option<App> {
        let q = self.query.raw.trim();
        if self.overlay.is_some()
            || self.refine.is_some()
            || !self.cfg.files
            || q.encode_utf16().count() > 1024
        {
            return None;
        }
        if let Some(term) = crate::filters::request(q) {
            if term.is_empty() || term == "?" || crate::filters::plan(term).is_err() {
                return None;
            }
        } else if crate::filters::native(q).is_none_or(str::is_empty) {
            return None;
        }
        Some(App {
            name: format!("搜索 / Search · {q}"),
            id: format!("wox:query:{q}"),
            alias: String::new(),
            source: Source::File,
        })
    }
}
#[test]
fn saved_file_conditions() {
    let mut p = Panel::default();
    p.cfg.files = true;
    let q = ":file report type:doc sort:-time";
    p.query.update(q, &[]);
    let app = p.saved_search().unwrap();
    p.records.favorite(app.id, app.name);
    p.query.update("b report", &[]);
    p.search();
    assert!(matches!(p.action(0),Some(Action::Restore(raw)) if raw==q));
    assert!(p.query_favorite(0).is_some());
    p.query.update(":file in:relative", &[]);
    assert!(p.saved_search().is_none());
}

impl Panel {
    pub(super) fn complete_folder(&self) -> Option<String> {
        if self.overlay.is_some() || self.refine.is_some() {
            return None;
        }
        let raw = crate::worker::navigation(&self.query.raw)?;
        let mut id = self.file_at(self.selected)?;
        if id
            .trim_end_matches(['\\', '/'])
            .eq_ignore_ascii_case(raw.trim_end_matches(['\\', '/']))
            && self.selected == 0
        {
            id = self.file_at(1)?;
        }
        let q = format!("cd {}\\", id.trim_end_matches(['\\', '/']));
        (q.encode_utf16().count() <= 1024).then_some(q)
    }
}
#[test]
fn folder_tab() {
    let mut p = Panel::default();
    p.query.update(r"cd C:\wo", &[]);
    p.accept(1, Ok(vec![r"C:\work 文档".into()]));
    assert_eq!(p.complete_folder().as_deref(), Some(r"cd C:\work 文档\"));
    p.query.update(r"cd C:\work 文档\", &[]);
    p.accept(
        2,
        Ok(vec![r"C:\work 文档".into(), r"C:\work 文档\src".into()]),
    );
    assert_eq!(
        p.complete_folder().as_deref(),
        Some(r"cd C:\work 文档\src\")
    );
}
