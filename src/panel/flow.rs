use super::*;
use crate::{
    tools::Row,
    workflow::{Book, Op, Result, Step},
};
fn detail(name: &str) -> String {
    format!(":flow /{name}")
}
fn choice(label: &str, note: &str, op: Op) -> Row {
    (label.into(), note.into(), Action::Flow(op))
}
impl Panel {
    pub(super) fn flow_rows(&self, term: &str) -> Vec<Row> {
        let Some(book) = &self.flows else {
            return vec![(
                "工作流不可用".into(),
                "安全模式或 workflows.json 无效".into(),
                Action::Ignore,
            )];
        };
        let mut rows = vec![];
        if term.is_empty() {
            if let Some(run) = &self.run {
                rows.push(choice(
                    &format!("执行中 {} · Enter 取消", run.progress()),
                    "停止后续步骤",
                    Op::Cancel,
                ))
            }
            if let Some(last) = self.flow_log.front() {
                rows.push((
                    last.clone(),
                    "查看本次运行记录".into(),
                    Action::Restore(":flow /log".into()),
                ))
            }
        }
        if term == "/log" && !self.flow_log.is_empty() {
            return self
                .flow_log
                .iter()
                .map(|s| (s.clone(), "返回".into(), Action::Restore(":flow ".into())))
                .collect();
        }
        let filter = term.to_lowercase();
        for (i, f) in book.flows.iter().enumerate() {
            if let Some(raw) = term.strip_prefix('/') {
                let mut parts = raw.split_whitespace();
                if parts.next() != Some(f.name.as_str()) {
                    continue;
                }
                let target = parts.next();
                if target == Some("+") {
                    let mut options = vec![];
                    for (name, step) in Step::templates() {
                        options.push(choice(name, "编辑参数后保存", Op::Add(i, Box::new(step))))
                    }
                    options.push((
                        "返回步骤列表".into(),
                        f.name.clone(),
                        Action::Restore(detail(&f.name)),
                    ));
                    return options;
                }
                if let Some(index) = target
                    .and_then(|x| x.parse::<usize>().ok())
                    .filter(|x| *x < f.steps.len())
                {
                    let mut options =
                        vec![choice("编辑步骤", "编辑步骤参数", Op::Edit(i, Some(index)))];
                    if index > 0 {
                        options.push(choice("上移", "↑", Op::Move(i, index, -1)))
                    }
                    if index + 1 < f.steps.len() {
                        options.push(choice("下移", "↓", Op::Move(i, index, 1)))
                    }
                    if f.steps.len() > 1 {
                        options.push(choice("删除此步", "保存后自动禁用", Op::Remove(i, index)))
                    }
                    options.push((
                        "返回步骤列表".into(),
                        f.name.clone(),
                        Action::Restore(detail(&f.name)),
                    ));
                    return options;
                }
                if f.enabled
                    && crate::tools::aliases(&self.cfg.aliases)
                        .is_ok_and(|a| a.contains_key(&f.name.to_lowercase()))
                {
                    rows.push((
                        "与快捷命令同名，无法调用".into(),
                        "请修改名称".into(),
                        Action::Ignore,
                    ))
                } else if f.enabled
                    && !f.hotkey.is_empty()
                    && !self.flow_keys.values().any(|n| n == &f.name)
                {
                    rows.push((
                        "快捷键冲突或别名重名".into(),
                        f.hotkey.clone(),
                        Action::Ignore,
                    ))
                }
                rows.push(choice("编辑名称和快捷键", &f.name, Op::Edit(i, None)));
                rows.push(choice(
                    if f.enabled {
                        "禁用工作流"
                    } else {
                        "启用工作流"
                    },
                    "编辑后需重新启用",
                    Op::Toggle(i),
                ));
                for (j, step) in f.steps.iter().enumerate() {
                    rows.push((
                        format!("{}. {}", j + 1, step.label()),
                        "编辑 · 上移 · 下移 · 删除".into(),
                        Action::Restore(format!("{} {j}", detail(&f.name))),
                    ))
                }
                rows.push((
                    "添加步骤".into(),
                    "选择类型后编辑".into(),
                    Action::Restore(format!("{} +", detail(&f.name))),
                ));
                rows.push(choice("复制工作流", "副本默认禁用", Op::Duplicate(i)));
                rows.push(choice("删除工作流", &f.name, Op::Delete(i)));
                rows.push((
                    "返回工作流列表".into(),
                    ":flow".into(),
                    Action::Restore(":flow ".into()),
                ));
                return rows;
            }
            if f.name.to_lowercase().contains(&filter) {
                rows.push((
                    format!("@{} · {}", f.name, if f.enabled { "启用" } else { "禁用" }),
                    format!("{} 步 · {} · Enter 编排", f.steps.len(), f.hotkey),
                    Action::Restore(detail(&f.name)),
                ))
            }
        }
        rows.push(choice("新建工作流", "新建后修改名称和步骤", Op::New));
        rows.push(choice(
            "导入工作流",
            "JSON · 默认禁用 · 同名拒绝",
            Op::Import,
        ));
        rows.push(choice("导出工作流", "明文 JSON · 请勿包含密钥", Op::Export));
        rows
    }
}
fn book() -> Result<Book> {
    PANEL
        .with_borrow(|p| p.flows.clone())
        .ok_or_else(|| "工作流不可用".into())
}
fn commit(next: Book) -> Result<()> {
    let aliases = appearance(|cfg| cfg.aliases.clone());
    let names = crate::tools::aliases(&aliases)?;
    if next.flows.iter().any(|f| {
        f.enabled
            && names.contains_key(&f.name.to_lowercase())
            && !PANEL.with_borrow(|p| p.flows.as_ref().is_some_and(|b| b.flows.contains(f)))
    }) {
        return Err("请先解决与快捷命令重名的工作流".into());
    }
    next.save(&crate::worker::home())?;
    PANEL.with_borrow_mut(|p| p.flows = Some(next));
    Ok(())
}
pub(crate) fn save_flow(i: usize, raw: &str) -> Result<()> {
    let mut next = book()?;
    let f = next.flows.get_mut(i).ok_or("工作流不存在")?;
    {
        let mut lines = raw.lines();
        f.name = lines.next().unwrap_or_default().trim().into();
        f.hotkey = lines.next().unwrap_or_default().trim().into();
        if lines.any(|s| !s.trim().is_empty()) {
            return Err("仅支持名称和快捷键两行".into());
        }
    }
    f.enabled = false;
    commit(next)
}
pub(super) unsafe fn perform(h: HWND, op: Op) -> Result<()> {
    if matches!(op, Op::Cancel) {
        PANEL.with_borrow(|p| {
            if let Some(run) = &p.run {
                run.cancel()
            }
        });
        return Ok(());
    }
    if PANEL.with_borrow(|p| p.run.is_some()) {
        return Err("已有工作流运行中，输入 :flow 可取消".into());
    }
    let mut next = book()?;
    let name = match op {
        Op::Import => {
            let Some(path) = crate::settings::choose(h, false)? else {
                return Ok(());
            };
            next.merge(std::path::Path::new(&path), &config().0)?;
            commit(next)?;
            String::new()
        }
        Op::Export => {
            let Some(dir) = crate::settings::choose(h, true)? else {
                return Ok(());
            };
            let path = next.export(std::path::Path::new(&dir))?;
            let wide: Vec<_> = path.to_string_lossy().encode_utf16().chain([0]).collect();
            MessageBoxW(h, wide.as_ptr(), w!("已导出 / Exported"), MB_OK);
            String::new()
        }
        Op::Preview(i, query) => {
            let plan = next.plan(i, &query, &config().0)?;
            let locks = plan.lock_scripts()?;
            if !crate::settings::plugin_ui::preview(h, plan.description()?)? {
                return Ok(());
            }
            if !locks.is_empty()
                && MessageBoxW(
                    h,
                    w!(
                        "此工作流包含 PowerShell 脚本，可使用当前账户权限修改文件。已检查脚本来源和内容，授权本次执行？"
                    ),
                    w!("脚本单次授权"),
                    MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
                ) != IDYES
            {
                return Ok(());
            }
            if MessageBoxW(
                h,
                w!("仅在信任全部目标及参数时继续。执行这一次？"),
                w!("工作流"),
                MB_YESNO | MB_DEFBUTTON2 | MB_ICONWARNING,
            ) == IDYES
            {
                start(h, plan, locks)?
            }
            return Ok(());
        }
        Op::Add(i, step) => {
            let f = next.flows.get(i).ok_or("工作流不存在")?;
            crate::settings::plugin_ui::step(h, i, f.steps.len(), *step)?;
            f.name.clone()
        }
        Op::Edit(i, j) => {
            let f = next.flows.get(i).ok_or("工作流不存在")?;
            if let Some(index) = j {
                crate::settings::plugin_ui::step(
                    h,
                    i,
                    index,
                    f.steps.get(index).ok_or("步骤不存在")?.clone(),
                )?
            } else {
                crate::settings::plugin_ui::flow(h, i, format!("{}\r\n{}", f.name, f.hotkey))?
            }
            book()?.flows.get(i).ok_or("工作流不存在")?.name.clone()
        }
        _ => {
            if matches!(op, Op::Delete(_) | Op::Remove(..))
                && MessageBoxW(
                    h,
                    w!("确认删除选中项？"),
                    w!("工作流"),
                    MB_YESNO | MB_DEFBUTTON2,
                ) != IDYES
            {
                return Ok(());
            }
            let name = next.change(op)?;
            commit(next)?;
            name
        }
    };
    let q = if name.is_empty() {
        ":flow ".into()
    } else {
        detail(&name)
    };
    bind(h);
    input(h, &q);
    Ok(())
}
#[test]
fn order() {
    let mut b = Book::default();
    b.change(Op::New).unwrap();
    b.flows[0].steps.push(Step::Delay { ms: 300 });
    b.change(Op::Toggle(0)).unwrap();
    b.change(Op::Move(0, 1, -1)).unwrap();
    assert!(!b.flows[0].enabled);
    assert_eq!(b.flows[0].steps[0], Step::Delay { ms: 300 });
    b.change(Op::Remove(0, 0)).unwrap();
    assert!(b.change(Op::Remove(0, 0)).is_err());
}

pub(crate) unsafe fn unbind(h: HWND) {
    PANEL.with_borrow_mut(|p| {
        for id in std::mem::take(&mut p.flow_keys).keys() {
            UnregisterHotKey(h, *id as i32);
        }
    })
}
pub(crate) unsafe fn bind(h: HWND) {
    unbind(h);
    PANEL.with_borrow_mut(|p| {
        if let Some(b) = &p.flows {
            let aliases = crate::tools::aliases(&p.cfg.aliases).unwrap_or_default();
            for (i, f) in b.flows.iter().enumerate() {
                if f.enabled
                    && !aliases.contains_key(&f.name.to_lowercase())
                    && let Some((mods, key)) = crate::config::hotkey(&f.hotkey)
                    && Some((mods, key)) != crate::config::hotkey(&p.cfg.hotkey)
                    && !(p.cfg.clips
                        && p.cfg.clip_key
                        && Some((mods, key)) == crate::config::hotkey("Ctrl+Alt+V"))
                    && RegisterHotKey(h, 300 + i as i32, mods, key) != 0
                {
                    p.flow_keys.insert(300 + i, f.name.clone());
                }
            }
        }
    })
}
pub(crate) fn hotkey(id: usize) -> Option<String> {
    PANEL.with_borrow(|p| p.flow_keys.get(&id).cloned())
}
#[test]
fn key_conflict() {
    let mut b = Book::default();
    for i in 0..2 {
        b.change(Op::New).unwrap();
        b.flows[i].hotkey = "Ctrl+Shift+J".into();
    }
    b.change(Op::Toggle(0)).unwrap();
    assert!(b.change(Op::Toggle(1)).is_err());
    assert!(!b.flows[1].enabled);
}

unsafe fn start(
    h: HWND,
    plan: crate::workflow::Flow,
    locks: Vec<crate::workflow::ScriptLock>,
) -> Result<()> {
    if PANEL.with_borrow(|p| p.run.is_some()) {
        return Err("已有工作流运行中，输入 :flow 可取消".into());
    }
    if SetTimer(h, 95, 60, None) == 0 {
        return Err("无法启动计时器".into());
    }
    PANEL.with_borrow_mut(|p| p.run = Some(crate::workflow::Run::start(plan, locks)));
    input(h, ":flow ");
    Ok(())
}
pub(crate) unsafe fn tick(h: HWND) {
    let Some(mut run) = PANEL.with_borrow_mut(|p| p.run.take()) else {
        return;
    };
    let before = run.progress();
    let result = run.advance(|text| private_clipboard(h, text));
    let done = !matches!(result, Ok(false));
    let progress = run.progress();
    let changed = done || before != progress;
    if done {
        KillTimer(h, 95);
    }
    let redraw = PANEL.with_borrow_mut(|p| {
        if done {
            let state = result.err().unwrap_or_else(|| "完成".into());
            p.flow_log
                .push_front(format!("工作流 {progress} · {state}"));
            p.flow_log.truncate(20)
        } else {
            p.run = Some(run)
        }
        if changed && p.overlay.is_none() && p.refine.is_none() && p.query.raw.trim() == ":flow" {
            let pos = p.selected;
            p.search();
            p.navigate(pos as isize);
            true
        } else {
            false
        }
    });
    if redraw {
        refresh(h)
    }
}

#[cfg(test)]
pub(super) unsafe fn exercise(h: HWND) {
    let mut b = Book::default();
    b.change(Op::New).unwrap();
    b.flows[0].name = "开发".into();
    b.flows[0].steps = vec![Step::Delay { ms: 1000 }];
    b.change(Op::Toggle(0)).unwrap();
    PANEL.with_borrow_mut(|p| p.flows = Some(b.clone()));
    input(h, ":flow /开发");
    PANEL.with_borrow(|p| assert!(matches!(p.action(2), Some(Action::Restore(_)))));
    input(h, "@开发 wox-rust");
    PANEL.with_borrow(|p| {
        assert!(matches!(p.action(0),Some(Action::Flow(Op::Preview(0,q))) if q=="wox-rust"))
    });
    start(h, b.flows.remove(0), vec![]).unwrap();
    tick(h);
    PANEL.with_borrow(|p| assert!(matches!(p.action(0), Some(Action::Flow(Op::Cancel)))));
    perform(h, Op::Cancel).unwrap();
    tick(h);
    PANEL.with_borrow(|p| assert!(p.run.is_none() && p.flow_log[0].contains("已取消")));
}

#[cfg(test)]
pub(crate) unsafe fn hotkey_fixture(h: HWND) -> (u32, u32) {
    let mut b = Book::default();
    b.change(Op::New).unwrap();
    b.flows[0].name = "开发".into();
    b.change(Op::Toggle(0)).unwrap();
    for key in ["7", "8", "9"] {
        b.flows[0].hotkey = format!("Ctrl+Alt+Shift+{key}");
        PANEL.with_borrow_mut(|p| p.flows = Some(b.clone()));
        bind(h);
        if hotkey(300).is_some() {
            return crate::config::hotkey(&b.flows[0].hotkey).unwrap();
        }
    }
    panic!("test hotkeys unavailable")
}
pub(crate) fn save_step(i: usize, j: usize, step: Step) -> Result<()> {
    let mut b = book()?;
    let flow = b.flows.get_mut(i).ok_or("工作流不存在")?;
    if j == flow.steps.len() {
        flow.steps.push(step)
    } else {
        *flow.steps.get_mut(j).ok_or("步骤不存在")? = step
    }
    flow.enabled = false;
    commit(b)
}
