mod runner;
pub use runner::{Run, ScriptLock};
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, path::Path};
pub type Result<T> = std::result::Result<T, String>;
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Flow {
    pub name: String,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub hotkey: String,
    pub steps: Vec<Step>,
}
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Step {
    Program {
        path: String,
        #[serde(default)]
        args: Vec<String>,
    },
    Folder {
        path: String,
    },
    Url {
        url: String,
    },
    Text {
        text: String,
    },
    Delay {
        ms: u32,
    },
    Wait {
        path: String,
        ms: u32,
        #[serde(default)]
        absent: bool,
    },
    Script {
        path: String,
        #[serde(default)]
        args: Vec<String>,
    },
}
#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Book {
    pub flows: Vec<Flow>,
}
fn clean(s: &str) -> bool {
    !s.trim().is_empty()
        && s.len() <= 4096
        && !s
            .chars()
            .any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
}
fn device(part: &str) -> bool {
    let stem = part
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    matches!(
        stem.as_str(),
        "CON" | "AUX" | "NUL" | "PRN" | "CONIN$" | "CONOUT$"
    ) || stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"))
        .is_some_and(|n| {
            n.len() == 1 && n.as_bytes()[0].is_ascii_digit() || matches!(n, "¹" | "²" | "³")
        })
}
fn local(path: &str) -> bool {
    let b = path.as_bytes();
    clean(path)
        && b.len() >= 3
        && b[0].is_ascii_alphabetic()
        && b[1] == b':'
        && matches!(b[2], b'/' | b'\\')
        && !path[2..].contains([':', '"', '*', '?', '<', '>', '|'])
        && !path
            .split(['\\', '/'])
            .any(|part| device(part) || part == ".." || part.ends_with([' ', '.']))
}
fn args_ok(args: &[String]) -> bool {
    args.len() <= 32
        && args.iter().all(|v| v.is_empty() || clean(v))
        && args.iter().map(String::len).sum::<usize>() <= 12000
}
impl Step {
    fn valid(&self) -> bool {
        match self {
            Self::Program { path, args } | Self::Script { path, args } => {
                let ext = if matches!(self, Self::Program { .. }) {
                    "exe"
                } else {
                    "ps1"
                };
                local(path)
                    && !interpreter(path)
                    && !path.contains(['{', '}'])
                    && Path::new(path)
                        .extension()
                        .is_some_and(|s| s.eq_ignore_ascii_case(ext))
                    && args_ok(args)
            }
            Self::Folder { path } => local(path),
            Self::Url { url } => clean(url) && crate::tools::valid(url),
            Self::Text { text } => !text.is_empty() && text.len() <= 16384 && !text.contains('\0'),
            Self::Delay { ms } => (1..=30000).contains(ms),
            Self::Wait { path, ms, .. } => local(path) && (1..=30000).contains(ms),
        }
    }
}
impl Book {
    pub fn validate(&self) -> Result<()> {
        let mut names = HashSet::new();
        let mut keys = HashSet::new();
        if self.flows.len() > 64 {
            return Err("最多 64 个工作流".into());
        }
        for f in &self.flows {
            if f.name.eq_ignore_ascii_case("log")
                || f.name.is_empty()
                || f.name.len() > 96
                || !f
                    .name
                    .chars()
                    .all(|ch| ch.is_alphanumeric() || "-_".contains(ch))
                || !names.insert(f.name.to_lowercase())
            {
                return Err("工作流名称无效、重复或使用保留字 log".into());
            }
            if !f.hotkey.is_empty() {
                let key = crate::config::hotkey(&f.hotkey).ok_or("快捷键无效")?;
                if f.enabled && !keys.insert(key) {
                    return Err("工作流快捷键重复".into());
                }
            }
            if !(1..=32).contains(&f.steps.len()) {
                return Err("每个工作流需 1–32 步".into());
            }
            let mut total = 0;
            for (i, step) in f.steps.iter().enumerate() {
                if !step.valid() {
                    return Err(format!("第 {} 步无效，请检查目标、参数或等待时间", i + 1));
                }
                if let Step::Delay { ms } | Step::Wait { ms, .. } = step {
                    total += ms
                }
            }
            if total > 120000 {
                return Err("等待时间合计最多 120 秒".into());
            }
        }
        if serde_json::to_vec(self).map_err(|_| "序列化失败")?.len() > 1048576 {
            return Err("工作流库超过 1 MiB".into());
        }
        Ok(())
    }
}
#[cfg(test)]
fn sample() -> Book {
    Book {
        flows: vec![Flow {
            name: "开发".into(),
            enabled: false,
            hotkey: String::new(),
            steps: vec![Step::Delay { ms: 100 }],
        }],
    }
}
#[test]
fn limits() {
    let mut b = sample();
    b.validate().unwrap();
    assert!(serde_json::from_str::<Step>(r#"{"type":"loop"}"#).is_err());
    assert!(serde_json::from_str::<Step>(r#"{"type":"delay","ms":3,"command":"x"}"#).is_err());
    b.flows[0].steps = vec![Step::Delay { ms: 30000 }; 5];
    assert!(b.validate().is_err());
    assert!(!local(r"\\server\private"));
    assert!(!local(r"C:\..\secret"));
}

use std::fs;
#[derive(Clone)]
pub enum Op {
    Import,
    Export,
    Cancel,
    Preview(usize, String),
    Add(usize, Box<Step>),
    Edit(usize, Option<usize>),
    Move(usize, usize, isize),
    Remove(usize, usize),
    New,
    Duplicate(usize),
    Delete(usize),
    Toggle(usize),
}
impl Book {
    pub fn load(dir: &Path) -> Result<Self> {
        let path = dir.join("workflows.json");
        if !path.try_exists().map_err(|_| "无法访问工作流库")? {
            return Ok(Self::default());
        }
        let b = Self::read_file(&path)?;
        b.validate()?;
        Ok(b)
    }
    fn read_file(path: &Path) -> Result<Self> {
        use std::io::Read;
        let mut data = Vec::new();
        fs::File::open(path)
            .and_then(|f| f.take(1048577).read_to_end(&mut data))
            .map_err(|_| "读取失败")?;
        if data.len() > 1048576 {
            return Err("文件超过 1 MiB".into());
        }
        serde_json::from_slice(&data).map_err(|e| format!("工作流 JSON 无效，第 {} 行", e.line()))
    }
    pub fn save(&self, dir: &Path) -> Result<()> {
        self.validate()?;
        let tmp = dir.join("workflows.json.tmp");
        fs::write(&tmp, serde_json::to_vec(self).map_err(|_| "序列化失败")?)
            .and_then(|_| fs::rename(tmp, dir.join("workflows.json")))
            .map_err(|_| "无法保存工作流库".into())
    }
    pub fn change(&mut self, op: Op) -> Result<String> {
        let mut next = self.clone();
        let items = &mut next.flows;
        let mut name = String::new();
        match op {
            Op::Import | Op::Export | Op::Cancel | Op::Preview(..) | Op::Add(..) | Op::Edit(..) => {
                return Err("请使用编辑器".into());
            }
            Op::Move(i, j, dir) => {
                let f = items.get_mut(i).ok_or("工作流不存在")?;
                let dest = j
                    .checked_add_signed(dir)
                    .filter(|d| *d < f.steps.len() && j < f.steps.len())
                    .ok_or("无法移动")?;
                f.steps.swap(j, dest);
                f.enabled = false;
                name = f.name.clone();
            }
            Op::Remove(i, j) => {
                let f = items.get_mut(i).ok_or("工作流不存在")?;
                if j >= f.steps.len() {
                    return Err("步骤不存在".into());
                }
                f.steps.remove(j);
                f.enabled = false;
                name = f.name.clone();
            }
            Op::New | Op::Duplicate(_) => {
                let mut f = if let Op::Duplicate(i) = op {
                    let mut f = items.get(i).ok_or("工作流不存在")?.clone();
                    f.enabled = false;
                    f.hotkey.clear();
                    f
                } else {
                    Flow {
                        name: "新工作流".into(),
                        enabled: false,
                        hotkey: String::new(),
                        steps: vec![Step::Delay { ms: 500 }],
                    }
                };
                let base: String = f.name.chars().take(20).collect();
                for n in 1..=65 {
                    f.name = format!("{base}_{n}");
                    if !items
                        .iter()
                        .any(|x| x.name.to_lowercase() == f.name.to_lowercase())
                    {
                        break;
                    }
                }
                name = f.name.clone();
                items.push(f);
            }
            Op::Delete(i) => {
                if i >= items.len() {
                    return Err("工作流不存在".into());
                }
                items.remove(i);
            }
            Op::Toggle(i) => {
                let f = items.get_mut(i).ok_or("工作流不存在")?;
                f.enabled = !f.enabled;
                name = f.name.clone();
            }
        }
        next.validate()?;
        *self = next;
        Ok(name)
    }
}
#[test]
fn changes() {
    let dir = std::env::temp_dir().join(format!("wox-flow-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let mut b = Book::default();
    b.change(Op::New).unwrap();
    b.change(Op::Toggle(0)).unwrap();
    b.change(Op::Duplicate(0)).unwrap();
    assert!(!b.flows[1].enabled);
    b.change(Op::Delete(0)).unwrap();
    b.save(&dir).unwrap();
    assert_eq!(Book::load(&dir).unwrap().flows, b.flows);
    fs::remove_file(dir.join("workflows.json")).unwrap();
    fs::remove_dir(dir).unwrap();
}
impl Step {
    pub fn label(&self) -> String {
        match self {
            Self::Program { path, .. } => format!("程序 · {path}"),
            Self::Folder { path } => format!("目录 · {path}"),
            Self::Url { url } => format!("网页 · {url}"),
            Self::Text { .. } => "复制文本".into(),
            Self::Delay { ms } => format!("延时 {ms} ms"),
            Self::Wait { path, .. } => format!("等待 · {path}"),
            Self::Script { path, .. } => format!("脚本 · {path}"),
        }
    }
}
impl Step {
    pub fn templates() -> Vec<(&'static str, Step)> {
        vec![
            (
                "启动程序",
                Self::Program {
                    path: r"C:\Windows\System32\notepad.exe".into(),
                    args: vec![],
                },
            ),
            (
                "打开目录",
                Self::Folder {
                    path: r"C:\Projects\{{query}}".into(),
                },
            ),
            (
                "打开网页",
                Self::Url {
                    url: "https://example.org/?q={{query}}".into(),
                },
            ),
            (
                "复制文本",
                Self::Text {
                    text: "{{date}} {{query}}".into(),
                },
            ),
            ("延时", Self::Delay { ms: 500 }),
            (
                "等待文件或目录",
                Self::Wait {
                    path: r"C:\Projects\ready.txt".into(),
                    ms: 5000,
                    absent: false,
                },
            ),
            (
                "PowerShell 脚本",
                Self::Script {
                    path: r"C:\Scripts\example.ps1".into(),
                    args: vec![],
                },
            ),
        ]
    }
}
use crate::{config::Config, core::Action, tools::Row};
impl Book {
    pub fn matches(&self, q: &str, cfg: &Config) -> Vec<Row> {
        let Some(raw) = q.strip_prefix('@') else {
            return vec![];
        };
        let (key, rest) = raw.split_once(char::is_whitespace).unwrap_or((raw, ""));
        let key = key.to_lowercase();
        let aliases = crate::tools::aliases(&cfg.aliases).unwrap_or_default();
        if aliases.contains_key(&key) {
            return vec![];
        }
        let exact = self
            .flows
            .iter()
            .any(|f| f.enabled && f.name.to_lowercase() == key);
        self.flows
            .iter()
            .enumerate()
            .filter(|(_, f)| {
                let name = f.name.to_lowercase();
                f.enabled
                    && !aliases.contains_key(&name)
                    && if rest.is_empty() && !exact {
                        name.starts_with(&key)
                    } else {
                        name == key
                    }
            })
            .map(|(i, f)| {
                (
                    format!("@{} · 工作流", f.name),
                    format!("{} 步 · Enter 预览", f.steps.len()),
                    Action::Flow(Op::Preview(i, rest.trim().into())),
                )
            })
            .collect()
    }
    pub fn plan(&self, i: usize, q: &str, cfg: &Config) -> Result<Flow> {
        let mut f = self
            .flows
            .get(i)
            .filter(|f| f.enabled)
            .ok_or("未启用")?
            .clone();
        if !q.is_empty() && (!clean(q) || q.len() > 2048) {
            return Err("输入参数过长或包含控制字符".into());
        }
        let mut stamp = unsafe { std::mem::zeroed() };
        unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut stamp) }
        let date = format!("{:04}-{:02}-{:02}", stamp.wYear, stamp.wMonth, stamp.wDay);
        let time = format!(
            "{:02}:{:02}:{:02}",
            stamp.wHour, stamp.wMinute, stamp.wSecond
        );
        let words: Vec<_> = q.split_whitespace().take(9).collect();
        let expand = |template: &str, url: bool| -> Result<String> {
            let mut out = String::new();
            let mut rest = template;
            while let Some((before, tail)) = rest.split_once("{{") {
                out.push_str(before);
                let (key, after) = tail.split_once("}}").ok_or("变量未闭合")?;
                let value = match key {
                    "name" => &f.name,
                    "date" => &date,
                    "time" => &time,
                    "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" => *words
                        .get((key.as_bytes()[0] - b'1') as usize)
                        .ok_or("缺少位置参数")?,
                    "query" if !q.is_empty() => q,
                    "query" => return Err("请在名称后输入参数".into()),
                    _ => return Err("未知变量".into()),
                };
                if url {
                    out.extend(url::form_urlencoded::byte_serialize(value.as_bytes()))
                } else {
                    out.push_str(value)
                }
                if out.len() > 16384 {
                    return Err("展开内容过长".into());
                }
                rest = after;
            }
            out.push_str(rest);
            Ok(out)
        };
        for step in &mut f.steps {
            if matches!(step, Step::Script { .. }) && !cfg.shell {
                return Err("脚本需要开启 CMD 功能".into());
            }
            match step {
                Step::Folder { path } | Step::Wait { path, .. } => *path = expand(path, false)?,
                Step::Url { url } => {
                    if !cfg.links {
                        return Err("请先开启链接功能".into());
                    }
                    let authority = url
                        .split_once("://")
                        .ok_or("网址无效")?
                        .1
                        .split(['/', '?', '#'])
                        .next()
                        .unwrap_or_default();
                    if authority.is_empty() || url.contains('\\') || authority.contains('{') {
                        return Err("网站域名不能使用变量".into());
                    }
                    let before = url::Url::parse(url).map_err(|_| "网址无效")?;
                    *url = expand(url, true)?;
                    if url::Url::parse(url).map_err(|_| "网址无效")?.origin() != before.origin()
                    {
                        return Err("不允许替换目标网站".into());
                    }
                }
                Step::Text { text } => *text = expand(text, false)?,
                Step::Program { args, .. } | Step::Script { args, .. } => {
                    for arg in args {
                        *arg = expand(arg, false)?
                    }
                }
                Step::Delay { .. } => {}
            }
            if !step.valid() {
                return Err("变量展开后步骤无效".into());
            }
        }
        f.description()?;
        Ok(f)
    }
}
impl Flow {
    pub fn description(&self) -> Result<String> {
        let mut out = format!("@{} · {} 步\r\n", self.name, self.steps.len());
        for (i, s) in self.steps.iter().enumerate() {
            out.push_str(&format!(
                "{}. {}\r\n",
                i + 1,
                serde_json::to_string(s).map_err(|_| "无法预览")?
            ));
            if out.len() > 65536 {
                return Err("预览内容超过 64 KiB".into());
            }
        }
        Ok(out)
    }
}
#[test]
fn query() {
    let mut b = sample();
    let cfg = Config {
        links: true,
        ..Default::default()
    };
    assert!(b.matches("@开发 a", &cfg).is_empty());
    b.flows[0].enabled = true;
    b.flows[0].steps = vec![
        Step::Url {
            url: "https://example.org/?q={{query}}".into(),
        },
        Step::Program {
            path: r"C:\x.exe".into(),
            args: vec!["{{query}}".into()],
        },
    ];
    assert_eq!(b.matches("@开发 项目 a", &cfg).len(), 1);
    let plan = b.plan(0, "a &b", &cfg).unwrap();
    assert!(plan.description().unwrap().contains("a+%26b"));
    assert!(matches!(&plan.steps[1],Step::Program{args,..} if args==&["a &b"]));
    assert!(b.plan(0, "", &cfg).is_err())
}

#[test]
fn vars() {
    let mut b = sample();
    b.flows[0].enabled = true;
    b.flows[0].steps = vec![Step::Text {
        text: "{{name}} {{2}} {{1}} {{date}} {{time}}".into(),
    }];
    let cfg = Config::default();
    let p = b.plan(0, "{{date}} Rust", &cfg).unwrap();
    assert!(matches!(&p.steps[0],Step::Text{text} if text.starts_with("开发 Rust {{date}} 20")));
    assert!(b.plan(0, "one", &cfg).is_err());
}

impl Book {
    pub fn merge(&mut self, path: &Path, cfg: &Config) -> Result<()> {
        let mut incoming = Self::read_file(path)?;
        let aliases = crate::tools::aliases(&cfg.aliases)?;
        if incoming.flows.is_empty() {
            return Err("没有可导入的工作流".into());
        }
        for f in &mut incoming.flows {
            f.enabled = false;
            f.hotkey.clear();
            if aliases.contains_key(&f.name.to_lowercase()) {
                return Err("与快捷命令重名，未导入".into());
            }
        }
        let mut next = self.clone();
        next.flows.extend(incoming.flows);
        next.validate()?;
        *self = next;
        Ok(())
    }
    pub fn export(&self, dir: &Path) -> Result<std::path::PathBuf> {
        use std::io::Write;
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        let dest = dir.join(format!("WoxFlows-{stamp}.json"));
        let mut data = self.clone();
        for f in &mut data.flows {
            f.enabled = false;
            f.hotkey.clear()
        }
        let bytes = serde_json::to_vec(&data).map_err(|_| "导出失败")?;
        fs::File::create_new(&dest)
            .and_then(|mut f| f.write_all(&bytes))
            .map_err(|_| "导出失败")?;
        Ok(dest)
    }
}
#[test]
fn import_disabled() {
    let dir = std::env::temp_dir().join(format!("wox-import-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let mut b = sample();
    b.flows[0].enabled = true;
    b.flows[0].hotkey = "Ctrl+Shift+Q".into();
    b.save(&dir).unwrap();
    let cfg = Config::default();
    let mut other = Book::default();
    other.merge(&dir.join("workflows.json"), &cfg).unwrap();
    assert!(!other.flows[0].enabled && other.flows[0].hotkey.is_empty());
    let path = b.export(&dir).unwrap();
    assert!(other.merge(&path, &cfg).is_err());
    assert_eq!(other.flows.len(), 1);
    assert_eq!(Book::read_file(&path).unwrap().flows, other.flows);
    fs::remove_file(path).unwrap();
    fs::remove_file(dir.join("workflows.json")).unwrap();
    fs::remove_dir(dir).unwrap();
}

fn interpreter(path: &str) -> bool {
    let name = Path::new(path)
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase();
    matches!(
        name.as_str(),
        "cmd.exe" | "powershell.exe" | "pwsh.exe" | "wscript.exe" | "cscript.exe" | "mshta.exe"
    )
}

#[test]
fn example_catalog() {
    let mut b: Book = serde_json::from_str(include_str!("../examples/workflows.json")).unwrap();
    let mut cfg = Config::default();
    b.validate().unwrap();
    assert!(b.flows.iter().all(|f| !f.enabled));
    b.change(Op::Toggle(1)).unwrap();
    let plan = b.plan(1, "wox-rust", &cfg).unwrap();
    assert!(matches!(&plan.steps[1],Step::Folder{path} if path==r"C:\Projects\wox-rust"));
    assert!(b.plan(1, r"..\other", &cfg).is_err());
    cfg.aliases = "开发 = text".into();
    assert!(b.matches("@开发", &cfg).is_empty());
}

#[test]
fn boundaries() {
    let mut b = sample();
    b.flows[0].enabled = true;
    b.flows[0].steps = vec![
        Step::Program {
            path: r"C:\a.exe".into(),
            args: vec!["{{query}}".into()],
        },
        Step::Url {
            url: "https://example.org/?q={{query}}".into(),
        },
    ];
    let cfg = Config::default();
    let raw = r#"中文 🦀 " | & ?#% $x"#;
    let plan = b.plan(0, raw, &cfg).unwrap();
    assert!(matches!(&plan.steps[0],Step::Program{args,..}if args==&[raw]));
    let Step::Url { url } = &plan.steps[1] else {
        panic!()
    };
    assert_eq!(
        url::Url::parse(url)
            .unwrap()
            .query_pairs()
            .next()
            .unwrap()
            .1,
        raw
    );
    for v in ["\0", "a\nb", "x\u{202e}"] {
        assert!(b.plan(0, v, &cfg).is_err())
    }
    assert!(b.plan(0, &"x".repeat(2048), &cfg).is_ok());
    assert!(b.plan(0, &"x".repeat(2049), &cfg).is_err());
    for path in [r"C:\con.txt", r"C:\Lpt1", r"C:\a\..\x", r"C:\foo.exe:bar"] {
        assert!(!local(path))
    }
    b.flows[0].steps = vec![Step::Url {
        url: "https:///{{query}}".into(),
    }];
    assert!(b.plan(0, "example.org", &cfg).is_err())
}
