use crate::core::{App, Hit};
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize, Default)]
#[serde(default)]
pub struct Options {
    pub retroflex: bool,
    pub nasal: bool,
    pub explain: bool,
    pub disable_synonyms: bool,
    pub synonyms: std::collections::BTreeMap<String, Vec<String>>,
}
#[cfg(feature = "pinyin")]
fn variants(word: &str, opts: &Options) -> Vec<String> {
    let mut out = Vec::new();
    if opts.retroflex {
        for (a, b) in [("zh", "z"), ("ch", "c"), ("sh", "s")] {
            if let Some(t) = word.strip_prefix(a) {
                out.push(format!("{b}{t}"));
            } else if let Some(t) = word.strip_prefix(b) {
                out.push(format!("{a}{t}"));
            }
        }
    }
    if opts.nasal {
        let mut forms = out.clone();
        forms.push(word.to_owned());
        for form in forms {
            if form.ends_with("ang") || form.ends_with("eng") || form.ends_with("ing") {
                out.push(form[..form.len() - 1].into());
            } else if form.ends_with("an") || form.ends_with("en") || form.ends_with("in") {
                out.push(format!("{form}g"));
            }
        }
    }
    out
}
#[derive(Default)]
pub struct Index {
    pub apps: Vec<App>,
    pub has_duplicates: bool,
    keys: Vec<Vec<Key>>,
    masks: Vec<u64>,
    previous: std::cell::RefCell<(String, Vec<usize>)>,
}
pub fn identity(a: &App) -> String {
    let path = if std::path::Path::new(&a.alias).is_absolute() {
        &a.alias
    } else {
        &a.id
    };
    let normalized = path.replace('/', "\\").to_lowercase();
    if std::path::Path::new(&normalized).is_absolute() && !normalized.starts_with(r"\\") {
        normalized
            .split('\\')
            .filter(|part| !part.is_empty() && *part != ".")
            .collect::<Vec<_>>()
            .join("\\")
    } else {
        normalized
    }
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
        // Acronyms and fuzzy hits both require a subsequence. Avoid allocating
        // highlight vectors for impossible single-token candidates.
        let mut bytes = self.text.bytes();
        if !term.bytes().all(|b| bytes.any(|x| x == b)) {
            return None;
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
                reason: "名称/Name",
                personalized: false,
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
            reason: match self.penalty {
                40 => "拼音/Pinyin",
                60 | 125 => "首字母/Initials",
                80 => "别名/Alias",
                90 => "混拼/Mixed",
                145 => "模糊拼音/Fuzzy",
                180 => "同义词/Synonym",
                _ => "名称/Name",
            },
            personalized: false,
            score,
            marks,
            index,
        })
    }
}
fn pinyin_boundary(a: char, b: char) -> bool {
    let han = |c| matches!(c, '一'..='鿿');
    (han(a) && b.is_ascii_alphabetic()) || (han(b) && a.is_ascii_alphabetic())
}
fn combined(keys: &[Key], terms: &[&str], index: usize) -> Option<Hit> {
    let mut marks = Vec::new();
    let mut total = 0;
    let mut penalty = 0;
    let mut next = usize::MAX;
    for term in terms.iter().rev() {
        let hit = keys
            .iter()
            .filter_map(|k| k.score(term, index))
            .max_by_key(|hit| hit.score)?;
        if let (Some(first), Some(last)) = (hit.marks.first(), hit.marks.last()) {
            if *last >= next {
                penalty += 45;
            }
            next = *first;
        }
        total += hit.score;
        if marks.is_empty() {
            marks = hit.marks;
        } else {
            marks.extend(hit.marks);
        }
    }
    marks.sort_unstable();
    marks.dedup();
    Some(Hit {
        reason: "多词/Terms",
        personalized: false,
        index,
        score: (total / terms.len() as i32).min(660) - 35 - penalty.min(135),
        marks,
    })
}
// One edit or one neighbouring swap, only for short ASCII words.
fn typo(a: &[u8], b: &[u8]) -> bool {
    if a.len().abs_diff(b.len()) > 1 {
        return false;
    }
    let (a, b) = if a.len() > b.len() { (b, a) } else { (a, b) };
    let n = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    if a.len() != b.len() {
        return a[n..] == b[n + 1..];
    }
    n < a.len()
        && (a[n + 1..] == b[n + 1..]
            || (n + 1 < a.len()
                && a[n] == b[n + 1]
                && a[n + 1] == b[n]
                && a[n + 2..] == b[n + 2..]))
}
impl Index {
    pub fn new(apps: Vec<App>, pinyin: bool) -> Self {
        Self::configured(apps, pinyin, &Options::default())
    }
    pub fn configured(apps: Vec<App>, pinyin: bool, opts: &Options) -> Self {
        let keys: Vec<_> = apps
            .iter()
            .map(|a| {
                let mut keys = vec![Key {
                    text: a.name.to_lowercase(),
                    // Lowercase usually preserves character offsets, including Han text.
                    map: if a.name.is_ascii()
                        || a.name.chars().all(|c| c.to_lowercase().count() == 1)
                    {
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
                #[cfg(feature = "pinyin")]
                if pinyin && a.name.ends_with("音乐") {
                    let mut prefix = String::new();
                    for ch in a.name.trim_end_matches("音乐").chars() {
                        if let Some(first) = crate::providers::plain(&ch.to_string())
                            .to_lowercase()
                            .chars()
                            .next()
                        {
                            prefix.push(first);
                        }
                    }
                    let n = a.name.chars().count() - 2;
                    keys.push(Key {
                        text: format!("{prefix}music"),
                        map: (0..n).chain([n, n, n + 1, n + 1, n + 1]).collect(),
                        penalty: 90,
                    });
                }
                if !a.alias.is_empty() {
                    keys.push(Key {
                        text: if std::path::Path::new(&a.alias).is_absolute() {
                            std::path::Path::new(&a.alias)
                                .file_stem()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .to_lowercase()
                        } else {
                            a.alias.to_lowercase()
                        },
                        map: vec![],
                        penalty: 80,
                    })
                }
                #[cfg(feature = "pinyin")]
                if pinyin && !a.name.is_ascii() {
                    let mut initials = String::new();
                    let mut offsets = Vec::new();
                    let mut text = String::new();
                    let mut map = vec![];
                    let mut alternatives = Vec::new();
                    let mut chars = a.name.chars().enumerate().peekable();
                    let mut prev = ' ';
                    while let Some((i, c)) = chars.next() {
                        let next = chars.peek().map(|x| x.1);
                        let s = match (prev, c, next) {
                            ('快' | '娱', '乐', _) => "le".into(),
                            ('声' | '器' | '音', '乐', _)
                            | (_, '乐', Some('器' | '谱' | '队' | '曲')) => "yue".into(),
                            (_, '重', Some('启' | '装' | '试' | '新' | '复' | '置' | '载')) => {
                                "chong".into()
                            }
                            ('校' | '队' | '增' | '成', '长', _) => "zhang".into(),
                            (_, '行', Some('业' | '列' | '情')) => "hang".into(),
                            ('发' | '运' | '执', '行', _) => "xing".into(),
                            ('会', '计', _) => "ji".into(),
                            (_, '会', Some('计')) => "kuai".into(),
                            (_, '调', Some('整' | '试' | '节' | '音')) => "tiao".into(),
                            (_, '调', Some('用' | '查')) => "diao".into(),
                            ('下', '载', _) => "zai".into(),
                            (_, '长', Some('江' | '图' | '度' | '春')) => "chang".into(),
                            ('银', '行', _) => "hang".into(),
                            (_, '重', Some('庆')) => "chong".into(),
                            (_, '长', Some('沙' | '城' | '安')) => "chang".into(),
                            _ => crate::providers::plain(&c.to_string()).to_lowercase(),
                        };
                        if !c.is_ascii() && s.is_ascii() && (opts.retroflex || opts.nasal) {
                            for alt in variants(&s, opts) {
                                if alternatives.len() < 8 {
                                    alternatives.push((text.len(), s.len(), map.len(), i, alt));
                                }
                            }
                        }
                        prev = c;
                        if let Some(ch) = s.chars().next() {
                            initials.push(ch);
                            offsets.push(i);
                        }
                        for ch in s.chars() {
                            text.push(ch);
                            map.push(i)
                        }
                    }
                    for (byte, len, pos, i, alt) in alternatives {
                        let mut value = text.clone();
                        value.replace_range(byte..byte + len, &alt);
                        let mut offsets = map.clone();
                        offsets.splice(pos..pos + len, std::iter::repeat_n(i, alt.len()));
                        keys.push(Key {
                            text: value,
                            map: offsets,
                            penalty: 145,
                        });
                    }
                    keys.push(Key {
                        text,
                        map,
                        penalty: 40,
                    });
                    keys.push(Key {
                        text: initials,
                        map: offsets,
                        penalty: 60,
                    });
                }
                if !opts.disable_synonyms {
                    let name = keys[0].text.clone();
                    for (term, names) in [
                        (
                            "浏览器",
                            &[
                                "google chrome",
                                "chrome",
                                "microsoft edge",
                                "firefox",
                                "mozilla firefox",
                                "edge",
                                "brave",
                                "vivaldi",
                            ][..],
                        ),
                        ("谷歌", &["google chrome", "chrome"]),
                        (
                            "编辑器",
                            &[
                                "visual studio code",
                                "notepad++",
                                "notepad",
                                "记事本",
                                "sublime text",
                            ],
                        ),
                        ("代码", &["visual studio code", "visual studio", "vscodium"]),
                        (
                            "截图",
                            &[
                                "snipping tool",
                                "截图工具",
                                "snipaste",
                                "sharex",
                                "greenshot",
                            ],
                        ),
                        (
                            "音乐",
                            &["spotify", "apple music", "网易云音乐", "qq音乐", "酷狗音乐"],
                        ),
                        (
                            "终端",
                            &["windows terminal", "powershell", "terminal", "命令提示符"],
                        ),
                        ("聊天", &["微信", "wechat", "qq", "telegram"]),
                    ] {
                        if !opts.synonyms.contains_key(term) && names.contains(&name.as_str()) {
                            keys.push(Key {
                                text: term.into(),
                                map: vec![],
                                penalty: 180,
                            });
                        }
                    }
                    for (term, names) in &opts.synonyms {
                        if names.iter().any(|n| n.eq_ignore_ascii_case(&a.name)) {
                            keys.push(Key {
                                text: term.to_lowercase(),
                                map: vec![],
                                penalty: 180,
                            });
                        }
                    }
                }
                keys.shrink_to_fit();
                keys
            })
            .collect();
        let masks = keys
            .iter()
            .map(|group| group.iter().fold(0, |m, k| m | mask(&k.text)))
            .collect();
        let mut seen = std::collections::HashSet::with_capacity(apps.len());
        let has_duplicates = apps.iter().any(|a| !seen.insert(identity(a)));
        Self {
            has_duplicates,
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
        let mut terms = Vec::new();
        for word in query
            .split(|c: char| c.is_whitespace() || matches!(c, '，' | '、'))
            .filter(|w| !w.is_empty())
        {
            let mut start = 0;
            let mut prev = ' ';
            for (i, c) in word.char_indices() {
                if pinyin_boundary(prev, c) {
                    terms.push(&word[start..i]);
                    start = i;
                }
                prev = c;
            }
            terms.push(&word[start..]);
        }
        if terms.is_empty() {
            return vec![];
        }
        let single = terms.len() == 1 && !query.contains(['，', '、']);
        if !single {
            let mut seen = std::collections::HashSet::new();
            terms.retain(|term| seen.insert(*term));
        }
        let required = terms.iter().fold(0, |m, t| m | mask(t));
        // Every supported match is a subsequence of one of the keys.
        // Reject impossible final tokens before allocating highlight positions.
        let tail = terms.last().copied().unwrap_or_default().as_bytes();
        let mut hits = Vec::new();
        // Extending one token can only remove matches, including subsequences.
        // Multi-token queries may reorder terms or combine different keys.
        let mut previous = self.previous.borrow_mut();
        let narrow = single && !previous.0.is_empty() && query.starts_with(&previous.0);
        let cached = if narrow { previous.1.as_slice() } else { &[] };
        let full_len = if narrow { 0 } else { self.keys.len() };
        for index in cached.iter().copied().chain(0..full_len) {
            let keys = &self.keys[index];
            if self.masks[index] & required != required {
                continue;
            }
            if terms.len() > 1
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
                    if !single {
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
        if single && hits.len() <= 2048 {
            previous.0.clone_from(&query);
            previous.1.extend(hits.iter().map(|h| h.index));
        } else {
            previous.0.clear();
        }
        // A suffix followed by an earlier fragment (文档腾 → 腾讯文档)
        // can appear only after the last character arrives. Bypass prefix cache.
        if (9..=36).contains(&query.len()) && query.chars().all(|c| matches!(c, '一'..='鿿')) {
            let seen: std::collections::HashSet<_> = hits.iter().map(|h| h.index).collect();
            for (index, keys) in self.keys.iter().enumerate() {
                if self.masks[index] & required != required || seen.contains(&index) {
                    continue;
                }
                let name = &keys[0].text;
                for (split, _) in query.char_indices().skip(1) {
                    let (first, last) = query.split_at(split);
                    if let Some((before, _)) = name.split_once(first)
                        && before.contains(last)
                    {
                        if let Some(mut hit) = combined(&keys[..1], &[first, last], index) {
                            hit.score = hit.score.min(420);
                            hits.push(hit);
                        }
                        break;
                    }
                }
            }
        }
        // Typo matches are not monotonic, so never include them in the prefix cache.
        if (4..=32).contains(&query.len())
            && query.bytes().all(|c| c.is_ascii_alphabetic() || c == b'+')
            && !hits.iter().any(|h| h.score >= 500)
        {
            let existing: std::collections::HashSet<_> = hits.iter().map(|h| h.index).collect();
            for (index, keys) in self.keys.iter().enumerate() {
                if keys
                    .iter()
                    .filter(|k| matches!(k.penalty, 0 | 40))
                    .any(|k| {
                        k.text
                            .split_ascii_whitespace()
                            .any(|word| word.is_ascii() && typo(query.as_bytes(), word.as_bytes()))
                    })
                    && !existing.contains(&index)
                {
                    hits.push(Hit {
                        reason: "纠错/Typo",
                        personalized: false,
                        index,
                        score: 210,
                        marks: vec![],
                    });
                }
            }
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
    fn mixed_delimiters() {
        let idx = Index::new(vec![app("Rust 项目 Manager")], true);
        for q in ["项目、rust", "manager，项目 rust", "rust 项目 rust"] {
            assert_eq!(idx.find(q).len(), 1);
        }
        assert!(idx.find("，、").is_empty());
        let idx = Index::new(vec![app("腾讯文档")], true);
        assert_eq!(idx.find("文档腾").len(), 1);
        assert!(idx.find("档腾腾").is_empty());
    }
    #[test]
    #[cfg(feature = "pinyin")]
    fn offset_maps() {
        let idx = Index::new(vec![app("中文A"), app("İB")], true);
        assert!(idx.keys[0][0].map.is_empty());
        assert_eq!(idx.keys[0][0].score("a", 0).unwrap().marks, [2]);
        assert_eq!(idx.keys[1][0].score("b", 1).unwrap().marks, [1]);
        assert_eq!(idx.find("zw").first().unwrap().marks, [0, 1]);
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
    #[cfg(feature = "pinyin")]
    fn p21_variants() {
        let opts = Options {
            retroflex: true,
            nasal: true,
            ..Default::default()
        };
        let idx = Index::configured(
            vec![app("中心"), app("银行"), app("微信"), app("调试")],
            true,
            &opts,
        );
        for (q, n) in [
            ("zongxin", 0),
            ("zhonxin", 0),
            ("yinhang", 1),
            ("weixni", 2),
            ("tiaoshi", 3),
        ] {
            let hits = idx.find(q);
            assert_eq!(hits.first().map(|h| h.index), Some(n), "{q}");
            assert!(hits[0].marks.iter().all(|&m| m < 2));
        }
        let mut options = Options::default();
        options
            .synonyms
            .insert("浏览器".into(), vec!["Other".into()]);
        let idx = Index::configured(vec![app("Other"), app("Chrome")], false, &options);
        assert_eq!(idx.find("浏览器").len(), 1);
        assert_eq!(idx.find("浏览器")[0].index, 0);
        options.disable_synonyms = true;
        assert!(
            Index::configured(vec![app("Other")], false, &options)
                .find("浏览器")
                .is_empty()
        );
        assert_eq!(
            identity(&app(r"C:\Dev\.\Tools\")),
            identity(&app("c:/dev/tools"))
        );
    }
    #[test]
    #[cfg(feature = "pinyin")]
    fn quality_matrix() {
        let names = [
            "微信",
            "网易云音乐",
            "Visual Studio Code",
            "Chrome",
            "Chromium",
            "Chrome Beta",
        ];
        let build = || Index::new(names.iter().map(|n| app(n)).collect(), true);
        let idx = build();
        for (n, qs) in [
            (0, &["wx", "weixin", "wei x", "微xin", "wei信", "微 微"][..]),
            (1, &["w y y", "wyymusic", "网易yun音乐"]),
            (2, &["vsc", "VISUAL  code", "code studio"]),
            (
                3,
                &["chrom", "chorme", "chrome", "chreme", "chome", "chroome"],
            ),
        ] {
            for q in qs {
                let hits = idx.find(q);
                assert_eq!(hits.first().map(|h| h.index), Some(n), "{q}");
                assert_eq!(
                    hits.iter().map(|h| h.index).collect::<Vec<_>>(),
                    build().find(q).iter().map(|h| h.index).collect::<Vec<_>>(),
                    "{q}"
                );
                assert!(hits[0].marks.iter().all(|&i| i < names[n].chars().count()));
            }
        }
        assert!(idx.find("chor").is_empty());
        assert!(idx.find("chxxme").is_empty());
        assert!(idx.find("xwx").is_empty());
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

#[cfg(all(test, feature = "pinyin"))]
#[test]
fn search_quality_500() {
    let mut cases = vec![];
    let mut apps = vec![];
    for line in include_str!("../tests/search-cases.txt").lines() {
        let list: Vec<String> = if line.is_ascii() {
            let name = line.to_lowercase();
            let last = name.split_whitespace().last().unwrap();
            let mut swapped = last.as_bytes().to_vec();
            swapped.swap(1, 2);
            vec![
                name.clone(),
                name[..4].into(),
                name[1..].into(),
                if name.contains(' ') {
                    name.split_whitespace().rev().collect::<Vec<_>>().join(" ")
                } else {
                    name[..name.len() - 1].into()
                },
                String::from_utf8(swapped).unwrap(),
            ]
        } else {
            line.split_whitespace().map(str::to_owned).collect()
        };
        let name = if line.is_ascii() { line } else { &list[0] };
        assert_eq!(list.len(), 5);
        apps.push(App {
            name: name.into(),
            id: name.into(),
            source: crate::core::Source::Menu,
            alias: String::new(),
        });
        cases.push(list);
    }
    let idx = Index::new(apps, true);
    let (mut first, mut five, mut total) = (0, 0, 0);
    for (goal, queries) in cases.iter().enumerate() {
        for q in queries {
            let hits = idx.find(q);
            total += 1;
            if hits.first().is_some_and(|h| h.index == goal) {
                first += 1;
            }
            if hits.iter().take(5).any(|h| h.index == goal) {
                five += 1;
            } else {
                println!("miss {q} {}", idx.apps[goal].name);
            }
        }
    }
    println!("Top1 {first}/{total}, Top5 {five}/{total}");
    assert_eq!(total, 500);
    assert!(first >= 450 && five >= 490);
}
