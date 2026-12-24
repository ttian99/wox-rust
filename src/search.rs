use crate::core::{App, Hit};
#[derive(Default)]
pub struct Index {
    pub apps: Vec<App>,
    keys: Vec<Vec<Key>>,
}
struct Key {
    text: String,
    map: Vec<usize>,
    penalty: i32,
}
impl Index {
    pub fn new(apps: Vec<App>, pinyin: bool) -> Self {
        let keys = apps
            .iter()
            .map(|a| {
                let mut keys = vec![Key {
                    text: a.name.to_lowercase(),
                    map: a
                        .name
                        .chars()
                        .enumerate()
                        .flat_map(|(i, c)| c.to_lowercase().map(move |_| i))
                        .collect(),
                    penalty: 0,
                }];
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
                        for (i, c) in a.name.chars().enumerate() {
                            let s = if c == '乐' && i > 0 && a.name.chars().nth(i - 1) == Some('音')
                            {
                                "yue".to_string()
                            } else {
                                crate::providers::plain(&c.to_string()).to_lowercase()
                            };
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
        Self { apps, keys }
    }
    pub fn find(&self, q: &str) -> Vec<Hit> {
        let query = q.trim().to_lowercase();
        if query.is_empty() {
            return vec![];
        }
        let mut hits = vec![];
        for (index, keys) in self.keys.iter().enumerate() {
            let best = keys
                .iter()
                .filter_map(|k| {
                    let mut positions = vec![];
                    let base = if let Some(start) = k.text.find(&query) {
                        let pos = k.text[..start].chars().count();
                        positions.extend(pos..pos + query.chars().count());
                        if k.text == query {
                            1000
                        } else if pos == 0 {
                            800
                        } else {
                            600
                        }
                    } else {
                        let mut iter = k.text.chars().enumerate();
                        for c in query.chars().filter(|c| !c.is_whitespace()) {
                            positions.push(iter.find(|(_, v)| *v == c)?.0)
                        }
                        400
                    };
                    let score = base
                        - k.penalty
                        - (k.text.chars().count().min(80) + positions[0].min(80)) as i32;
                    let mut marks: Vec<_> = positions
                        .iter()
                        .filter_map(|&i| k.map.get(i).copied())
                        .collect();
                    marks.dedup();
                    Some(Hit {
                        index,
                        marks,
                        score,
                    })
                })
                .max_by_key(|h| h.score);
            if let Some(h) = best {
                hits.push(h)
            }
        }
        hits.sort_by_key(|h| (-h.score, h.index));
        hits.truncate(24);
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
