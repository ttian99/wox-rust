use super::*;

impl Panel {
    pub(super) fn search(&mut self) {
        self.collect_results();
        if self.overlay.is_none() {
            if self.refine.is_some() {
                self.candidates.clone_from(&self.hits)
            } else {
                self.candidates.clear()
            }
        }
        self.filter_results()
    }
    pub(super) fn filter_results(&mut self) {
        if self.overlay.is_none()
            && let Some(filter) = &self.refine
            && !filter.trim().is_empty()
        {
            let selected = self.hits.get(self.selected).map(|h| h.index);
            let lower = filter.to_lowercase();
            self.hits.retain(|hit| {
                let app = &self.rows_data[hit.index];
                let name = app.name.to_lowercase();
                let detail = app.id.to_lowercase();
                lower
                    .split_whitespace()
                    .all(|term| name.contains(term) || detail.contains(term))
            });
            self.selected = if self.locked {
                self.hits
                    .iter()
                    .position(|h| Some(h.index) == selected)
                    .unwrap_or_default()
            } else {
                0
            };
            self.top = self.selected.saturating_sub(self.rows() - 1);
        }
        if self.grouped && self.overlay.is_none() && !sorted_query(&self.query.raw) {
            let selected = self.hits.get(self.selected).map(|hit| hit.index);
            let mut hits = std::mem::take(&mut self.hits);
            hits.sort_by_key(|hit| self.category(hit.index));
            self.hits = hits;
            if self.locked
                && let Some(pos) = self.hits.iter().position(|h| Some(h.index) == selected)
            {
                self.selected = pos;
                self.top = pos.saturating_sub(self.rows() - 1);
            }
        }
    }
    fn collect_results(&mut self) {
        self.hover = None;
        if let Some(o) = &self.overlay {
            if let [Action::RunArgs(app)] = o.actions.as_slice() {
                self.selected = 0;
                self.top = 0;
                self.hits = vec![Hit {
                    reason: "",
                    personalized: false,
                    index: 0,
                    score: 0,
                    marks: vec![],
                }];
                self.rows_data = vec![App {
                    name: format!("{}  ·  输入启动参数 / Arguments", app.name),
                    id: app.id.clone(),
                    source: app.source.clone(),
                    alias: String::new(),
                }];
                return;
            }
            self.rows_data = o.entries.clone();
            self.hits = Index::new(o.entries.clone(), false).find_or_all(&self.query.raw);
            self.selected = 0;
            self.top = 0;
            return;
        }
        self.tools.clear();
        if crate::core::arguments(&self.query.raw, ":clip").is_some()
            && self.clips.expire(self.cfg.clip_minutes)
        {
            self.save_clips();
        }
        let q = self.query.raw.trim();
        if crate::core::arguments(q, ":clip").is_none() {
            self.clips.reset_sequence()
        }
        let app_scope = crate::core::arguments(q, ":app").map(str::trim);
        let rows = if app_scope.is_some() {
            vec![]
        } else if let Some(term) = crate::core::arguments(q, ":plug") {
            if self.external.is_empty() {
                crate::plugins::rows(&self.cfg.plugins, term)
            } else {
                self.external.clone()
            }
        } else if crate::core::arguments(q, ":dir").is_some() {
            if self.external.is_empty() {
                vec![(
                    "读取常用目录 / Loading folders…".into(),
                    "cd @work".into(),
                    Action::Ignore,
                )]
            } else {
                self.external.clone()
            }
        } else if crate::core::arguments(q, ":bm").is_some() {
            if !self.cfg.links {
                vec![(
                    "链接已关闭 / Links disabled".into(),
                    "设置 → 搜索来源 / Settings → Sources".into(),
                    Action::Ignore,
                )]
            } else if self.external.is_empty() {
                vec![(
                    "读取书签 / Loading bookmarks…".into(),
                    "Chrome · Edge".into(),
                    Action::Ignore,
                )]
            } else {
                self.external.clone()
            }
        } else if q.is_empty() {
            self.home_rows()
        } else if let Some(filter) = crate::core::arguments(q, ":hidden") {
            let filter = filter.trim().to_lowercase();
            let mut rows: Vec<_> = self
                .records
                .hidden
                .iter()
                .filter(|(id, name)| id.contains(&filter) || name.to_lowercase().contains(&filter))
                .map(|(id, name)| {
                    (
                        format!("恢复 / Restore · {name}"),
                        id.clone(),
                        Action::Unhide(id.clone()),
                    )
                })
                .collect();
            if rows.is_empty() {
                rows.push((
                    "没有隐藏项 / No hidden matches".into(),
                    String::new(),
                    Action::Ignore,
                ));
            }
            rows
        } else if let Some(term) = crate::core::arguments(q, ":flow") {
            self.flow_rows(term.trim())
        } else if let Some(term) = crate::core::arguments(q, ":snip") {
            self.snippets.as_ref().map_or_else(
                || {
                    vec![(
                        "片段不可用 / Unavailable".into(),
                        "安全模式或解密失败".into(),
                        Action::Ignore,
                    )]
                },
                |b| b.rows(term),
            )
        } else if let Some(filter) = crate::core::arguments(q, ":clip") {
            match filter.trim() {
                "/stats" if self.cfg.clips => self.clips.stats(&self.cfg),
                "/pause" | "/resume" if self.cfg.clips => {
                    let pause = filter.trim() == "/pause";
                    vec![(
                        if pause {
                            "暂停记录 / Pause"
                        } else {
                            "恢复记录 / Resume"
                        }
                        .into(),
                        "仅本次运行，保留已有记录".into(),
                        Action::ClipPause(pause),
                    )]
                }
                _ => {
                    let mut rows = self.clips.rows(filter, self.cfg.clips);
                    if self.clips_paused {
                        for (_, hint, _) in &mut rows {
                            hint.insert_str(0, "已暂停 · :clip /resume · ")
                        }
                    }
                    rows
                }
            }
        } else if let Some(term) = crate::core::arguments(q, ":saved") {
            self.saved(term.trim())
        } else if q.eq_ignore_ascii_case("b") || q.starts_with("b ") || q.starts_with("B ") {
            self.saved(q[1..].trim())
        } else if crate::worker::navigation(&self.query.raw).is_some() {
            let mut entries: Vec<_> = self
                .files
                .iter()
                .map(|id| {
                    let name = std::path::Path::new(id)
                        .file_name()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_else(|| id.clone());
                    (
                        name.clone(),
                        format!("{id}  ·  Tab 补全 / Complete  ·  Ctrl+→ 浏览"),
                        Action::Open(App {
                            name,
                            id: id.clone(),
                            alias: String::new(),
                            source: Source::File,
                        }),
                    )
                })
                .collect();
            if entries.is_empty() {
                entries.push((
                    "目录导航 / Folders".into(),
                    if self.offline {
                        "目录不可访问"
                    } else if self.pending {
                        "正在读取…"
                    } else {
                        "cd C:\\  ·  Ctrl+↑ 上级  ·  无匹配目录"
                    }
                    .into(),
                    Action::Ignore,
                ))
            }
            entries
        } else {
            let mut rows = crate::tools::route(&self.query.raw, &self.cfg);
            if let Some(book) = &self.flows {
                let mut workflows = book.matches(q, &self.cfg);
                if !workflows.is_empty() {
                    if rows.len() == 1 && rows[0].1 == "@alias" {
                        rows.clear()
                    }
                    workflows.append(&mut rows);
                    rows = workflows;
                }
            }
            rows
        };
        if !rows.is_empty() {
            self.hits.clear();
            self.rows_data.clear();
            self.selected = 0;
            self.top = 0;
            for (index, (name, id, action)) in rows.into_iter().enumerate() {
                let marks = file_marks(
                    &name,
                    q.split_once(char::is_whitespace)
                        .map_or(q, |(_, tail)| tail),
                );
                self.tools.push(action);
                self.rows_data.push(App {
                    name,
                    id,
                    alias: String::new(),
                    source: Source::File,
                });
                self.hits.push(Hit {
                    reason: "",
                    personalized: false,
                    index,
                    score: 0,
                    marks,
                });
            }
            return;
        }
        let old = if self.locked {
            self.hits
                .get(self.selected)
                .map(|h| self.rows_data[h.index].id.clone())
        } else {
            None
        };
        self.rows_data.clear();
        self.hits = if self.cfg.programs && !crate::filters::explicit(q) {
            crate::worker::guarded(|| self.idx.candidates(app_scope.unwrap_or(q)))
                .unwrap_or_default()
        } else {
            vec![]
        };
        let programs = &self.idx.apps;
        let mut files = Vec::with_capacity(self.files.len());
        let q = self.query.raw.trim();
        // Only absolute local paths participate in ordinary search. Commands stay behind @.
        if app_scope.is_none()
            && !q.is_empty()
            && !self.cfg.aliases.is_empty()
            && self.cfg.programs
            && !crate::filters::explicit(q)
            && let Ok(aliases) = crate::tools::aliases(&self.cfg.aliases)
        {
            let prefix = q.to_lowercase();
            for (key, id) in aliases
                .range(prefix.clone()..)
                .take_while(|(name, _)| name.starts_with(&prefix))
            {
                if !std::path::Path::new(id).is_absolute() || id.starts_with(['\\', '/']) {
                    continue;
                }
                let bonus = if *key == prefix { 1200 } else { 760 };
                if let Some(hit) = self.hits.iter_mut().find(|hit| {
                    programs
                        .get(hit.index)
                        .is_some_and(|a| a.id.eq_ignore_ascii_case(id))
                }) {
                    if hit.score < bonus {
                        hit.score = bonus;
                        hit.reason = "别名/Alias";
                    }
                } else {
                    self.hits.push(Hit {
                        reason: "别名/Alias",
                        personalized: false,
                        index: programs.len() + files.len(),
                        marks: vec![],
                        score: bonus,
                    });
                    files.push(App {
                        name: std::path::Path::new(id)
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned(),
                        id: id.to_string(),
                        alias: String::new(),
                        source: Source::File,
                    });
                }
            }
        }
        for (n, id) in self
            .files
            .iter()
            .filter(|_| app_scope.is_none())
            .enumerate()
        {
            let name = std::path::Path::new(id)
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let marks = file_marks(&name, q);
            let score = if name.eq_ignore_ascii_case(q) {
                850
            } else {
                300
            } - n as i32;
            self.hits.push(Hit {
                reason: "文件/File",
                personalized: false,
                index: programs.len() + files.len(),
                marks,
                score,
            });
            files.push(App {
                name,
                id: id.clone(),
                source: Source::File,
                alias: String::new(),
            });
        }
        let app = |i: usize| {
            if i < programs.len() {
                &programs[i]
            } else {
                &files[i - programs.len()]
            }
        };
        self.hits
            .retain(|h| !self.records.is_hidden(&app(h.index).id));
        let pin = self.records.pins.get(&crate::records::keyword(q));
        let sorted = sorted_query(q);
        let preferred = self.records.preferred(q);
        let today = crate::records::today();
        for hit in &mut self.hits {
            if sorted {
                hit.score = -(hit.index as i32);
                continue;
            }
            let id = &app(hit.index).id;
            let count = self.records.counts.get(id).copied().unwrap_or_default();
            let mut signal = 0;
            if !self.records.disabled && count > 0 {
                signal += usage_bonus(count, app(hit.index).source != Source::File);
                if let Some(pos) = self
                    .records
                    .launches
                    .iter()
                    .position(|(recent, _)| recent == id)
                {
                    signal += 40 - 2 * pos as i32;
                }
            }
            if preferred == Some(id) {
                signal += 65;
            }
            let age = self
                .records
                .last_used
                .get(id)
                .map_or(0, |d| today.saturating_sub(*d));
            let weight = crate::records::decay(signal, age);
            hit.score += weight;
            hit.personalized = weight > 0;
            if pin == Some(id) {
                hit.reason = "置顶/Pinned";
                hit.personalized = false;
                hit.score = 10000
            }
        }
        let rank = |h: &Hit| (-h.score, h.index);
        // Compare after scoring so an explicit pin wins over another source.
        if !files.is_empty() || self.idx.has_duplicates {
            let mut winners = std::collections::HashMap::with_capacity(self.hits.len());
            for h in &self.hits {
                let key = crate::search::identity(app(h.index));
                let priority = (old.as_ref() != Some(&app(h.index).id), rank(h));
                let best = winners.entry(key).or_insert(priority);
                *best = priority.min(*best);
            }
            if winners.len() != self.hits.len() {
                let keep: std::collections::HashSet<_> =
                    winners.values().map(|(_, (_, index))| *index).collect();
                self.hits.retain(|h| keep.contains(&h.index));
            }
        }
        let limit = self.cfg.rows * 4;
        if old.is_none() && self.hits.len() > limit {
            self.hits.select_nth_unstable_by_key(limit, rank);
            self.hits.truncate(limit);
        }
        self.hits.sort_unstable_by_key(rank);
        self.selected = 0;
        self.top = 0;
        if let Some(id) = old {
            if let Some(n) = self.hits.iter().position(|h| app(h.index).id == id) {
                if n >= self.cfg.rows * 4 {
                    let hit = self.hits.remove(n);
                    self.hits.insert(self.cfg.rows * 4 - 1, hit)
                }
                self.selected = n.min(self.cfg.rows * 4 - 1);
                self.top = self.selected.saturating_sub(self.rows() - 1);
            } else {
                self.error = "目标已变化，请重新输入".into();
                self.hits.clear()
            }
        }
        self.hits.truncate(limit);
        for hit in &mut self.hits {
            self.rows_data.push(app(hit.index).clone());
            hit.index = self.rows_data.len() - 1;
        }
    }
    pub(super) fn expire_lookup(&mut self, now: std::time::Instant) -> bool {
        let Some((seq, limit)) = self.deadline else {
            return false;
        };
        if now < limit {
            return false;
        }
        self.deadline = None;
        if !self.pending || !self.query.current(seq) || self.overlay.is_some() {
            return false;
        }
        if [":dir", ":bm"]
            .iter()
            .any(|key| crate::core::arguments(&self.query.raw, key).is_some())
        {
            self.pending = false;
            self.error = "查询超时 / Query timed out".into();
        } else {
            self.accept(seq, Err(25));
        }
        self.query.seq = self.query.seq.wrapping_add(1);
        true
    }
    pub(super) fn accept(&mut self, seq: u64, result: Result<Vec<String>, i32>) {
        if self.overlay.is_some() || !self.query.current(seq) {
            return;
        }
        self.pending = false;
        self.deadline = None;
        if crate::worker::navigation(&self.query.raw).is_none() {
            self.everything = Some(result.is_ok());
        }
        self.file_error = result.as_ref().err().copied();
        self.offline = result.is_err();
        self.files = result.unwrap_or_default();
        self.search()
    }
}
