use crate::{core::Action, tools::Row};
use windows_sys::Win32::{
    Foundation::*, Graphics::Dwm::*, System::Threading::GetCurrentProcessId,
    UI::WindowsAndMessaging::*,
};
#[derive(Clone)]
pub struct Target {
    hwnd: usize,
    pid: u32,
}
fn eligible(h: HWND) -> Option<u32> {
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(h, &mut pid);
        if pid == 0 || pid == GetCurrentProcessId() || IsWindowVisible(h) == 0 {
            return None;
        }
        let style = GetWindowLongW(h, GWL_EXSTYLE) as u32;
        if style & WS_EX_TOOLWINDOW != 0
            || (style & WS_EX_APPWINDOW == 0 && !GetWindow(h, GW_OWNER).is_null())
        {
            return None;
        }
        let mut hidden = 0u32;
        DwmGetWindowAttribute(h, DWMWA_CLOAKED as _, (&mut hidden as *mut u32).cast(), 4);
        (hidden == 0).then_some(pid)
    }
}
unsafe extern "system" fn collect(h: HWND, param: isize) -> i32 {
    let Some(pid) = eligible(h) else { return 1 };
    unsafe {
        let mut chars = [0u16; 1024];
        let len = GetWindowTextW(h, chars.as_mut_ptr(), chars.len() as _) as usize;
        if len > 0 {
            let out = &mut *(param as *mut Vec<(String, Target)>);
            out.push((
                String::from_utf16_lossy(&chars[..len]),
                Target {
                    hwnd: h as usize,
                    pid,
                },
            ));
        }
    }
    1
}
fn filter(windows: Vec<(String, Target)>, term: &str) -> Vec<Row> {
    let term = term.to_lowercase();
    let mut processes = std::collections::HashMap::new();
    let mut rows: Vec<_> = windows
        .into_iter()
        .filter_map(|(title, target)| {
            let exe = processes.entry(target.pid).or_insert_with(|| {
                crate::platform::process_path(target.pid)
                    .and_then(|path| {
                        std::path::Path::new(&path)
                            .file_name()
                            .map(|s| s.to_string_lossy().into_owned())
                    })
                    .unwrap_or_default()
            });
            let text = format!("{title} {exe} PID {}", target.pid).to_lowercase();
            if !term.split_whitespace().all(|word| text.contains(word)) {
                return None;
            }
            let state = if unsafe { IsIconic(target.hwnd as HWND) } != 0 {
                "最小化 / Minimized · "
            } else {
                ""
            };
            Some((
                title,
                format!("{state}{exe} · PID {} · Enter 切换 / Switch", target.pid),
                Action::Switch(target),
            ))
        })
        .collect();
    if rows.is_empty() {
        rows.push((
            "没有匹配窗口 / No windows".into(),
            ":win".into(),
            Action::Ignore,
        ))
    }
    rows
}
pub fn rows(term: &str) -> Vec<Row> {
    let mut items = Vec::new();
    unsafe {
        EnumWindows(
            Some(collect),
            (&mut items as *mut Vec<(String, Target)>) as _,
        );
    }
    filter(items, term)
}
impl Target {
    pub fn activate(self) -> bool {
        let h = self.hwnd as HWND;
        if eligible(h) != Some(self.pid) {
            return false;
        }
        unsafe {
            if IsIconic(h) != 0 {
                ShowWindowAsync(h, SW_RESTORE);
            }
            if SetForegroundWindow(h) != 0 {
                return true;
            }
            // Cross-thread restoration may finish after the foreground request.
            for _ in 0..15 {
                if GetForegroundWindow() == h {
                    return eligible(h) == Some(self.pid);
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            false
        }
    }
}
#[test]
fn window_matches() {
    let target = Target { hwnd: 0, pid: 1 };
    let items = vec![
        ("Project 编辑器".into(), target.clone()),
        ("Mail".into(), target.clone()),
    ];
    assert_eq!(filter(items.clone(), "PID 1").len(), 2);
    let hits = filter(items, "编辑 PRO");
    assert_eq!(hits.len(), 1);
    assert!(matches!(hits[0].2, Action::Switch(_)));
    assert!(!target.activate())
}
