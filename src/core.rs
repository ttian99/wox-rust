pub const WIDTH: i32 = 800;
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    Menu,
    Custom,
    Registry,
    Packaged,
    File,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct App {
    pub name: String,
    pub id: String,
    pub source: Source,
    pub alias: String,
}
#[derive(Debug)]
pub struct Hit {
    pub index: usize,
    pub score: i32,
    pub marks: Vec<usize>,
}
#[derive(Clone)]
pub enum Action {
    Switch(crate::switcher::Target),
    SystemPage(&'static str),
    Plugin(String, String),
    Settings,
    Exit,
    Cmd(String, bool),
    Text(String),
    Browse(String),
    Ignore,
    Restore(String),
    ClipEdit(String, bool),
    Favorite(App),
    Pin(String),
    Copy(App),
    Locate(App),
    PromptArgs(App),
    RunArgs(App),
    Elevate(App),
    Open(App),
    Rebuild,
}
#[derive(Default)]
pub struct Query {
    pub seq: u64,
    pub raw: String,
    pub keyword: Option<String>,
}
impl Query {
    pub fn update(&mut self, text: &str, keywords: &[&str]) {
        self.seq += 1;
        self.raw = text.to_owned();
        self.keyword = text
            .split_whitespace()
            .next()
            .filter(|k| keywords.contains(k))
            .map(str::to_owned);
    }
    pub fn current(&self, id: u64) -> bool {
        self.seq == id && !self.raw.trim().is_empty()
    }
}
#[test]
fn routing() {
    let mut q = Query::default();
    assert!(!q.current(0));
    q.update("git", &["g"]);
    assert!(q.keyword.is_none());
    q.update("g test", &["g"]);
    assert_eq!(q.keyword.as_deref(), Some("g"));
    assert!(!q.current(1));
    q.update("", &[]);
    assert!(!q.current(2));
    let a = App {
        name: "A".into(),
        id: "1".into(),
        source: Source::Menu,
        alias: String::new(),
    };
    assert_ne!(
        a,
        App {
            id: "2".into(),
            ..a.clone()
        }
    );
}
