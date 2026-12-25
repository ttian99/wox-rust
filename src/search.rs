use crate::core::{App, Hit};
#[derive(Default)]
pub struct Index {
    pub apps: Vec<App>,
    keys: Vec<Vec<Key>>,
    masks: Vec<u64>,
    previous: std::cell::RefCell<(String, Vec<usize>)>,
}
// A missing byte rules out a match. Collisions only trigger a full check.
fn mask(text: &str) -> u64 {
    text.bytes()
        .filter(|b| !b.is_ascii_whitespace())
        .fold(0, |m, b| m | (1u64 << (b & 63)))
}
struct Key {
    text: String,
    map: Vec<usize>,
    penalty: i32,
}
impl Key {
    fn positions(&self, term: &str) -> Option<(i32, Vec<usize>)> {
        if let Some(start) = self.text.find(term) {
            let pos = self.text[..start].chars().count();
            let base = if self.text == term {
                1000
            } else if pos == 0 {
                800
            } else {
                600
            };
            return Some((base, (pos..pos + term.chars().count()).collect()));
        }
        if self.text.contains(' ') {
            let mut boundary = true;
            let mut initials = self.text.chars().enumerate().filter(|(_, c)| {
                let start = boundary;
                boundary = !c.is_alphanumeric();
                start && c.is_alphanumeric()
            });
            let acronym: Option<Vec<_>> = term
                .chars()
                .map(|ch| initials.find(|(_, v)| *v == ch).map(|(i, _)| i))
                .collect();
            if let Some(pos) = acronym {
                return Some((690, pos));
            }
        }
        let mut iter = self.text.chars().enumerate();
        let mut positions = Vec::new();
        for c in term.chars() {
            positions.push(iter.find(|(_, v)| *v == c)?.0)
        }
        let gaps = positions.last()? + 1 - positions[0] - positions.len();
        Some((400 - 3 * gaps.min(32) as i32, positions))
    }
    fn score(&self, term: &str, index: usize) -> Option<Hit> {
        let (base, positions) = self.positions(term)?;
        let score = base
            - self.penalty
            - (self.text.chars().count().min(80) + (*positions.first()?).min(80)) as i32;
        if self.penalty == 0 && self.map.is_empty() {
            return Some(Hit {
                index,
                score,
                marks: positions,
            });
        }
        let mut marks: Vec<_> = positions
            .into_iter()
            .filter_map(|i| self.map.get(i).copied())
            .collect();
        marks.dedup();
        Some(Hit {
            score,
            marks,
            index,
        })
    }
}
fn combined(keys: &[Key], terms: &[&str], index: usize) -> Option<Hit> {
    let mut marks = Vec::new();
    let mut total = 0;
    for term in terms.iter().rev() {
        let hit = keys
            .iter()
            .filter_map(|k| k.score(term, index))
            .max_by_key(|hit| hit.score)?;
        total += hit.score;
        marks.extend(hit.marks);
    }
    marks.sort_unstable();
    marks.dedup();
    Some(Hit {
        index,
        score: (total / terms.len() as i32).min(660) - 35,
        marks,
    })
}
impl Index {
    pub fn new(apps: Vec<App>, pinyin: bool) -> Self {
        let keys: Vec<_> = apps
            .iter()
            .map(|a| {
                let mut keys = vec![Key {
                    text: a.name.to_lowercase(),
                    map: if a.name.is_ascii() {
                        Vec::new()
                    } else {
                        a.name
                            .chars()
                            .enumerate()
                            .flat_map(|(i, c)| c.to_lowercase().map(move |_| i))
                            .collect()
                    },
                    penalty: 0,
                }];
                // Preserve character offsets when indexing CamelCase and separator initials.
                let mut prev = ' ';
                let mut initials = String::new();
                let mut offsets = vec![];
                let mut compound = false;
                for (i, c) in a.name.chars().enumerate() {
                    let camel = c.is_uppercase() && prev.is_lowercase();
                    if c.is_alphanumeric() && (camel || !prev.is_alphanumeric()) {
                        compound |= camel || (prev != ' ' && i > 0);
                        for ch in c.to_lowercase() {
                            initials.push(ch);
                            offsets.push(i);
                        }
                    }
                    prev = c;
                }
                if compound && offsets.len() > 1 {
                    keys.push(Key {
                        text: initials,
                        map: offsets,
                        penalty: 125,
                    });
                }
                if !a.alias.is_empty() {
                    keys.push(Key {
                        text: a.alias.to_lowercase(),
                        map: vec![],
                        penalty: 80,
                    })
                }
                #[cfg(feature = "pinyin")]
                if pinyin && !a.name.is_ascii() {
                    for initial in [false, true] {
                        let mut text = String::new();
                        let mut map = vec![];
                        let mut chars = a.name.chars().enumerate().peekable();
                        let mut prev = ' ';
                        while let Some((i, c)) = chars.next() {
                            let next = chars.peek().map(|x| x.1);
                            let s = match (prev, c, next) {
                                ('音', '乐', _) => "yue".into(),
                                ('银', '行', _) => "hang".into(),
                                (_, '重', Some('庆')) => "chong".into(),
                                (_, '长', Some('沙' | '城' | '安')) => "chang".into(),
                                _ => crate::providers::plain(&c.to_string()).to_lowercase(),
                            };
                            prev = c;
                            for ch in s.chars().take(if initial { 1 } else { usize::MAX }) {
                                text.push(ch);
                                map.push(i)
                            }
                        }
                        keys.push(Key {
                            text,
                            map,
                            penalty: if initial { 60 } else { 40 },
                        });
                    }
                }
                keys
            })
            .collect();
        let masks = keys
            .iter()
            .map(|group| group.iter().fold(0, |m, k| m | mask(&k.text)))
            .collect();
        Self {
            apps,
            keys,
            masks,
            previous: Default::default(),
        }
    }
    pub fn find(&self, q: &str) -> Vec<Hit> {
        let mut hits = self.candidates(q);
        hits.sort_unstable_by_key(|h| (-h.score, h.index));
        hits
    }
    pub fn candidates(&self, q: &str) -> Vec<Hit> {
        let query = q.trim().to_lowercase();
        if query.is_empty() {
            return vec![];
        }
        let terms: Vec<_> = query.split_whitespace().collect();
        let required = terms.iter().fold(0, |m, t| m | mask(t));
        // Every supported match is a subsequence of one of the keys.
        // Reject impossible final tokens before allocating highlight positions.
        let tail = terms.last().copied().unwrap_or_default().as_bytes();
        let mut hits = Vec::new();
        // Extending one token can only remove matches, including subsequences.
        // Multi-token queries may reorder terms or combine different keys.
        let mut previous = self.previous.borrow_mut();
        let narrow = terms.len() == 1 && !previous.0.is_empty() && query.starts_with(&previous.0);
        let count = if narrow {
            previous.1.len()
        } else {
            self.keys.len()
        };
        for i in 0..count {
            let index = if narrow { previous.1[i] } else { i };
            let keys = &self.keys[index];
            if self.masks[index] & required != required {
                continue;
            }
            if terms.len() > 1
                && tail.len() > 1
                && !keys.iter().any(|key| {
                    let mut bytes = key.text.bytes();
                    tail.iter().all(|b| bytes.any(|x| x == *b))
                })
            {
                continue;
            }
            let best = keys
                .iter()
                .filter(|k| terms.len() == 1 || k.text.contains(&query))
                .filter_map(|k| k.score(&query, index))
                .max_by_key(|h| h.score)
                .or_else(|| {
                    if terms.len() > 1 {
                        combined(keys, &terms, index)
                    } else {
                        None
                    }
                });
            if let Some(h) = best {
                hits.push(h)
            }
        }

        previous.1.clear();
        if terms.len() == 1 && hits.len() <= 2048 {
            previous.0 = query;
            previous.1.extend(hits.iter().map(|h| h.index));
        } else {
            previous.0.clear();
        }
        hits
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::Source;
    fn app(s: &str) -> App {
        App {
            name: s.into(),
            source: Source::Menu,
            id: s.into(),
            alias: String::new(),
        }
    }
    #[test]
    #[cfg(feature = "pinyin")]
    fn samples() {
        let data = [
            ("微信", "weixin", "wx"),
            ("钉钉", "dingding", "dd"),
            ("电脑", "diannao", "dn"),
            ("浏览器", "liulanqi", "llq"),
            ("网易云", "wangyiyun", "wyy"),
            ("音乐盒", "yinyuehe", "yyh"),
            ("百度", "baidu", "bd"),
            ("腾讯", "tengxun", "tx"),
            ("计算器", "jisuanqi", "jsq"),
            ("记事本", "jishiben", "jsb"),
        ];
        let mut apps = vec![];
        for (i, (name, _, _)) in data.iter().enumerate() {
            apps.extend([
                app(name),
                app(&format!("Visual Editor {i}")),
                app(&format!("Code Profile {i}")),
                app(&format!("Code Profile {i} Documentation")),
            ]);
        }
        let idx = Index::new(apps, true);
        for (i, (name, py, abbr)) in data.iter().enumerate() {
            for (q, target) in [
                (name.to_string(), i * 4),
                (py.to_string(), i * 4),
                (abbr.to_string(), i * 4),
                (format!("ve{i}"), i * 4 + 1),
                (format!("code profile {i}"), i * 4 + 2),
            ] {
                assert_eq!(idx.find(&q).first().map(|h| h.index), Some(target), "{q}");
            }
        }
        assert_eq!(idx.find("weixin")[0].marks, [0, 1]);
        assert!(Index::new(vec![app("微信")], false).find("wx").is_empty());
    }
    #[test]
    fn compound_matches() {
        let idx = Index::new(
            vec![
                app("重庆银行"),
                app("PowerShell-Core"),
                app("axxxbc"),
                app("axbcxx"),
            ],
            true,
        );
        #[cfg(feature = "pinyin")]
        for q in ["cqyh", "chongqingyinhang", "重庆 yh"] {
            assert_eq!(idx.find(q)[0].marks, [0, 1, 2, 3]);
        }
        assert_eq!(idx.find("psc")[0].marks, [0, 5, 11]);
        assert_eq!(idx.find("abc")[0].index, 3);
    }
    #[test]
    fn incremental_matches_full_scan() {
        let make = || {
            Index::new(
                vec![
                    app("Visual Studio Code"),
                    app("微信"),
                    app("重庆银行"),
                    app("VS Editor"),
                    app("Code - X"),
                    app("👩‍💻"),
                ],
                true,
            )
        };
        let idx = make();
        let results = |index: &Index, q| {
            index
                .find(q)
                .into_iter()
                .map(|h| (h.index, h.score, h.marks))
                .collect::<Vec<_>>()
        };
        for query in [
            "v",
            "vs",
            "vsc",
            "vs",
            "vs code",
            "code visual",
            "w",
            "wx",
            "微",
            "微信",
            "cq",
            "cqyh",
            "z",
            "zz",
            "👩",
            "👩‍💻",
        ] {
            assert_eq!(results(&idx, query), results(&make(), query), "{query}");
        }
    }
    #[test]
    fn unordered_terms() {
        let mut editor = app("Visual Studio Code");
        editor.alias = "editor".into();
        let idx = Index::new(vec![editor, app("Code"), app("Code Visual")], true);
        let hits = idx.find("code visual");
        assert_eq!(hits[0].index, 2);
        assert_eq!(hits[1].index, 0);
        assert_eq!(hits[1].marks.len(), 10);
        assert_eq!(idx.find("editor studio")[0].index, 0);
        assert!(idx.find("code absent").is_empty());
        assert_eq!(idx.find("vs code")[0].index, 0);
    }
    #[test]
    fn benchmark() {
        let idx = Index::new(
            (0..5000)
                .map(|n| app(&format!("Sample Application {n}")))
                .collect(),
            false,
        );
        let mut times = vec![];
        for i in 0..100 {
            let t = std::time::Instant::now();
            assert!(!idx.find(&format!("sa{i}")).is_empty());
            times.push(t.elapsed())
        }
        times.sort();
        println!("matching p95 {:?}", times[94]);
    }
}
