use super::*;

impl Panel {
    // Reserved IDs cannot collide with absolute Windows paths or AppsFolder IDs.
    pub(super) fn saved_row(&self, app: App, tag: &str) -> crate::tools::Row {
        let title = app.name.clone();
        if let Some(q) = app.id.strip_prefix("wox:query:") {
            return (title, format!("{tag}{q}"), Action::Restore(q.to_owned()));
        }
        (title, format!("{tag}{}", app.id), Action::Open(app))
    }
    pub(super) fn query_favorite(&self, n: usize) -> Option<App> {
        if self.overlay.is_some() || !self.error.is_empty() {
            return None;
        }
        let hit = self.hits.get(n)?;
        let item = &self.rows_data[hit.index];
        let q = match self.tools.get(hit.index)? {
            Action::Cmd(cmd, false) => format!("> {cmd}"),
            Action::Browse(url) if crate::tools::valid(url) => url.clone(),
            Action::Restore(q)
                if q.starts_with("> ") || crate::filters::explicit(q) || crate::tools::valid(q) =>
            {
                q.clone()
            }
            _ => return None,
        };
        if q.encode_utf16().count() > 1024 {
            return None;
        }
        Some(App {
            name: item.name.clone(),
            id: format!("wox:query:{q}"),
            source: Source::File,
            alias: String::new(),
        })
    }
}
#[test]
fn saved_queries_require_confirmation() {
    let mut p = Panel::default();
    p.cfg.home_mode = 2;
    p.cfg.shell = true;
    p.cfg.links = true;
    for q in ["> echo  hello", "https://example.org/"] {
        p.query.update(q, &[]);
        p.search();
        let app = p.query_favorite(0).unwrap();
        p.records.favorite(app.id.clone(), app.name);
        p.cfg.shell = false;
        p.cfg.links = false;
        p.query.update("", &[]);
        p.search();
        let n = (0..p.hits.len())
            .find(|&n| matches!(p.action(n),Some(Action::Restore(s)) if s==q))
            .unwrap();
        assert_eq!(p.query_favorite(n).unwrap().id, app.id);
        p.cfg.links = true;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Category {
    Apps,
    Files,
    Web,
    Commands,
    Plugins,
    Tools,
}
impl Category {
    pub(super) fn label(self, en: bool) -> &'static str {
        let (zh, us) = match self {
            Self::Apps => ("程序", "Apps"),
            Self::Files => ("文件", "Files"),
            Self::Web => ("网页", "Web"),
            Self::Commands => ("命令", "Commands"),
            Self::Plugins => ("插件", "Plugins"),
            Self::Tools => ("工具", "Tools"),
        };
        if en { us } else { zh }
    }
}
impl Panel {
    pub(super) fn category(&self, index: usize) -> Category {
        use Category::*;
        let app = match self.tools.get(index) {
            None => &self.rows_data[index],
            Some(Action::Open(a)) => a,
            Some(Action::Browse(_)) => return Web,
            Some(Action::Plugin(..)) => return Plugins,
            Some(Action::Restore(q)) => {
                return match q.trim() {
                    ":app" | "b *" => Apps,
                    s if crate::filters::explicit(s) => Files,
                    ":dir" | "cd" | ":file" | ":folder" | ":es" => Files,
                    ":bm" | ":web" => Web,
                    ":plug" => Plugins,
                    s if s.starts_with("> ") || s == "@" => Commands,
                    s if crate::tools::valid(s) => Web,
                    _ => Tools,
                };
            }
            Some(Action::Cmd(..) | Action::SystemPage(_) | Action::Settings | Action::Exit) => {
                return Commands;
            }
            _ => return Tools,
        };
        if app.source != Source::File || crate::program::candidate(app) {
            Apps
        } else {
            Files
        }
    }
}

impl Panel {
    pub(super) fn tool_menu(&self, n: usize) -> Option<Overlay> {
        let mut items = vec![];
        let target = self.hits.get(n).map(|hit| &self.rows_data[hit.index]);
        match self.action(n) {
            Some(Action::Cmd(cmd, false)) => {
                items.push(("运行 / Run", Action::Cmd(cmd.clone(), false)));
                items.push((
                    "以管理员身份运行 / Run as administrator",
                    Action::Cmd(cmd, true),
                ));
            }
            Some(Action::Browse(url)) => {
                items.push(("打开网页 / Open link", Action::Browse(url.clone())));
                items.push(("复制网址 / Copy URL", Action::Text(url)));
            }
            Some(act @ (Action::Restore(_) | Action::Text(_) | Action::Swatch(..))) => {
                items.push(("选择 / Select", act));
            }
            _ => {}
        }
        if let Some(app) = self.query_favorite(n) {
            let saved = self.records.favorites.contains_key(&app.id);
            items.push((
                if saved {
                    "取消收藏 / Remove favorite    Ctrl+D"
                } else {
                    "添加收藏 / Add favorite    Ctrl+D"
                },
                Action::Favorite(app),
            ));
        }
        items.extend([
            ("快捷入口 / Commands", Action::Restore(": ".into())),
            ("收藏 / Favorites", Action::Restore("b ".into())),
            ("设置 / Settings", Action::Settings),
        ]);
        let (entries, actions) = items
            .into_iter()
            .map(|(name, action)| {
                (
                    App {
                        name: name.into(),
                        id: target.map_or("Wox Rust", |a| a.name.as_str()).to_owned(),
                        source: Source::File,
                        alias: String::new(),
                    },
                    action,
                )
            })
            .unzip();
        Some(Overlay {
            kind: OverlayKind::Standard,
            entries,
            actions,
            selected: target.map(|a| a.id.clone()).unwrap_or_default(),
            raw: self.query.raw.clone(),
            files: self.files.clone(),
        })
    }
}

impl Panel {
    pub(super) fn tab(&mut self, reverse: bool) {
        let delta = if reverse { -1 } else { 1 };
        if self.overlay.is_none() && !self.hits.is_empty() {
            let mut groups = Vec::with_capacity(6);
            let current = self.category(self.hits[self.selected].index);
            for (n, hit) in self.hits.iter().enumerate() {
                let cat = self.category(hit.index);
                if !groups.iter().any(|&(c, _)| c == cat) {
                    groups.push((cat, n))
                }
            }
            if groups.len() > 1
                && let Some(pos) = groups.iter().position(|&(c, _)| c == current)
            {
                let dest =
                    groups[(pos as isize + delta).rem_euclid(groups.len() as isize) as usize].1;
                self.navigate(dest as isize - self.selected as isize);
                return;
            }
        }
        self.navigate(delta)
    }
}
#[test]
fn category_cycle_and_edges() {
    let mut p = Panel::default();
    p.query.update(":", &[]);
    p.search();
    let first = p.category(p.hits[0].index);
    p.tab(false);
    assert_ne!(p.category(p.hits[p.selected].index), first);
    p.tab(true);
    assert_eq!(p.selected, 0);
    p.grouped = true;
    p.search();
    assert!(
        p.hits
            .windows(2)
            .all(|pair| p.category(pair[0].index) <= p.category(pair[1].index))
    );
    p.navigate(isize::MAX);
    assert_eq!(p.selected + 1, p.hits.len());
    p.navigate(isize::MIN);
    assert_eq!((p.selected, p.top), (0, 0));
}

type Recall = Option<(String, usize)>;
impl Panel {
    pub(super) fn history_step(&self, older: bool) -> Option<(String, Recall)> {
        if self.refine.is_some() || self.overlay.is_some() || self.records.disabled {
            return None;
        }
        let (draft, i) = self
            .recall
            .clone()
            .unwrap_or_else(|| (self.query.raw.clone(), 0));
        if !older && i == 0 {
            return None;
        }
        if !older && i == 1 {
            return Some((draft, None));
        }
        let next = if older { i + 1 } else { i - 1 };
        Some((
            self.records.recent.get(next - 1)?.clone(),
            Some((draft, next)),
        ))
    }
}
#[test]
fn recall_restores_draft() {
    let mut p = Panel::default();
    p.query.update("草稿", &[]);
    p.records.record("first", "a");
    p.records.record("second", "b");
    let (q, state) = p.history_step(true).unwrap();
    assert_eq!(q, "second");
    p.recall = state;
    p.query.update(&q, &[]);
    assert_eq!(p.history_step(true).unwrap().0, "first");
    assert_eq!(p.history_step(false).unwrap(), ("草稿".into(), None));
    p.records.toggle();
    assert!(p.history_step(true).is_none());
}

#[test]
fn refine_late_files() {
    let mut p = Panel::default();
    p.query.update("demo", &[]);
    p.refine = Some("work PDF".into());
    p.accept(
        1,
        Ok(vec![r"C:\demo.txt".into(), r"C:\work\demo.pdf".into()]),
    );
    assert_eq!(p.hits.len(), 1);
    p.navigate(0);
    p.accept(
        1,
        Ok(vec![
            r"C:\work\demo2.pdf".into(),
            r"C:\work\demo.pdf".into(),
        ]),
    );
    assert!(matches!(p.action(p.selected),Some(Action::Open(app)) if app.id==r"C:\work\demo.pdf"));
    assert_eq!(p.query.raw, "demo");
}

#[test]
fn click_rejects_changed_row() {
    let mut p = Panel::default();
    p.query.update("demo", &[]);
    p.accept(1, Ok(vec![r"C:\demo.txt".into()]));
    let down = p.press_target(0).unwrap();
    p.locked = false;
    p.accept(1, Ok(vec![r"C:\demo2.txt".into()]));
    assert_ne!(Some(down), p.press_target(0));
}
