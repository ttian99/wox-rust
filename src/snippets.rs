use crate::{clips::crypt, core::Action, tools::Row};
use serde::{Deserialize, Serialize};
use std::{fs, io, path::Path};

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Item {
    pub name: String,
    pub body: String,
    #[serde(default)]
    pub code: bool,
    #[serde(default = "private_default")]
    pub sensitive: bool,
}
fn private_default() -> bool {
    true
}
#[derive(Default, Clone, Serialize, Deserialize)]
pub struct Book(Vec<Item>);
const LIMIT: usize = 1_048_576;
impl Book {
    fn validate(&self) -> io::Result<()> {
        let mut names = std::collections::HashSet::new();
        if self.0.len() > 200
            || self.0.iter().any(|x| {
                x.name.trim().is_empty()
                    || x.name != x.name.trim()
                    || x.name.chars().any(char::is_control)
                    || x.name.len() > 128
                    || !names.insert(x.name.to_lowercase())
                    || x.body.trim().is_empty()
                    || x.body.contains('\0')
                    || x.body.len() > 32768
            })
            || serde_json::to_vec(self)?.len() > LIMIT
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(())
    }
    pub fn load(dir: &Path) -> io::Result<Self> {
        let path = dir.join("snippets.dpapi");
        if !path.try_exists()? {
            return Ok(Self::default());
        }
        if path.metadata()?.len() > (LIMIT + 4096) as u64 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let book: Self = serde_json::from_slice(&crypt(&fs::read(path)?, false)?)?;
        book.validate()?;
        Ok(book)
    }
    pub fn get(&self, name: &str) -> Option<Item> {
        self.0.iter().find(|x| x.name == name).cloned()
    }
    pub fn rows(&self, term: &str) -> Vec<Row> {
        let term = term.to_lowercase();
        let words: Vec<_> = term.split_whitespace().collect();
        let mut rows: Vec<Row> = self
            .0
            .iter()
            .filter(|x| {
                if words.is_empty() {
                    return true;
                }
                let name = x.name.to_lowercase();
                let body = (!x.sensitive).then(|| x.body.to_lowercase());
                words
                    .iter()
                    .all(|w| name.contains(w) || body.as_ref().is_some_and(|s| s.contains(w)))
            })
            .map(|x| {
                (
                    x.name.clone(),
                    format!(
                        "{}{} · Enter 复制 · Ctrl+Enter 粘贴",
                        if x.sensitive {
                            "私密 / Private · "
                        } else {
                            ""
                        },
                        if x.code {
                            "代码 / Code"
                        } else {
                            "模板 / Template"
                        }
                    ),
                    Action::Snippet(x.name.clone(), false),
                )
            })
            .collect();
        if term.trim().is_empty() {
            for (title, action) in [
                ("新建片段 / New", Op::Edit(None)),
                ("导入片段 / Import", Op::Import),
                ("导出非私密片段 / Export", Op::Export),
            ] {
                rows.push((
                    title.into(),
                    "本地加密 · 私密片段不导出".into(),
                    Action::Manage(action),
                ))
            }
        } else if rows.is_empty() {
            rows.push(("没有匹配片段".into(), ":snip".into(), Action::Ignore))
        }
        rows
    }
}
#[test]
fn multiline() {
    let book = Book(vec![Item {
        name: "示例".into(),
        body: "fn main() {\r\n    你好();\r\n}".into(),
        code: true,
        sensitive: true,
    }]);
    book.validate().unwrap();
    assert!(matches!(book.rows("你好")[0].2, Action::Ignore));
    assert!(book.get("示例").unwrap().body.contains("\r\n    "));
}

impl Item {
    pub fn render(&self, exclude: &str) -> Option<String> {
        let mut clock = unsafe { std::mem::zeroed() };
        unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut clock) };
        let date = format!("{:04}-{:02}-{:02}", clock.wYear, clock.wMonth, clock.wDay);
        let time = format!(
            "{:02}:{:02}:{:02}",
            clock.wHour, clock.wMinute, clock.wSecond
        );
        let mut clip = None;
        if !self.code && self.body.contains("{{clipboard}}") {
            let crate::clips::Sample::Text(value) =
                crate::clips::current(std::ptr::null_mut(), exclude, Default::default(), false)?
            else {
                return None;
            };
            clip = Some(value)
        }
        self.expand(&date, &time, clip.as_deref())
    }
    fn expand(&self, date: &str, time: &str, clip: Option<&str>) -> Option<String> {
        if self.code {
            return Some(self.body.clone());
        }
        let mut out = String::new();
        let mut rest = self.body.as_str();
        while let Some((prefix, tail)) = rest.split_once("{{") {
            out.push_str(prefix);
            if let Some(after) = tail.strip_prefix("date}}") {
                out.push_str(date);
                rest = after
            } else if let Some(after) = tail.strip_prefix("time}}") {
                out.push_str(time);
                rest = after
            } else if let Some(after) = tail.strip_prefix("clipboard}}") {
                out.push_str(clip?);
                rest = after
            } else {
                out.push_str("{{");
                rest = tail
            }
            if out.len() > 65536 {
                return None;
            }
        }
        out.push_str(rest);
        (out.len() <= 65536).then_some(out)
    }
}
#[test]
fn variables() {
    let mut item = Item {
        name: "x".into(),
        body: "{{date}} {{time}}\n{{clipboard}}".into(),
        code: false,
        sensitive: false,
    };
    assert_eq!(
        item.expand("D", "T", Some("{{time}}")).unwrap(),
        "D T\n{{time}}"
    );
    assert!(item.expand("D", "T", None).is_none());
    item.code = true;
    assert_eq!(item.expand("", "", None).unwrap(), item.body);
}

#[derive(Clone)]
pub enum Op {
    Edit(Option<String>),
    Delete(String),
    Import,
    Export,
}
impl Book {
    pub fn persist(&self, dir: &Path) -> io::Result<()> {
        self.validate()?;
        let tmp = dir.join("snippets.dpapi.tmp");
        let data = crypt(&serde_json::to_vec(self)?, true)?;
        fs::write(&tmp, data)?;
        fs::rename(tmp, dir.join("snippets.dpapi"))
    }
    pub fn update(&mut self, old: Option<&str>, value: Option<Item>) -> Result<(), String> {
        if let Some(name) = old {
            let i = self
                .0
                .iter()
                .position(|x| x.name == name)
                .ok_or("记录已变化")?;
            self.0.remove(i);
        }
        if let Some(item) = value {
            self.0.insert(0, item)
        }
        self.validate()
            .map_err(|_| "检查重名、空白、大小或数量限制".into())
    }
    pub fn import(&mut self, file: &Path) -> Result<(), String> {
        use io::Read;
        let mut data = Vec::new();
        fs::File::open(file)
            .and_then(|f| f.take(LIMIT as u64 + 1).read_to_end(&mut data))
            .map_err(|_| "读取失败")?;
        if data.len() > LIMIT {
            return Err("文件超过 1 MiB".into());
        }
        let other: Self = serde_json::from_slice(&data).map_err(|_| "无效的片段 JSON")?;
        self.0.extend(other.0);
        self.validate()
            .map_err(|_| "同名冲突或超过限制，未导入".into())
    }
    pub fn export(&self, dir: &Path) -> io::Result<std::path::PathBuf> {
        use io::Write;
        let path = dir.join(format!(
            "WoxSnippets-{}.json",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis()
        ));
        let public: Vec<_> = self.0.iter().filter(|x| !x.sensitive).collect();
        fs::File::create_new(&path)?.write_all(&serde_json::to_vec(&public)?)?;
        Ok(path)
    }
}
#[test]
fn private_transfer() {
    let dir = std::env::temp_dir().join(format!("wox-snip-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let mut b = Book::default();
    for (name, sensitive) in [("public", false), ("secret", true)] {
        b.update(
            None,
            Some(Item {
                name: name.into(),
                body: "a\nb".into(),
                sensitive,
                code: true,
            }),
        )
        .unwrap()
    }
    b.persist(&dir).unwrap();
    let b = Book::load(&dir).unwrap();
    assert_eq!(b.0.len(), 2);
    let path = b.export(&dir).unwrap();
    assert!(!fs::read_to_string(&path).unwrap().contains("secret"));
    let mut other = Book::default();
    other.import(&path).unwrap();
    assert_eq!(other.0.len(), 1);
    assert!(other.import(&path).is_err());
    fs::remove_dir_all(dir).unwrap()
}

#[test]
fn missing_privacy_flag() {
    let item: Item = serde_json::from_str(r#"{"name":"x","body":"test"}"#).unwrap();
    assert!(item.sensitive)
}
