use super::*;

pub(super) unsafe fn execute(h: HWND, a: Option<Action>) {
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
                back(h);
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
                    kind: OverlayKind::Standard,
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
        Some(Action::BatchFiles) => {
            let data = PANEL.with_borrow(|p| files::drop_bytes(&p.marked));
            if data.is_some_and(|bytes| set_clipboard(h, 15, &bytes)) {
                back(h);
                ShowWindow(h, SW_HIDE);
            } else {
                failure()
            }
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
