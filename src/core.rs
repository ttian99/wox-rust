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
#[derive(Clone, Debug)]
pub struct Hit {
    pub reason: &'static str,
    pub personalized: bool,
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
    Swatch(String, u32),
    Browse(String),
    Ignore,
    Restore(String),
    Flow(crate::workflow::Op),
    Manage(crate::snippets::Op),
    Snippet(String, bool),
    ClipClear(u32),
    ClipPause(bool),
    ClipGroup(String, &'static str),
    Media(String),
    ClipEdit(String, bool),
    Paste(String),
    Preview(String),
    PreviewCopy(std::sync::Arc<str>),
    Favorite(App),
    Pin(String),
    Hide(App),
    Unhide(String),
    Copy(App),
    CopyFile(App),
    BatchFiles,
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
pub fn arguments<'a>(query: &'a str, command: &str) -> Option<&'a str> {
    query
        .trim_start()
        .strip_prefix(command)
        .filter(|s| s.is_empty() || s.starts_with(char::is_whitespace))
}
#[test]
fn command_boundary() {
    assert_eq!(arguments(" :bm　中文", ":bm"), Some("　中文"));
    assert_eq!(arguments(":bm", ":bm"), Some(""));
    assert!(arguments(":bmp", ":bm").is_none());
    assert!(arguments(":plugin", ":plug").is_none());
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
