use super::*;
use crate::plugins::package;
use std::path::Path;

use crate::workflow::Step;
enum Target {
    Step(usize, usize, Step),
    Review(std::rc::Rc<std::cell::Cell<bool>>),
    Flow(usize),
    Plugin(std::path::PathBuf),
    Snippet(Option<crate::snippets::Item>),
}
struct Editor {
    title: &'static str,
    body: String,
    file: Option<Target>,
}
unsafe extern "system" fn dialog_proc(h: HWND, msg: u32, a: usize, b: isize) -> isize {
    match msg {
        WM_INITDIALOG => {
            SetWindowLongPtrW(h, GWLP_USERDATA, b);
            let editor = &*(b as *const Editor);
            SetWindowTextW(h, wide(editor.title).as_ptr());
            let mut r: RECT = std::mem::zeroed();
            GetClientRect(h, &mut r);
            let scale = |n| n * GetDpiForWindow(h) as i32 / 96;
            let pad = scale(12);
            let button = scale(96);
            let row = r.bottom - scale(44);
            let font = if matches!(
                editor.file,
                Some(Target::Snippet(_) | Target::Step(..) | Target::Flow(..) | Target::Review(_))
            ) {
                use windows_sys::Win32::Graphics::Gdi::{DEFAULT_GUI_FONT, GetStockObject};
                GetStockObject(DEFAULT_GUI_FONT) as isize
            } else {
                SendMessageW(GetDlgItem(GetWindow(h, GW_OWNER), 132), WM_GETFONT, 0, 0)
            };
            let add = |id: usize, class, style, x, y, width, height, label: &str| {
                let child = CreateWindowExW(
                    0,
                    class,
                    wide(label).as_ptr(),
                    WS_VISIBLE | WS_CHILD | WS_TABSTOP | style,
                    x,
                    y,
                    width,
                    height,
                    h,
                    id as _,
                    GetModuleHandleW(null()),
                    null(),
                );
                SendMessageW(child, WM_SETFONT, font as usize, 1);
                child
            };
            let edit = if let Some(Target::Step(_, _, step)) = &editor.file {
                step_controls(h, step, row, font)
            } else {
                let edit = add(
                    10,
                    w!("EDIT"),
                    WS_BORDER
                        | WS_VSCROLL
                        | ES_MULTILINE as u32
                        | ES_AUTOVSCROLL as u32
                        | ES_WANTRETURN as u32
                        | if matches!(editor.file, None | Some(Target::Review(_))) {
                            ES_READONLY as u32
                        } else {
                            0
                        },
                    pad,
                    pad,
                    r.right - 2 * pad,
                    row - 2 * pad,
                    "",
                );
                SendMessageW(edit, 0xc5, 262144, 0);
                SetWindowTextW(edit, wide(&editor.body).as_ptr());
                edit
            };
            if let Some(Target::Snippet(old)) = &editor.file {
                for (id, x, title, on) in [
                    (11, 12, "代码 / Code", old.as_ref().is_some_and(|x| x.code)),
                    (
                        12,
                        130,
                        "私密 / Private",
                        old.as_ref().is_none_or(|x| x.sensitive),
                    ),
                ] {
                    let control = add(
                        id,
                        w!("BUTTON"),
                        BS_AUTOCHECKBOX as _,
                        scale(x),
                        row,
                        scale(116),
                        scale(30),
                        title,
                    );
                    SendMessageW(control, BM_SETCHECK, on as usize, 0);
                }
            }
            if editor.file.is_some() {
                add(
                    1,
                    w!("BUTTON"),
                    BS_DEFPUSHBUTTON as _,
                    r.right - 2 * (button + pad),
                    row,
                    button,
                    scale(30),
                    if matches!(editor.file, Some(Target::Review(_))) {
                        "下一步 / Next"
                    } else {
                        "保存 / Save"
                    },
                );
            }
            add(
                2,
                w!("BUTTON"),
                0,
                r.right - button - pad,
                row,
                button,
                scale(30),
                "关闭 / Close",
            );
            #[cfg(test)]
            if AUTO.get() {
                if matches!(
                    editor.file,
                    Some(
                        Target::Snippet(_)
                            | Target::Review(_)
                            | Target::Step(..)
                            | Target::Flow(..)
                    )
                ) {
                    PostMessageW(h, WM_CLOSE, 0, 0);
                } else if editor.file.is_some() {
                    SetWindowTextW(edit, w!("{\"prefix\":\"中文🦀\"}"));
                    PostMessageW(h, WM_COMMAND, 1, 0);
                } else {
                    PostMessageW(h, WM_CLOSE, 0, 0);
                }
            }
            SetFocus(edit);
            return 0;
        }
        WM_COMMAND if a & 65535 == 1 => {
            let editor = &*(GetWindowLongPtrW(h, GWLP_USERDATA) as *const Editor);
            if let Some(file) = &editor.file {
                let result = match file {
                    Target::Review(confirmed) => {
                        confirmed.set(true);
                        Ok(())
                    }
                    Target::Step(i, j, step) => {
                        read_step(step, &text(h, 10), &text(h, 11), checked(h, 12))
                            .and_then(|value| crate::panel::save_step(*i, *j, value))
                    }
                    Target::Flow(i) => crate::panel::save_flow(*i, &text(h, 10)),
                    Target::Plugin(path) => package::save_config(path, &text(h, 10)),
                    Target::Snippet(old) => crate::panel::save_snippet(
                        old.as_ref(),
                        &text(h, 10),
                        checked(h, 11),
                        checked(h, 12),
                    ),
                };
                if let Err(e) = result {
                    MessageBoxW(
                        h,
                        wide(&e).as_ptr(),
                        w!("保存失败 / Save failed"),
                        MB_ICONWARNING,
                    );
                    return 1;
                }
            }
            EndDialog(h, 1);
        }
        WM_COMMAND if a & 65535 == 2 => {
            EndDialog(h, 2);
        }
        WM_CLOSE => {
            EndDialog(h, 2);
        }
        _ => return 0,
    }
    1
}
unsafe fn show(h: HWND, editor: Editor) -> Result<(), String> {
    // DLGTEMPLATE with empty menu, default dialog class and no predefined controls.
    let template = [
        WS_CAPTION | WS_SYSMENU | DS_CENTER as u32 | DS_MODALFRAME as u32,
        0,
        0,
        340 << 16,
        210,
        0,
    ];
    let rc = DialogBoxIndirectParamW(
        GetModuleHandleW(null()),
        template.as_ptr().cast(),
        h,
        Some(dialog_proc),
        &editor as *const _ as isize,
    );
    if rc < 0 {
        return Err("无法打开编辑窗口".into());
    }
    Ok(())
}
pub(super) unsafe fn config(h: HWND) -> Result<(), String> {
    let path = text(h, 132);
    let file = Path::new(&path);
    package::manifest(file)?;
    let config = file.with_file_name("config.json");
    let body = package::config_body(&config)?;
    show(
        h,
        Editor {
            title: "插件配置 / config.json · JSON ≤ 16 KiB",
            body,
            file: Some(Target::Plugin(config)),
        },
    )
}

pub(super) unsafe fn uninstall(h: HWND) -> Result<(), String> {
    let raw = text(h, 132);
    let file = Path::new(&raw);
    let root = crate::worker::home().join("plugins");
    let m = package::manifest(file)?;
    let current = panel::config().0;
    for (on, path) in crate::plugins::parse(&current.plugins)?.values() {
        if *on && Path::new(path).parent() == file.parent() {
            return Err("请先停用插件并保存 / Disable and save first".into());
        }
    }
    let message = format!(
        "永久删除 {} v{} 的 EXE、清单和配置？\n{}\nDelete this version and its configuration permanently?",
        m.id,
        m.version,
        file.parent().unwrap().display()
    );
    if MessageBoxW(
        h,
        wide(&message).as_ptr(),
        w!("卸载 / Uninstall"),
        MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
    ) != IDYES
    {
        return Ok(());
    }
    package::uninstall(&root, file)?;
    let entries = lines(&text(h, 129))
        .into_iter()
        .filter(|s| {
            s.split_once(' ')
                .is_none_or(|(_, path)| Path::new(path).parent() != file.parent())
        })
        .collect::<Vec<_>>();
    SetDlgItemTextW(h, 129, wide(&entries.join("\r\n")).as_ptr());
    PLUGIN.reset(h);
    PLUGIN.list(h);
    MessageBoxW(
        h,
        w!("文件已清理，请保存设置更新列表。 / Save settings to update the list."),
        w!("Wox Rust"),
        MB_OK,
    );
    Ok(())
}

pub(super) unsafe fn logs(h: HWND) -> Result<(), String> {
    use std::io::Read;
    let path = text(h, 132);
    let id = format!("{:016x}", crate::plugins::log_id(&path));
    let mut body = String::new();
    for name in ["plugins.log", "plugins.old.log"] {
        let file = crate::worker::home().join(name);
        if !file.is_file() {
            continue;
        }
        let mut raw = String::new();
        std::fs::File::open(file)
            .and_then(|f| f.take(140000).read_to_string(&mut raw))
            .map_err(|e| e.to_string())?;
        for line in raw
            .lines()
            .rev()
            .filter(|s| path.is_empty() || s.split_whitespace().nth(1) == Some(&id))
            .take(200)
        {
            body.push_str(line);
            body.push_str("\r\n");
        }
    }
    if body.is_empty() {
        body = "暂无记录 / No records".into()
    }
    show(
        h,
        Editor {
            title: "运行日志 / Logs · Unix 时间 / ID / ms / 状态 ↓",
            body,
            file: None,
        },
    )
}

#[cfg(test)]
thread_local! {static AUTO:Cell<bool>=const{Cell::new(false)};}
#[test]
fn editor_roundtrip() {
    let file = std::env::temp_dir().join(format!(
        "wox-edit-{:?}.json",
        windows::core::GUID::new().unwrap()
    ));
    AUTO.set(true);
    for path in [Some(file.clone()), None] {
        unsafe {
            show(
                null_mut(),
                Editor {
                    title: "test",
                    body: "{}".into(),
                    file: path.map(Target::Plugin),
                },
            )
            .unwrap();
        }
    }
    unsafe {
        snippet(null_mut(), None).unwrap();
        flow(null_mut(), 0, "开发".into()).unwrap();
        for (_, value) in Step::templates() {
            step(null_mut(), 0, 0, value).unwrap()
        }
        assert!(!preview(null_mut(), "预览".into()).unwrap());
    };
    AUTO.set(false);
    assert_eq!(
        package::config_body(&file).unwrap(),
        r#"{"prefix":"中文🦀"}"#
    );
    std::fs::remove_file(file).unwrap();
}

pub(crate) unsafe fn snippet(h: HWND, old: Option<crate::snippets::Item>) -> Result<(), String> {
    let body = old
        .as_ref()
        .map(|v| {
            format!(
                "{}\r\n{}",
                v.name,
                v.body.replace("\r\n", "\n").replace('\n', "\r\n")
            )
        })
        .unwrap_or_default();
    show(
        h,
        Editor {
            title: "首行名称，下方正文 · {{date}} {{time}} {{clipboard}} · 私密不导出",
            body,
            file: Some(Target::Snippet(old)),
        },
    )
}

pub(crate) unsafe fn flow(h: HWND, i: usize, body: String) -> Result<(), String> {
    show(
        h,
        Editor {
            title: "首行名称，次行快捷键（可留空） · 保存后禁用",
            body,
            file: Some(Target::Flow(i)),
        },
    )
}
pub(crate) unsafe fn preview(h: HWND, body: String) -> Result<bool, String> {
    let confirmed = std::rc::Rc::new(std::cell::Cell::new(false));
    show(
        h,
        Editor {
            title: "工作流预览 · 请检查每个目标和参数",
            body,
            file: Some(Target::Review(confirmed.clone())),
        },
    )?;
    Ok(confirmed.get())
}

pub(crate) unsafe fn step(h: HWND, i: usize, j: usize, value: Step) -> Result<(), String> {
    show(
        h,
        Editor {
            title: "工作流步骤 · 保存后需重新启用",
            body: String::new(),
            file: Some(Target::Step(i, j, value)),
        },
    )
}
fn fields(step: &Step) -> (&'static str, String, Option<(&'static str, String)>) {
    match step {
        Step::Program { path, args } | Step::Script { path, args } => (
            if matches!(step, Step::Script { .. }) {
                "脚本路径 (.ps1)"
            } else {
                "程序路径 (.exe)"
            },
            path.clone(),
            Some(("参数 · 每行一个，含空格无需加引号", args.join("\r\n"))),
        ),
        Step::Folder { path } => ("目录路径", path.clone(), None),
        Step::Url { url } => ("网址 (HTTP / HTTPS)", url.clone(), None),
        Step::Text { text } => (
            "复制到剪贴板的文本",
            text.replace("\r\n", "\n").replace('\n', "\r\n"),
            None,
        ),
        Step::Delay { ms } => ("延时毫秒 (1–30000)", ms.to_string(), None),
        Step::Wait { path, ms, .. } => (
            "等待的文件或目录",
            path.clone(),
            Some(("超时毫秒 (1–30000)", ms.to_string())),
        ),
    }
}
fn read_step(old: &Step, first: &str, second: &str, absent: bool) -> Result<Step, String> {
    let mut s = old.clone();
    let millis = |s: &str| {
        s.trim()
            .parse::<u32>()
            .ok()
            .filter(|m| (1..=30000).contains(m))
            .ok_or("请输入 1–30000 毫秒")
    };
    match &mut s {
        Step::Program { path, args } | Step::Script { path, args } => {
            *path = first.trim().into();
            if second != args.join("\r\n") {
                *args = if second.is_empty() {
                    vec![]
                } else {
                    second
                        .replace("\r\n", "\n")
                        .split('\n')
                        .map(str::to_string)
                        .collect()
                }
            }
        }
        Step::Folder { path } => *path = first.trim().into(),
        Step::Url { url } => *url = first.trim().into(),
        Step::Text { text } => *text = first.into(),
        Step::Delay { ms } => *ms = millis(first)?,
        Step::Wait {
            path,
            ms,
            absent: flag,
        } => {
            *path = first.trim().into();
            *ms = millis(second)?;
            *flag = absent
        }
    }
    Ok(s)
}
unsafe fn step_controls(h: HWND, step: &Step, row: i32, font: isize) -> HWND {
    let mut rc = std::mem::zeroed();
    GetClientRect(h, &mut rc);
    let scale = |n| n * GetDpiForWindow(h) as i32 / 96;
    let pad = scale(12);
    let add = |id: usize, class, style, y, height, value: &str| {
        let child = CreateWindowExW(
            0,
            class,
            wide(value).as_ptr(),
            WS_VISIBLE | WS_CHILD | style,
            pad,
            scale(y),
            rc.right - 2 * pad,
            height,
            h,
            id as _,
            GetModuleHandleW(null()),
            null(),
        );
        SendMessageW(child, WM_SETFONT, font as usize, 1);
        child
    };
    let (label, value, extra) = fields(step);
    let input = |id, y, multi: bool, value: &str| {
        let style = WS_TABSTOP
            | WS_BORDER
            | if multi {
                WS_VSCROLL | (ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN) as u32
            } else {
                ES_AUTOHSCROLL as u32
            };
        let height = if multi {
            row - scale(y + 52)
        } else {
            scale(28)
        };
        let edit = add(id, w!("EDIT"), style, y, height, "");
        SendMessageW(edit, 0xc5, 65536, 0);
        SetWindowTextW(edit, wide(value).as_ptr());
        edit
    };
    add(20, w!("STATIC"), 0, 10, scale(20), label);
    let first = input(10, 34, matches!(step, Step::Text { .. }), &value);
    if let Some((label, value)) = extra {
        add(21, w!("STATIC"), 0, 74, scale(20), label);
        input(11, 98, !matches!(step, Step::Wait { .. }), &value);
        if let Step::Wait { absent, .. } = step {
            add(
                12,
                w!("BUTTON"),
                WS_TABSTOP | BS_AUTOCHECKBOX as u32,
                138,
                scale(26),
                "等待路径消失（不勾选则等待出现）",
            );
            check(h, 12, *absent);
        }
    }
    add(
        22,
        w!("STATIC"),
        0,
        row * 96 / GetDpiForWindow(h) as i32 - 40,
        scale(36),
        "参数与文本可用 {{query}}、{{1}}、{{date}}、{{time}}；程序和脚本路径固定。",
    );
    first
}
#[test]
fn step_fields() {
    for (_, step) in Step::templates() {
        let (_, one, two) = fields(&step);
        let next = read_step(&step, &one, &two.unwrap_or_default().1, false).unwrap();
        assert_eq!(next, step)
    }
    assert!(read_step(&Step::Delay { ms: 1 }, "30001", "", false).is_err())
}
