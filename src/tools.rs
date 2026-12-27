use crate::core::Action;
pub type Row = (String, String, Action);
struct Expr<'a>(&'a str);
impl Expr<'_> {
    fn take(&mut self, c: char) -> bool {
        self.0 = self.0.trim_start();
        if let Some(s) = self.0.strip_prefix(c) {
            self.0 = s;
            true
        } else {
            false
        }
    }
    fn parse(&mut self, min: u8, depth: u8) -> Result<f64, &'static str> {
        if depth > 48 {
            return Err("表达式过长");
        }
        let mut x = if self.take('(') {
            let n = self.parse(0, depth + 1)?;
            if !self.take(')') {
                return Err("缺少右括号");
            }
            n
        } else if self.0.starts_with(|c: char| c.is_ascii_alphabetic()) {
            let end = self
                .0
                .find(|c: char| !c.is_ascii_alphanumeric())
                .unwrap_or(self.0.len());
            let (name, rest) = self.0.split_at(end);
            self.0 = rest;
            match name {
                "pi" => std::f64::consts::PI,
                "e" => std::f64::consts::E,
                _ => {
                    if !self.take('(') {
                        return Err("函数需要括号");
                    }
                    let value = self.parse(0, depth + 1)?;
                    let second = if self.take(',') {
                        Some(self.parse(0, depth + 1)?)
                    } else {
                        None
                    };
                    if !self.take(')') {
                        return Err("缺少右括号");
                    }
                    if let Some(y) = second {
                        match name {
                            "min" => value.min(y),
                            "max" => value.max(y),
                            "pow" => value.powf(y),
                            "hypot" => value.hypot(y),
                            "log" if y > 0. && y != 1. => value.log(y),
                            _ => return Err("函数参数错误"),
                        }
                    } else {
                        match name {
                            "asin" => value.asin(),
                            "acos" => value.acos(),
                            "atan" => value.atan(),
                            "deg" => value.to_degrees(),
                            "rad" => value.to_radians(),
                            "log2" => value.log2(),
                            "cbrt" => value.cbrt(),
                            "sin" => value.sin(),
                            "cos" => value.cos(),
                            "tan" => value.tan(),
                            "sqrt" => value.sqrt(),
                            "abs" => value.abs(),
                            "ln" => value.ln(),
                            "log" | "log10" => value.log10(),
                            "exp" => value.exp(),
                            "round" => value.round(),
                            "floor" => value.floor(),
                            "ceil" => value.ceil(),
                            _ => return Err("未知函数"),
                        }
                    }
                }
            }
        } else if self.take('-') {
            -self.parse(3, depth + 1)?
        } else if self.take('+') {
            self.parse(3, depth + 1)?
        } else {
            let n = self
                .0
                .bytes()
                .take_while(|c| c.is_ascii_digit() || *c == b'.')
                .count();
            let mut end = n;
            if self.0[n..].starts_with(['e', 'E']) {
                end += 1;
                if self.0[end..].starts_with(['+', '-']) {
                    end += 1;
                }
                end += self.0[end..].bytes().take_while(u8::is_ascii_digit).count();
            }
            let (value, rest) = self.0.split_at(end);
            self.0 = rest;
            value.parse().map_err(|_| "表达式不完整")?
        };
        loop {
            if !x.is_finite() {
                return Err("超出范围");
            }
            self.0 = self.0.trim_start();
            let op = self.0.chars().next().unwrap_or(' ');
            let power = match op {
                '+' | '-' => 1,
                '*' | '/' | '%' => 2,
                '^' => 3,
                _ => break,
            };
            if power < min {
                break;
            }
            self.0 = &self.0[1..];
            let y = self.parse(if op == '^' { power } else { power + 1 }, depth + 1)?;
            x = match op {
                '+' => x + y,
                '-' => x - y,
                '*' => x * y,
                '^' => x.powf(y),
                _ if y == 0. => return Err("不能除以零"),
                '%' => x % y,
                _ => x / y,
            };
        }
        Ok(x)
    }
}
fn calc(q: &str) -> Result<String, &'static str> {
    let q = q
        .replace(['×', '＊'], "*")
        .replace(['÷', '／'], "/")
        .replace('π', "pi")
        .replace('，', ",")
        .to_ascii_lowercase();
    let mut expr = Expr(&q);
    let value = expr.parse(0, 0)?;
    if !expr.0.is_empty() {
        return Err("表达式错误");
    }
    Ok(value.to_string())
}
pub fn valid(q: &str) -> bool {
    (q.to_ascii_lowercase().starts_with("https://")
        || q.to_ascii_lowercase().starts_with("http://"))
        && !q.chars().any(|ch| ch.is_whitespace() || ch.is_control())
        && url::Url::parse(q).is_ok_and(|u| {
            matches!(u.scheme(), "http" | "https")
                && u.host().is_some()
                && u.username().is_empty()
                && u.password().is_none()
        })
}
pub fn aliases(text: &str) -> Result<std::collections::BTreeMap<String, &str>, String> {
    let mut out = std::collections::BTreeMap::new();
    for (i, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let (key, value) = line.split_once(char::is_whitespace).unwrap_or(("", ""));
        let value = value.trim();
        if key.is_empty()
            || !key.chars().all(|c| c.is_alphanumeric() || "-_".contains(c))
            || value.chars().any(char::is_control)
            || !(valid(value)
                || std::path::Path::new(value).is_absolute()
                || value.starts_with("> ")
                || value.starts_with("= "))
            || out.insert(key.to_lowercase(), value).is_some()
        {
            return Err(format!("无效或重复的快捷命令 / Invalid alias #{}", i + 1));
        }
    }
    Ok(out)
}
#[test]
fn alias_validation() {
    let c = crate::config::Config {
        aliases: "docs C:\\My Docs\r\nhi > echo hello".into(),
        ..Default::default()
    };
    assert!(matches!(route("@DOCS", &c)[0].2, Action::Open(_)));
    assert!(matches!(route("@hi", &c)[0].2, Action::Restore(_)));
    assert!(aliases("a > echo hi\nA > echo bye").is_err());
}
fn system(term: &str) -> Vec<Row> {
    use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
    let mut path = [0; 512];
    let n = unsafe { GetSystemDirectoryW(path.as_mut_ptr(), path.len() as _) as usize };
    if n == 0 || n >= path.len() {
        return vec![("系统目录不可用".into(), String::new(), Action::Ignore)];
    }
    let dir = String::from_utf16_lossy(&path[..n]);
    let term = term.trim().to_lowercase();
    let mut rows = vec![];
    for (name, exe) in [
        ("任务管理器 / Task Manager", "Taskmgr.exe"),
        ("控制面板 / Control Panel", "control.exe"),
        ("记事本 / Notepad", "notepad.exe"),
        ("计算器 / Calculator", "calc.exe"),
        ("系统信息 / System Information", "msinfo32.exe"),
        ("资源监视器 / Resource Monitor", "resmon.exe"),
        ("屏幕键盘 / On-Screen Keyboard", "osk.exe"),
        ("字符映射表 / Character Map", "charmap.exe"),
    ] {
        if !name.to_lowercase().contains(&term) && !exe.to_lowercase().contains(&term) {
            continue;
        }
        let id = format!("{dir}\\{exe}");
        let app = crate::core::App {
            name: name.into(),
            id: id.clone(),
            alias: String::new(),
            source: crate::core::Source::File,
        };
        rows.push((name.into(), id, Action::Open(app)));
    }
    if rows.is_empty() {
        rows.push((
            "无匹配系统工具 / No matches".into(),
            ":sys".into(),
            Action::Ignore,
        ))
    }
    rows
}
#[test]
fn system_tools() {
    let c = crate::config::Config::default();
    assert_eq!(route(":sys", &c).len(), 8);
    assert!(
        matches!(&route(":sys task",&c)[0].2,Action::Open(app) if app.id.ends_with("Taskmgr.exe"))
    );
    assert!(matches!(route(":sys unknown", &c)[0].2, Action::Ignore));
}
const PAGES: &[(&str, &str)] = &[
    ("显示 屏幕 分辨率 / Display", "display"),
    ("声音 音量 / Sound", "sound"),
    ("声音设备 / Audio devices", "sound-devices"),
    ("蓝牙 / Bluetooth", "bluetooth"),
    ("无线网络 / WiFi", "network-wifi"),
    ("已安装应用 卸载 / Installed apps", "appsfeatures"),
    ("启动应用 开机 / Startup", "startupapps"),
    ("打印机和扫描仪 / Printers", "printers"),
    ("鼠标 / Mouse", "mousetouchpad"),
    ("通知 / Notifications", "notifications"),
    ("电源 睡眠 / Power", "powersleep"),
    ("存储 磁盘 / Storage", "storagesense"),
    ("日期和时间 / Date and time", "dateandtime"),
    ("剪贴板 / Clipboard", "clipboard"),
    ("主题 / Themes", "themes"),
    ("颜色 深色模式 / Colors", "colors"),
    ("桌面背景 壁纸 / Wallpaper", "personalization-background"),
    ("任务栏 / Taskbar", "taskbar"),
    ("关于 系统信息 / About", "about"),
    ("系统更新 / Windows Update", "windowsupdate"),
];
fn settings_pages(term: &str) -> Vec<Row> {
    let term = term.to_lowercase();
    let mut rows: Vec<_> = PAGES
        .iter()
        .filter(|(label, key)| {
            let label = label.to_lowercase();
            term.split_whitespace()
                .all(|t| key.contains(t) || label.contains(t))
        })
        .map(|&(label, key)| {
            (
                label.into(),
                format!("ms-settings:{key}"),
                Action::SystemPage(key),
            )
        })
        .collect();
    if rows.is_empty() {
        rows.push((
            "没有匹配设置 / No settings".into(),
            ":set".into(),
            Action::Ignore,
        ))
    }
    rows
}
#[test]
fn settings_routes() {
    let cfg = crate::config::Config::default();
    assert!(matches!(
        route(":set 蓝牙", &cfg)[0].2,
        Action::SystemPage("bluetooth")
    ));
    assert!(matches!(
        route(":set windows update", &cfg)[0].2,
        Action::SystemPage("windowsupdate")
    ));
    assert!(matches!(
        route(":set unknown-protocol", &cfg)[0].2,
        Action::Ignore
    ));
    assert!(matches!(route("settings", &cfg)[0].2, Action::Settings));
}
pub fn expand_path(raw: &str, cfg: &crate::config::Config) -> Option<String> {
    let raw = raw.strip_prefix('@')?;
    let (key, tail) = raw.split_once(['\\', '/']).unwrap_or((raw, ""));
    let aliases = aliases(&cfg.aliases).ok()?;
    let root = std::path::Path::new(aliases.get(&key.to_lowercase())?);
    if !root.is_absolute() || tail.contains(':') || tail.starts_with(['\\', '/']) {
        return None;
    }
    Some(root.join(tail).display().to_string())
}
pub fn directories(cfg: &crate::config::Config, term: &str) -> Vec<Row> {
    let mut rows = Vec::new();
    let term = term.trim().to_lowercase();
    for (key, path) in aliases(&cfg.aliases).unwrap_or_default() {
        let root = std::path::Path::new(path);
        if root.is_absolute()
            && (key.contains(&term) || path.to_lowercase().contains(&term))
            && root.is_dir()
        {
            rows.push((
                format!("@{key}"),
                path.into(),
                Action::Restore(format!("cd {path}")),
            ));
        }
    }
    if rows.is_empty() {
        rows.push((
            "设置 → 快捷命令 → 选择目录 / Add folder alias".into(),
            "cd @work".into(),
            Action::Ignore,
        ))
    }
    rows
}
#[test]
fn folder_alias() {
    let mut cfg = crate::config::Config::default();
    let root = std::env::current_dir().unwrap();
    cfg.aliases = format!("work {}\nweb https://example.org", root.display());
    assert_eq!(
        expand_path(r"@Work\src", &cfg).unwrap(),
        root.join("src").display().to_string()
    );
    assert_eq!(expand_path("@web", &cfg), None);
    assert!(matches!(directories(&cfg, "work")[0].2, Action::Restore(_)));
}
pub fn route(raw: &str, cfg: &crate::config::Config) -> Vec<Row> {
    let q = raw.trim();
    if q == ":"
        || q.strip_prefix(':')
            .is_some_and(|v| v.starts_with(char::is_whitespace))
    {
        let filter = q[1..].trim().to_lowercase();
        let mut rows = Vec::new();
        for (zh, en, items) in [
            (
                "常用",
                "Quick",
                &[
                    ("@", "快捷命令 / Aliases"),
                    (":clip ", "剪贴板 / Clipboard"),
                    (":clip /stats", "剪贴板存储和清理 / Storage"),
                    (":clip /pause", "暂停剪贴板 / Pause"),
                    (":clip /resume", "恢复剪贴板 / Resume"),
                    (":clip #image ", "剪贴板图片 / Images"),
                    (":clip #file ", "剪贴板文件 / Files"),
                    (":clip #link ", "剪贴板链接 / Links"),
                    (":flow ", "工作流 / Workflows"),
                    (":snip ", "多行片段 / Snippets"),
                    (":phrase ", "快捷短语 / Phrases"),
                    ("b ", "收藏 / Favorites"),
                    ("b * ", "常用程序 / Frequent"),
                    (":hidden ", "恢复隐藏项 / Restore hidden"),
                ][..],
            ),
            (
                "文件",
                "Files",
                &[
                    (":file ", "文件过滤 / File filters"),
                    (":app ", "只查程序 / Apps only"),
                    (":folder ", "只查目录 / Folders only"),
                    (":es ", "Everything 原生语法 / Native query"),
                    (":dir ", "常用目录 / Folder aliases"),
                    ("cd ", "目录导航 / Folders"),
                    (":bm ", "浏览器书签 / Bookmarks"),
                ][..],
            ),
            (
                "计算",
                "Math",
                &[
                    (":calc ", "科学计算 / Calculator"),
                    (":unit ", "单位换算 / Units"),
                    (":base ", "进制转换 / Base"),
                ][..],
            ),
            (
                "转换",
                "Convert",
                &[
                    (":text ", "文本工具 / Text"),
                    (":time ", "时间戳 / Unix time"),
                    (":uuid ", "UUID 生成 / UUID"),
                    (":color ", "颜色预览 / Color"),
                ][..],
            ),
            (
                "系统",
                "System",
                &[
                    (":win ", "窗口切换 / Windows"),
                    (":info ", "系统信息 / System info"),
                    (":sys ", "系统工具 / System"),
                    (":set ", "Windows 设置 / Settings"),
                    (":plug ", "外部插件 / Plugins"),
                ][..],
            ),
        ] {
            for &(prefix, title) in items {
                let searchable = format!("{zh} {en} {prefix} {title}").to_lowercase();
                if !filter
                    .split_whitespace()
                    .all(|word| searchable.contains(word))
                {
                    continue;
                }
                let group = if cfg.english { en } else { zh };
                let name = title
                    .split_once(" / ")
                    .map_or(title, |(a, b)| if cfg.english { b } else { a });
                rows.push((
                    name.to_owned(),
                    format!("{group}  ·  {}", prefix.trim()),
                    Action::Restore(prefix.to_string()),
                ));
            }
        }
        if rows.is_empty() {
            rows.push((
                "没有匹配入口 / No commands".into(),
                ": 文件  ·  : math  ·  : uuid".into(),
                Action::Ignore,
            ));
        }
        return rows;
    }
    if let Some(term) = crate::core::arguments(raw, ":info") {
        return crate::text_tools::info(term);
    }
    if let Some(term) = crate::core::arguments(raw, ":phrase") {
        let filter = term.to_lowercase();
        let mut rows: Vec<Row> = aliases(&cfg.aliases)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|(key, target)| {
                let body = target.strip_prefix("= ")?;
                let text = format!("{key} {body}").to_lowercase();
                filter
                    .split_whitespace()
                    .all(|word| text.contains(word))
                    .then(|| {
                        (
                            body.to_string(),
                            format!("@{key} · Enter 复制 / Copy"),
                            Action::Text(body.into()),
                        )
                    })
            })
            .collect();
        if rows.is_empty() {
            rows.push((
                "快捷短语 / Phrases".into(),
                "设置 → 快捷命令 · 目标填 = 你好 / Target: = Hello".into(),
                Action::Ignore,
            ));
        }
        return rows;
    }
    if let Some(term) = crate::core::arguments(raw, ":color") {
        return crate::text_tools::color(term);
    }
    if let Some(term) = crate::core::arguments(raw, ":time") {
        return crate::text_tools::rows(&format!("time{term}"));
    }
    if let Some(term) = crate::core::arguments(raw, ":uuid") {
        return crate::text_tools::rows(&format!("uuid{term}"));
    }
    if let Some(term) = crate::core::arguments(raw, ":text") {
        return crate::text_tools::rows(term);
    }
    if q.starts_with(":unit")
        || q.starts_with(":calc")
        || crate::core::arguments(q, ":base").is_some()
    {
        if !cfg.calculator {
            return vec![(
                "计算器已关闭 / Calculator disabled".into(),
                "设置 → 搜索来源 / Settings → Sources".into(),
                Action::Ignore,
            )];
        }
        if let Some(term) = crate::core::arguments(raw, ":base") {
            return crate::text_tools::radix(term);
        }
        if let Some(term) = q.strip_prefix(":unit") {
            return crate::units::rows(term);
        }
        let expr = q.trim_start_matches(":calc").trim();
        return vec![match calc(expr) {
            Ok(n) => (
                n.clone(),
                "Enter 复制 · 三角函数使用弧度 / Radians".into(),
                Action::Text(n),
            ),
            Err(msg) => (
                msg.into(),
                ":calc sqrt(9)+2^3   ·   sin(pi/2)   ·   log(100)".into(),
                Action::Ignore,
            ),
        }];
    }
    if let Some(term) = q.strip_prefix(":set") {
        return settings_pages(term);
    }
    if let Some(term) = crate::core::arguments(q, ":win") {
        return crate::switcher::rows(term);
    }
    if let Some(term) = crate::filters::native(q) {
        if !cfg.files || term.is_empty() {
            return vec![(
                "Everything".into(),
                if cfg.files {
                    ":es folder: | ext:pdf;txt"
                } else {
                    "文件搜索已关闭 / File search disabled"
                }
                .into(),
                Action::Ignore,
            )];
        }
        return vec![];
    }
    if let Some(term) = crate::filters::request(q) {
        if cfg.files && (term.is_empty() || term == "?") {
            return [
                ("文档 · 最新优先 / Documents", "type:doc sort:-time"),
                ("图片 · 本周修改 / Pictures", "type:image modified:thisweek"),
                (
                    "视频 · 最大优先 / Videos",
                    "type:video min:100mb sort:-size",
                ),
                (
                    "目录范围 · 含子目录 / Recursive",
                    r#"in:"C:\Program Files" type:app"#,
                ),
                (
                    "当前目录 · 仅直接子项 / Direct children",
                    r#"parent:C:\Windows sort:name"#,
                ),
                ("自定义扩展名 / Extensions", "ext:rs;toml sort:path"),
                ("目录 · 按名称排序 / Folders", "type:folder sort:name"),
            ]
            .into_iter()
            .map(|(title, query)| {
                let raw = format!(":file {query}");
                (
                    title.into(),
                    raw.clone(),
                    Action::Restore(format!("{raw} ")),
                )
            })
            .collect();
        }
        let note = if !cfg.files {
            "文件搜索已关闭 / File search disabled"
        } else {
            match crate::filters::compile(term) {
                Ok(_) => return vec![],
                Err(msg) => msg,
            }
        };
        return vec![(
            "文件过滤 / File filters".into(),
            note.into(),
            Action::Ignore,
        )];
    }
    if let Some(filter) = q.strip_prefix(":sys") {
        return system(filter);
    }
    if q.starts_with('@') && q.contains(['\\', '/']) {
        if let Some(id) = expand_path(q, cfg) {
            return vec![(
                q.into(),
                id.clone(),
                Action::Open(crate::core::App {
                    name: q.into(),
                    id,
                    alias: String::new(),
                    source: crate::core::Source::File,
                }),
            )];
        }
    }
    if let Some(filter) = q.strip_prefix('@') {
        let filter = filter.to_lowercase();
        let mut rows = vec![];
        for (key, target) in aliases(&cfg.aliases).unwrap_or_default() {
            if !key.starts_with(&filter) {
                continue;
            }
            let action = if let Some(body) = target.strip_prefix("= ") {
                Action::Text(body.into())
            } else if target.starts_with("> ") {
                if cfg.shell {
                    Action::Restore(target.into())
                } else {
                    Action::Ignore
                }
            } else if valid(target) {
                if cfg.links {
                    Action::Browse(target.into())
                } else {
                    Action::Ignore
                }
            } else {
                Action::Open(crate::core::App {
                    name: key.clone(),
                    id: target.into(),
                    alias: String::new(),
                    source: crate::core::Source::File,
                })
            };
            let note = match &action {
                Action::Text(body) => format!("复制 / Copy · {body}"),
                Action::Ignore => format!("已禁用 / Disabled · {target}"),
                Action::Restore(_) => format!("预览 / Preview · {target}"),
                _ => target.into(),
            };
            rows.push((format!("@{key}"), note, action));
        }
        if rows.is_empty() {
            rows.push((
                "设置 → 快捷命令 / Settings → Aliases".into(),
                "@alias".into(),
                Action::Ignore,
            ))
        }
        return rows;
    }
    if raw.trim_start().starts_with(">") {
        if !cfg.shell || !raw.trim_start().starts_with("> ") {
            return vec![(
                "CMD · > command".into(),
                "需要空格并启用 CMD".into(),
                Action::Ignore,
            )];
        }
        let cmd = &raw.trim_start()[2..];
        return vec![if cmd.trim().is_empty() {
            ("CMD".into(), "> echo hello".into(), Action::Ignore)
        } else {
            (
                cmd.into(),
                "CMD · Enter 运行 · Ctrl+O 更多".into(),
                Action::Cmd(cmd.into(), false),
            )
        }];
    }
    match q.to_ascii_lowercase().as_str() {
        "settings" => {
            return vec![(
                "设置 / Settings".into(),
                "Wox Rust".into(),
                Action::Settings,
            )];
        }
        "exit" => return vec![("退出 / Exit".into(), "Wox Rust".into(), Action::Exit)],
        "reindex" => return vec![("更新索引 / Rebuild".into(), "F5".into(), Action::Rebuild)],
        _ => (),
    }

    let (first, term) = q.split_once(char::is_whitespace).unwrap_or((q, ""));
    let key = first.to_lowercase();
    let term = term.trim();
    if !cfg.web && cfg.templates.contains_key(&key) {
        return vec![(
            "网页搜索已关闭 / Web search disabled".into(),
            String::new(),
            Action::Ignore,
        )];
    }
    if cfg.web {
        if key == "?" {
            return cfg
                .templates
                .iter()
                .map(|(k, v)| (k.clone(), v.clone(), Action::Restore(format!("{k} "))))
                .collect();
        }
        if let Some(pattern) = cfg.templates.get(&key) {
            if term.is_empty() {
                return vec![(
                    format!("{key} · 输入搜索词"),
                    pattern.clone(),
                    Action::Restore(format!("{key} ")),
                )];
            }
            let encoded: String = url::form_urlencoded::byte_serialize(term.as_bytes()).collect();
            let url = pattern.replace("{q}", &encoded.replace("+", "%20"));
            return vec![(term.into(), url.clone(), Action::Browse(url))];
        }
    }

    if !cfg.links && q.contains("://") {
        return vec![(
            "链接已关闭 / Links disabled".into(),
            String::new(),
            Action::Ignore,
        )];
    }
    if cfg.links
        && (q.to_ascii_lowercase().starts_with("http:")
            || q.to_ascii_lowercase().starts_with("https:"))
    {
        return vec![if valid(q) {
            (
                q.into(),
                if cfg.english {
                    "Open link"
                } else {
                    "打开链接"
                }
                .into(),
                Action::Browse(q.into()),
            )
        } else {
            ("无效链接".into(), q.into(), Action::Ignore)
        }];
    }
    if cfg.calculator
        && q.contains(['+', '-', '*', '/', '(', ')', '^'])
        && q.bytes().any(|c| c.is_ascii_digit())
        && q.chars()
            .all(|c| c.is_ascii_digit() || " .+-*/()^".contains(c))
    {
        return vec![match calc(q) {
            Ok(n) => (
                n.clone(),
                if cfg.english {
                    "Enter to copy"
                } else {
                    "回车复制结果"
                }
                .into(),
                Action::Text(n),
            ),
            Err(e) => (e.into(), q.into(), Action::Ignore),
        }];
    }
    vec![]
}
#[test]
fn calculator() {
    for (q, n) in [("5*3-2", "13"), ("-(1+2)*.5", "-1.5"), ("8/2/2", "2")] {
        assert_eq!(calc(q).unwrap(), n)
    }
    for q in ["1/0", "1+", "(1+2", "1..2*3"] {
        assert!(calc(q).is_err())
    }
    assert_eq!(calc("2^3^2").unwrap(), "512");
    assert_eq!(calc("-2^2+sqrt(9)+sin(pi/2)").unwrap(), "0");
    assert!(calc("sqrt(-1)").is_err());
    assert_eq!(calc("cos(π)").unwrap(), "-1");
    assert_eq!(calc("hypot(3,4)+log(8,2)+1e2%9").unwrap(), "9");
    assert_eq!(calc("min(2×3，pow(2,3))").unwrap(), "6");
    assert!(calc("log(2,1)").is_err());
    assert!(calc("1%0").is_err());
    for bad in ["1e999^0", "1e+", "2^-", "sqrt(-1)^0", "log(1,0)", "2×（3"] {
        assert!(calc(bad).is_err(), "{bad}");
    }
    assert!(calc(&"(".repeat(1024)).is_err());
    assert!(valid("https://example.org/中文"));
    assert!(!valid("file:///x"));
    assert!(!valid("https://"));
}

#[test]
fn web() {
    let mut c = crate::config::Config::default();
    assert!(route("git", &c).is_empty());
    assert!(
        matches!(&route("g 中文 & C++",&c)[0].2,Action::Browse(s) if s.ends_with("%E4%B8%AD%E6%96%87%20%26%20C%2B%2B"))
    );
    for text in [
        "g https://example.org",
        "b https://e.com/{q}",
        "g https://a.com/{q}\nG https://b.com/{q}",
    ] {
        assert!(crate::config::templates(text).is_err())
    }
    c.templates = crate::config::templates("doc https://e.com/{q}").unwrap();
    assert!(matches!(&route("doc rust",&c)[0].2,Action::Browse(s) if s=="https://e.com/rust"));
}

pub fn command(cmd: &str, admin: bool) -> bool {
    use windows_sys::{
        Win32::{
            System::SystemInformation::GetSystemDirectoryW,
            UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
        },
        core::w,
    };
    unsafe {
        let mut path = [0u16; 512];
        let n = GetSystemDirectoryW(path.as_mut_ptr(), 512) as usize;
        if n == 0 || n >= path.len() {
            return false;
        }
        let file: Vec<u16> = path[..n]
            .iter()
            .copied()
            .chain("\\cmd.exe\0".encode_utf16())
            .collect();
        let args: Vec<u16> = format!("/d /s /k \"{cmd}\"")
            .encode_utf16()
            .chain([0])
            .collect();
        ShellExecuteW(
            std::ptr::null_mut(),
            if admin { w!("runas") } else { w!("open") },
            file.as_ptr(),
            args.as_ptr(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        ) as usize
            > 32
    }
}
#[test]
fn command_route() {
    let cfg = crate::config::Config::default();
    assert!(matches!(route(">echo", &cfg)[0].2, Action::Ignore));
    assert!(
        matches!(&route("> echo  \"test\"",&cfg)[0].2,Action::Cmd(cmd,false) if cmd=="echo  \"test\"")
    );
    assert!(matches!(route("reindex", &cfg)[0].2, Action::Rebuild));
}

#[test]
fn productivity_routes() {
    let cfg = crate::config::Config {
        aliases: "hello = > echo Hello 世界\nlink = https://example.org\nweb https://example.org"
            .into(),
        ..Default::default()
    };
    cfg.validate().unwrap();
    for q in ["@hello", ":phrase 世界 Hello"] {
        assert!(matches!(&route(q,&cfg)[0].2,Action::Text(body) if body=="> echo Hello 世界"));
    }
    assert_eq!(route(":phrase", &cfg).len(), 2);
    assert!(matches!(&route("@link", &cfg)[0].2, Action::Text(_)));
    assert_eq!(route(":base 0xff", &cfg)[0].0, "255");
    let disabled = crate::config::Config {
        calculator: false,
        ..Default::default()
    };
    assert!(matches!(route(":base 42", &disabled)[0].2, Action::Ignore));
    assert_eq!(route(":uuid 5", &cfg).len(), 5);
    assert_eq!(route(":time 0ms", &cfg)[0].0, "1970-01-01 00:00:00.000 UTC");
    assert_eq!(route(":info CPU", &cfg).len(), 1);
    assert!(matches!(route(":info RAM", &cfg)[0].2, Action::Text(_)));
    assert!(matches!(
        route(":color #f00", &cfg)[0].2,
        Action::Swatch(_, 255)
    ));
}

#[test]
fn command_groups() {
    let cfg = crate::config::Config::default();
    let commands = route(":", &cfg);
    assert_eq!(commands.len(), 33);
    for scope in [
        ":app ",
        ":folder ",
        ":snip ",
        ":clip /stats",
        ":clip /pause",
        ":clip #file ",
    ] {
        assert!(
            commands
                .iter()
                .any(|r| matches!(&r.2,Action::Restore(q) if q==scope))
        );
    }
    assert_eq!(route(": math", &cfg).len(), 3);
    assert!(matches!(&route(": 文件 过滤",&cfg)[0].2,Action::Restore(q) if q==":file "));
    assert!(matches!(&route(": nonsense", &cfg)[0].2, Action::Ignore));
}
