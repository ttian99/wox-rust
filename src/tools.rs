use crate::core::Action;
pub type Row = (String, String, Action);
struct Expr<'a>(&'a str);
impl Expr<'_> {
    fn take(&mut self, c: char) -> bool {
        self.0 = self.0.trim_start();
        if let Some(s) = self.0.strip_prefix(c) {
            self.0 = s;
            true
        } else {
            false
        }
    }
    fn parse(&mut self, min: u8, depth: u8) -> Result<f64, &'static str> {
        if depth > 48 {
            return Err("表达式过长");
        }
        let mut x = if self.take('(') {
            let n = self.parse(0, depth + 1)?;
            if !self.take(')') {
                return Err("缺少右括号");
            }
            n
        } else if self.take('-') {
            -self.parse(3, depth + 1)?
        } else if self.take('+') {
            self.parse(3, depth + 1)?
        } else {
            let n = self
                .0
                .bytes()
                .take_while(|c| c.is_ascii_digit() || *c == b'.')
                .count();
            let (value, rest) = self.0.split_at(n);
            self.0 = rest;
            value.parse().map_err(|_| "表达式不完整")?
        };
        loop {
            self.0 = self.0.trim_start();
            let op = self.0.chars().next().unwrap_or(' ');
            let power = match op {
                '+' | '-' => 1,
                '*' | '/' => 2,
                _ => break,
            };
            if power < min {
                break;
            }
            self.0 = &self.0[1..];
            let y = self.parse(power + 1, depth + 1)?;
            x = match op {
                '+' => x + y,
                '-' => x - y,
                '*' => x * y,
                _ if y == 0. => return Err("不能除以零"),
                _ => x / y,
            };
        }
        if x.is_finite() {
            Ok(x)
        } else {
            Err("超出范围")
        }
    }
}
fn calc(q: &str) -> Result<String, &'static str> {
    let mut expr = Expr(q);
    let value = expr.parse(0, 0)?;
    if !expr.0.is_empty() {
        return Err("表达式错误");
    }
    Ok(value.to_string())
}
pub fn valid(q: &str) -> bool {
    (q.to_ascii_lowercase().starts_with("https://")
        || q.to_ascii_lowercase().starts_with("http://"))
        && !q.chars().any(|ch| ch.is_whitespace() || ch.is_control())
        && url::Url::parse(q).is_ok_and(|u| {
            matches!(u.scheme(), "http" | "https")
                && u.host().is_some()
                && u.username().is_empty()
                && u.password().is_none()
        })
}
pub fn route(raw: &str, cfg: &crate::config::Config) -> Vec<Row> {
    let q = raw.trim();
    if raw.trim_start().starts_with(">") {
        if !cfg.shell || !raw.trim_start().starts_with("> ") {
            return vec![(
                "CMD · > command".into(),
                "需要空格并启用 CMD".into(),
                Action::Ignore,
            )];
        }
        let cmd = &raw.trim_start()[2..];
        return vec![if cmd.trim().is_empty() {
            ("CMD".into(), "> echo hello".into(), Action::Ignore)
        } else {
            (
                cmd.into(),
                "CMD · Enter 运行 · Ctrl+O 更多".into(),
                Action::Cmd(cmd.into(), false),
            )
        }];
    }
    match q.to_ascii_lowercase().as_str() {
        "settings" => {
            return vec![(
                "设置 / Settings".into(),
                "Wox Rust".into(),
                Action::Settings,
            )];
        }
        "exit" => return vec![("退出 / Exit".into(), "Wox Rust".into(), Action::Exit)],
        "reindex" => return vec![("更新索引 / Rebuild".into(), "F5".into(), Action::Rebuild)],
        _ => (),
    }

    let (first, term) = q.split_once(char::is_whitespace).unwrap_or((q, ""));
    let key = first.to_lowercase();
    let term = term.trim();
    if key == "b" {
        return vec![(
            "书签尚未启用 / Bookmarks unavailable".into(),
            "P1".into(),
            Action::Ignore,
        )];
    }
    if !cfg.web && cfg.templates.contains_key(&key) {
        return vec![(
            "网页搜索已关闭 / Web search disabled".into(),
            String::new(),
            Action::Ignore,
        )];
    }
    if cfg.web {
        if key == "?" {
            return cfg
                .templates
                .iter()
                .map(|(k, v)| (k.clone(), v.clone(), Action::Restore(format!("{k} "))))
                .collect();
        }
        if let Some(pattern) = cfg.templates.get(&key) {
            if term.is_empty() {
                return vec![(
                    format!("{key} · 输入搜索词"),
                    pattern.clone(),
                    Action::Restore(format!("{key} ")),
                )];
            }
            let encoded: String = url::form_urlencoded::byte_serialize(term.as_bytes()).collect();
            let url = pattern.replace("{q}", &encoded.replace("+", "%20"));
            return vec![(term.into(), url.clone(), Action::Browse(url))];
        }
    }

    if !cfg.links && q.contains("://") {
        return vec![(
            "链接已关闭 / Links disabled".into(),
            String::new(),
            Action::Ignore,
        )];
    }
    if cfg.links
        && (q.to_ascii_lowercase().starts_with("http:")
            || q.to_ascii_lowercase().starts_with("https:"))
    {
        return vec![if valid(q) {
            (
                q.into(),
                if cfg.english {
                    "Open link"
                } else {
                    "打开链接"
                }
                .into(),
                Action::Browse(q.into()),
            )
        } else {
            ("无效链接".into(), q.into(), Action::Ignore)
        }];
    }
    if cfg.calculator
        && q.contains(['+', '-', '*', '/', '(', ')'])
        && q.bytes().any(|c| c.is_ascii_digit())
        && q.chars()
            .all(|c| c.is_ascii_digit() || " .+-*/()".contains(c))
    {
        return vec![match calc(q) {
            Ok(n) => (
                n.clone(),
                if cfg.english {
                    "Enter to copy"
                } else {
                    "回车复制结果"
                }
                .into(),
                Action::Text(n),
            ),
            Err(e) => (e.into(), q.into(), Action::Ignore),
        }];
    }
    vec![]
}
#[test]
fn calculator() {
    for (q, n) in [("5*3-2", "13"), ("-(1+2)*.5", "-1.5"), ("8/2/2", "2")] {
        assert_eq!(calc(q).unwrap(), n)
    }
    for q in ["1/0", "1+", "(1+2", "1..2*3"] {
        assert!(calc(q).is_err())
    }
    assert!(valid("https://example.org/中文"));
    assert!(!valid("file:///x"));
    assert!(!valid("https://"));
}

#[test]
fn web() {
    let mut c = crate::config::Config::default();
    assert!(route("git", &c).is_empty());
    assert!(
        matches!(&route("g 中文 & C++",&c)[0].2,Action::Browse(s) if s.ends_with("%E4%B8%AD%E6%96%87%20%26%20C%2B%2B"))
    );
    for text in [
        "g https://example.org",
        "b https://e.com/{q}",
        "g https://a.com/{q}\nG https://b.com/{q}",
    ] {
        assert!(crate::config::templates(text).is_err())
    }
    c.templates = crate::config::templates("doc https://e.com/{q}").unwrap();
    assert!(matches!(&route("doc rust",&c)[0].2,Action::Browse(s) if s=="https://e.com/rust"));
}

pub fn command(cmd: &str, admin: bool) -> bool {
    use windows_sys::{
        Win32::{
            System::SystemInformation::GetSystemDirectoryW,
            UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
        },
        core::w,
    };
    unsafe {
        let mut path = [0u16; 512];
        let n = GetSystemDirectoryW(path.as_mut_ptr(), 512) as usize;
        if n == 0 || n >= path.len() {
            return false;
        }
        let file: Vec<u16> = path[..n]
            .iter()
            .copied()
            .chain("\\cmd.exe\0".encode_utf16())
            .collect();
        let args: Vec<u16> = format!("/d /s /k \"{cmd}\"")
            .encode_utf16()
            .chain([0])
            .collect();
        ShellExecuteW(
            std::ptr::null_mut(),
            if admin { w!("runas") } else { w!("open") },
            file.as_ptr(),
            args.as_ptr(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        ) as usize
            > 32
    }
}
#[test]
fn command_route() {
    let cfg = crate::config::Config::default();
    assert!(matches!(route(">echo", &cfg)[0].2, Action::Ignore));
    assert!(
        matches!(&route("> echo  \"test\"",&cfg)[0].2,Action::Cmd(cmd,false) if cmd=="echo  \"test\"")
    );
    assert!(matches!(route("reindex", &cfg)[0].2, Action::Rebuild));
}
