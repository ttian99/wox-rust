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
        Some(Action::Flow(op)) => {
            if let Err(e) = flow::perform(h, op) {
                PANEL.with_borrow_mut(|p| p.error = e)
            }
        }
        Some(Action::Manage(op)) => {
            back(h);
            match manage(h, op) {
                Ok(()) => input(h, ":snip "),
                Err(e) => PANEL.with_borrow_mut(|p| p.error = e),
            }
        }
        Some(Action::Snippet(name, paste)) => {
            let item = PANEL.with_borrow(|p| p.snippets.as_ref()?.get(&name));
            let exclude = appearance(|cfg| cfg.clip_exclude.clone());
            let private = item
                .as_ref()
                .is_some_and(|i| i.sensitive || i.body.contains("{{clipboard}}"));
            if let Some(body) = item.and_then(|item| item.render(&exclude)) {
                if private && !paste {
                    if private_clipboard(h, &body) {
                        back(h);
                        ShowWindow(h, SW_HIDE);
                    } else {
                        failure()
                    }
                    return;
                }
                execute(
                    h,
                    Some(if paste {
                        Action::Paste(body)
                    } else {
                        Action::Text(body)
                    }),
                )
            } else {
                PANEL.with_borrow_mut(|p| p.error = "变量不可用或内容过长 / Cannot expand".into())
            }
        }
        Some(Action::ClipClear(kind)) => {
            if MessageBoxW(
                h,
                w!("清除此类别的历史（含置顶项）？ / Clear category including pins?"),
                w!("清理 / Clear"),
                MB_YESNO | MB_DEFBUTTON2,
            ) == IDYES
            {
                PANEL.with_borrow_mut(|p| {
                    p.clips.clear_kind(kind);
                    p.search();
                    p.save_clips();
                })
            }
        }
        Some(Action::ClipPause(pause)) => {
            PANEL.with_borrow_mut(|p| p.clips_paused = pause);
            input(h, ":clip ");
        }
        Some(Action::ClipGroup(key, name)) => {
            let ok = PANEL.with_borrow_mut(|p| {
                let ok = p.clips.group(&key, name, p.cfg.clip_limit);
                if ok {
                    p.save_clips()
                }
                ok
            });
            back(h);
            if !ok {
                failure()
            }
        }
        Some(Action::Media(key)) => {
            let item = PANEL.with_borrow(|p| p.clips.media(&key));
            if item.is_some_and(|(fmt, data)| set_clipboard(h, fmt, &data)) {
                back(h);
                ShowWindow(h, SW_HIDE);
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

fn change_book(
    change: impl FnOnce(&mut crate::snippets::Book) -> Result<(), String>,
) -> Result<(), String> {
    let mut next = PANEL
        .with_borrow(|p| p.snippets.clone())
        .ok_or("片段不可用")?;
    change(&mut next)?;
    next.persist(&crate::worker::home())
        .map_err(|_| "片段加密保存失败")?;
    PANEL.with_borrow_mut(|p| p.snippets = Some(next));
    Ok(())
}
pub(crate) fn save_snippet(
    old: Option<&crate::snippets::Item>,
    raw: &str,
    code: bool,
    sensitive: bool,
) -> Result<(), String> {
    let (name, body) = raw
        .split_once('\n')
        .ok_or("首行填写名称，第二行开始填写正文")?;
    change_book(|b| {
        b.update(
            old.map(|x| x.name.as_str()),
            Some(crate::snippets::Item {
                name: name.trim().into(),
                body: body.into(),
                code,
                sensitive,
            }),
        )
    })
}
unsafe fn manage(h: HWND, op: crate::snippets::Op) -> Result<(), String> {
    use crate::snippets::Op;
    match op {
        Op::Edit(name) => crate::settings::plugin_ui::snippet(
            h,
            name.and_then(|s| PANEL.with_borrow(|p| p.snippets.as_ref()?.get(&s))),
        )?,
        Op::Delete(name) => {
            if MessageBoxW(
                h,
                w!("确认删除此片段？"),
                w!("删除 / Delete"),
                MB_YESNO | MB_DEFBUTTON2,
            ) == IDYES
            {
                change_book(|b| b.update(Some(&name), None))?
            }
        }
        Op::Import => {
            if let Some(path) = crate::settings::choose(h, false)? {
                change_book(|b| b.import(std::path::Path::new(&path)))?
            }
        }
        Op::Export => {
            if let Some(dir) = crate::settings::choose(h, true)? {
                let path = PANEL
                    .with_borrow(|p| p.snippets.as_ref()?.export(std::path::Path::new(&dir)).ok())
                    .ok_or("导出失败")?;
                let wide: Vec<u16> = path
                    .as_os_str()
                    .to_string_lossy()
                    .encode_utf16()
                    .chain([0])
                    .collect();
                MessageBoxW(h, wide.as_ptr(), w!("已导出非私密片段 / Exported"), MB_OK);
            }
        }
    }
    Ok(())
}
