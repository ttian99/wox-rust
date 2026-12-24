use crate::{
    core::Action,
    tools::{Row, valid},
};
use serde_json::Value;
use std::{collections::HashSet, fs, path::Path, time::Instant};
struct Bookmark {
    title: String,
    url: String,
    source: String,
    key: String,
}
#[derive(Default)]
pub struct Library {
    loaded: Option<Instant>,
    items: Vec<Bookmark>,
}
fn visit(node: &Value, source: &str, seen: &mut HashSet<String>, out: &mut Vec<Bookmark>) {
    let name = node["name"].as_str().unwrap_or("").trim();
    if let Some(children) = node["children"].as_array() {
        let folder = format!("{source} / {name}");
        for child in children {
            visit(child, &folder, seen, out)
        }
    } else if let Some(url) = node["url"].as_str() {
        if valid(url) && seen.insert(url.into()) {
            out.push(Bookmark {
                title: if name.is_empty() { url } else { name }.into(),
                url: url.into(),
                source: source.into(),
                key: format!("{name} {source} {url}").to_lowercase(),
            })
        }
    }
}
impl Library {
    fn load(&mut self, base: &Path) {
        self.items.clear();
        let mut seen = HashSet::new();
        for (browser, path) in [
            ("Chrome", "Google/Chrome/User Data"),
            ("Edge", "Microsoft/Edge/User Data"),
        ] {
            let Ok(dirs) = fs::read_dir(base.join(path)) else {
                continue;
            };
            for dir in dirs.flatten() {
                let profile = dir.file_name().to_string_lossy().into_owned();
                if profile != "Default" && !profile.starts_with("Profile ") {
                    continue;
                }
                let file = dir.path().join("Bookmarks");
                if !fs::metadata(&file).is_ok_and(|m| m.len() < 32 * 1024 * 1024) {
                    continue;
                }
                let Ok(bytes) = fs::read(file) else { continue };
                let Ok(data) = serde_json::from_slice::<Value>(&bytes) else {
                    continue;
                };
                if let Some(roots) = data["roots"].as_object() {
                    for node in roots.values() {
                        visit(
                            node,
                            &format!("{browser} · {profile}"),
                            &mut seen,
                            &mut self.items,
                        );
                    }
                }
            }
        }
        self.loaded = Some(Instant::now());
    }
    pub fn search(&mut self, base: &Path, term: &str) -> Vec<Row> {
        if self.loaded.is_none_or(|t| t.elapsed().as_secs() >= 60) {
            self.load(base)
        }
        let term = term.to_lowercase();
        let mut rows: Vec<_> = self
            .items
            .iter()
            .filter(|b| term.split_whitespace().all(|w| b.key.contains(w)))
            .take(60)
            .map(|b| {
                (
                    b.title.clone(),
                    format!("{}  ·  {}", b.source, b.url),
                    Action::Browse(b.url.clone()),
                )
            })
            .collect();
        if rows.is_empty() {
            rows.push((
                "未找到书签 / No bookmarks".into(),
                "Chrome · Edge".into(),
                Action::Ignore,
            ))
        }
        rows
    }
}
#[test]
fn local_profiles() {
    let root = std::env::temp_dir().join(format!("wox-bm-{}", std::process::id()));
    for (folder, site) in [
        ("Google/Chrome/User Data/Default", "one"),
        ("Microsoft/Edge/User Data/Profile 1", "two"),
    ] {
        let dir = root.join(folder);
        fs::create_dir_all(&dir).unwrap();
        let data = serde_json::json!({"roots":{"bar":{"name":"收藏","children":[{"name":"新闻","url":format!("https://{site}.example.org")},{"url":"javascript:void(0)"}]}}});
        fs::write(dir.join("Bookmarks"), data.to_string()).unwrap();
    }
    let mut lib = Library::default();
    assert_eq!(lib.search(&root, "").len(), 2);
    assert!(
        matches!(&lib.search(&root,"新闻 Edge")[0].2,Action::Browse(url) if url.contains("two"))
    );
    fs::remove_dir_all(root).unwrap();
}
