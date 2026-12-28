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
pub(crate) fn drop_bytes(paths: &[String]) -> Option<Vec<u8>> {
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
        let active_words = crate::filters::words(term).unwrap_or_default();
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
                let active = active_words
                    .iter()
                    .any(|word| word.eq_ignore_ascii_case(value));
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
        choices.sort_by_key(|(label, _, _)| !label.starts_with('✓'));
        if crate::filters::native(raw).is_some() {
            choices.clear()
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
        if self.records.favorites.keys().any(|id| {
            id.strip_prefix("wox:query:")
                .is_some_and(crate::filters::explicit)
        }) {
            choices.push((
                "已保存的搜索 / Saved searches".into(),
                ":saved".into(),
                Action::Restore(":saved ".into()),
            ));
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
    p.records.favorite("other".into(), "report.txt".into());
    p.query.update(":saved report", &[]);
    p.search();
    assert_eq!(p.hits.len(), 1);
    assert!(matches!(p.action(0),Some(Action::Restore(raw)) if raw==q));
    p.records.favorite("other".into(), "report.txt".into());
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

// The test writer refuses to replace existing clipboard formats.
#[test]
#[ignore = "standalone cross-process test, optional empty clipboard"]
fn isolated_batch_paste() {
    use std::{
        fs,
        os::windows::process::CommandExt,
        process::{self, Command},
    };
    use windows_sys::Win32::System::Memory::*;
    use windows_sys::Win32::{System::DataExchange::*, UI::Shell::DragQueryFileW};
    let system = std::env::var_os("WOX_EMPTY_CLIPBOARD_TEST").is_some();
    let peer = std::env::var("WOX_BATCH_READER").ok();
    let mut dib = vec![0u8; 56];
    dib[0] = 40;
    dib[4] = 2;
    dib[8] = 2;
    dib[12] = 1;
    dib[14] = 32;
    dib[40..].copy_from_slice(&[0, 0, 255, 0, 0, 255, 0, 0, 255, 0, 0, 0, 255, 255, 255, 0]);
    let id = peer.as_ref().map_or(process::id(), |s| {
        s.split('-').next().unwrap().parse::<u32>().unwrap()
    });
    let session = format!("WoxBatch{id}");

    let base = std::env::current_dir()
        .unwrap()
        .join("target")
        .join(&session);
    let names = ["文 档.txt", "🦀.rs"];
    let files: Vec<_> = names
        .iter()
        .map(|s| base.join(s).display().to_string())
        .collect();
    unsafe {
        let h = CreateWindowExW(
            0,
            w!("EDIT"),
            w!(""),
            WS_POPUP | ES_MULTILINE as u32,
            0,
            0,
            200,
            100,
            null_mut(),
            null_mut(),
            null_mut(),
            std::ptr::null(),
        );
        assert!(!h.is_null());
        if let Some(mode) = peer {
            if system {
                let mut owner = 0;
                GetWindowThreadProcessId(GetClipboardOwner(), &mut owner);
                assert_eq!(owner, id);
            }
            let packet = base.join("packet");
            if mode.ends_with("-4") {
                assert!(crate::clips::current(h, "", Default::default(), false).is_none());
                assert_ne!(
                    IsClipboardFormatAvailable(RegisterClipboardFormatW(w!(
                        "ExcludeClipboardContentFromMonitorProcessing"
                    ))),
                    0
                );
                assert_ne!(IsClipboardFormatAvailable(13), 0);
            } else if mode.ends_with("-3") {
                let mut history = crate::clips::History::default();
                let cfg = crate::config::Config {
                    clip_images: true,
                    ..Default::default()
                };
                let image =
                    crate::clips::current(h, "", history.images(&cfg), false).expect("CF_DIB");
                history.capture(image, &cfg);
                let Action::Media(key) = &history.rows("#image", true)[0].2 else {
                    panic!("missing bitmap")
                };
                let (format, bytes) = history.media(key).unwrap();
                assert_eq!(format, 8);
                assert_eq!(*bytes, dib);
            } else if mode.ends_with("-0") {
                let data = if system {
                    assert_ne!(OpenClipboard(h), 0);
                    GetClipboardData(15)
                } else {
                    let bytes = fs::read(packet).unwrap();
                    let handle = GlobalAlloc(GMEM_MOVEABLE, bytes.len());
                    let dst = GlobalLock(handle);
                    assert!(!dst.is_null());
                    std::ptr::copy_nonoverlapping(bytes.as_ptr(), dst.cast(), bytes.len());
                    GlobalUnlock(handle);
                    handle
                };
                assert!(!data.is_null());
                assert_eq!(DragQueryFileW(data, u32::MAX, null_mut(), 0), 2);
                for (i, expected) in files.iter().enumerate() {
                    let mut path = [0u16; 1024];
                    let n = DragQueryFileW(data, i as u32, path.as_mut_ptr(), 1024);
                    assert_eq!(String::from_utf16_lossy(&path[..n as usize]), *expected);
                    fs::copy(expected, base.join("dest").join(names[i])).unwrap();
                }
                if system {
                    CloseClipboard();
                } else {
                    GlobalFree(data);
                }
            } else {
                if system {
                    SendMessageW(h, WM_PASTE, 0, 0);
                } else {
                    let text: Vec<_> = fs::read_to_string(packet)
                        .unwrap()
                        .encode_utf16()
                        .chain([0])
                        .collect();
                    SendMessageW(h, 0xc2, 0, text.as_ptr() as isize);
                }
                let mut text = [0u16; 4096];
                let n = GetWindowTextW(h, text.as_mut_ptr(), 4096);
                let expected = if mode.ends_with("-1") {
                    files.join("\r\n")
                } else {
                    names.join("\r\n")
                };
                assert_eq!(String::from_utf16_lossy(&text[..n as usize]), expected)
            }
        } else {
            fs::create_dir(&base).unwrap();
            fs::create_dir(base.join("dest")).unwrap();
            for (i, file) in files.iter().enumerate() {
                fs::write(file, names[i]).unwrap()
            }
            let mut panel = Panel::default();
            panel.marked.clone_from(&files);
            let mut actions = panel.batch_menu().actions;
            if system {
                actions.push(Action::Media("DIB".into()));
                actions.push(Action::Ignore)
            }
            for (i, action) in actions.into_iter().enumerate() {
                if !system {
                    let data = match &action {
                        Action::BatchFiles => drop_bytes(&files).unwrap(),
                        Action::Text(s) => s.as_bytes().to_vec(),
                        _ => unreachable!(),
                    };
                    fs::write(base.join("packet"), data).unwrap()
                } else {
                    assert!(match action {
                        Action::BatchFiles => set_clipboard(h, 15, &drop_bytes(&files).unwrap()),
                        Action::Text(text) => clipboard(h, &text),
                        Action::Media(_) => set_clipboard(h, 8, &dib),
                        Action::Ignore => private_clipboard(h, "fixture"),
                        _ => false,
                    });
                }
                struct Cleanup(HWND);
                impl Drop for Cleanup {
                    fn drop(&mut self) {
                        unsafe {
                            if OpenClipboard(self.0) != 0 {
                                if GetClipboardOwner() == self.0 {
                                    EmptyClipboard();
                                }
                                CloseClipboard();
                            }
                        }
                    }
                }
                let _cleanup = system.then_some(h).map(Cleanup);
                assert!(
                    Command::new(std::env::current_exe().unwrap())
                        .args(["isolated_batch_paste", "--ignored", "--nocapture"])
                        .creation_flags(0x08000000)
                        .env("WOX_BATCH_READER", format!("{id}-{i}"))
                        .status()
                        .unwrap()
                        .success()
                )
            }
            for item in names {
                for dir in [&base, &base.join("dest")] {
                    assert_eq!(fs::read_to_string(dir.join(item)).unwrap(), item)
                }
            }
            fs::remove_dir_all(base).unwrap()
        }
        DestroyWindow(h);
    }
}
