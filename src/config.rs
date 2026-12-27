use std::collections::BTreeMap;
#[derive(Clone, serde::Serialize, serde::Deserialize, Debug, PartialEq)]
#[serde(default)]
pub struct Config {
    pub version: u32,
    pub hotkey: String,
    pub theme: u8,
    pub colors: String,
    pub radius: i32,
    pub width: i32,
    pub font: i32,
    pub path_font: i32,
    pub opacity: u8,
    pub english: bool,
    pub startup: bool,
    pub check_updates: bool,
    pub show_on_start: bool,
    pub hide_on_blur: bool,
    pub footer: bool,
    pub placement: u8,
    pub clip_limit: usize,
    pub clip_minutes: u32,
    pub clip_exclude: String,
    pub rows: usize,
    // Profiles from before P22 keep their recent + favorites view.
    #[serde(default)]
    pub home_mode: u8,
    pub pinyin: bool,
    pub search: crate::search::Options,
    pub mode: u8,
    pub files: bool,
    pub programs: bool,
    pub web: bool,
    pub shell: bool,
    pub calculator: bool,
    pub links: bool,
    pub index: crate::catalog::Rules,
    pub clips: bool,
    pub clip_key: bool,
    pub clip_store: bool,
    pub clip_files: bool,
    pub clip_images: bool,
    pub image_mb: usize,
    pub plugins: String,
    pub plugin_hashes: BTreeMap<String, String>,
    pub aliases: String,
    pub templates: BTreeMap<String, String>,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            version: 1,
            search: Default::default(),
            hotkey: "Ctrl+Alt+Space".into(),
            theme: 0,
            colors: String::new(),
            radius: 8,
            width: crate::core::WIDTH,
            font: 17,
            path_font: 12,
            opacity: 100,
            english: false,
            startup: false,
            check_updates: false,
            show_on_start: true,
            hide_on_blur: true,
            footer: true,
            placement: 0,
            clip_limit: 30,
            clip_minutes: 0,
            clip_exclude: String::new(),
            rows: 6,
            home_mode: 1,
            pinyin: false,
            mode: 0,
            files: true,
            programs: true,
            web: true,
            shell: true,
            calculator: true,
            links: true,
            index: Default::default(),
            clips: false,
            clip_key: false,
            clip_store: false,
            clip_files: false,
            clip_images: false,
            image_mb: 50,
            plugins: String::new(),
            plugin_hashes: BTreeMap::new(),
            aliases: String::new(),
            templates: BTreeMap::from([
                ("g".into(), "https://www.google.com/search?q={q}".into()),
                (
                    "wiki".into(),
                    "https://zh.wikipedia.org/wiki/Special:Search?search={q}".into(),
                ),
            ]),
        }
    }
}
pub fn templates(text: &str) -> Result<BTreeMap<String, String>, String> {
    let mut map = BTreeMap::new();
    for (i, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let (key, url) = line
            .trim()
            .split_once(char::is_whitespace)
            .unwrap_or(("", ""));
        let key = key.to_lowercase();
        let url = url.trim();
        if key.is_empty()
            || matches!(key.as_str(), "b" | "?" | "settings" | "exit" | "reindex")
            || !key.chars().all(|c| c.is_alphanumeric() || "-_".contains(c))
            || url.matches("{q}").count() != 1
            || !crate::tools::valid(url)
            || map.insert(key, url.into()).is_some()
        {
            return Err(format!(
                "模板错误或关键词冲突 / Invalid template or duplicate keyword #{}",
                i + 1
            ));
        }
    }
    Ok(map)
}
use std::{fs, path::Path};
pub fn render(c: &Config) -> String {
    c.templates
        .iter()
        .map(|(k, u)| format!("{k} {u}"))
        .collect::<Vec<_>>()
        .join("\r\n")
}
pub fn hotkey(key: &str) -> Option<(u32, u32)> {
    let key = key.to_ascii_lowercase();
    let mut parts = key.split('+').map(str::trim);
    let k = parts.next_back()?;
    let vk = match k {
        "space" => 32,
        s if s.len() == 1 && s.as_bytes()[0].is_ascii_alphanumeric() => {
            s.as_bytes()[0].to_ascii_uppercase() as u32
        }
        _ => return None,
    };
    let mut mods = 0;
    for m in parts {
        mods |= match m {
            "ctrl" => 2,
            "alt" => 1,
            "shift" => 4,
            _ => return None,
        }
    }
    (mods != 0).then_some((mods | 0x4000, vk))
}
impl Config {
    pub fn validate(&self) -> Result<(), String> {
        if self.search.synonyms.len() > 64
            || self.search.synonyms.iter().any(|(k, v)| {
                k.trim().is_empty()
                    || k.len() > 96
                    || v.len() > 32
                    || v.iter().any(|n| n.len() > 256)
            })
        {
            return Err("同义词超出限制 / Invalid synonyms".into());
        }
        crate::themes::parse(&self.colors)?;
        if !(0..=16).contains(&self.radius) {
            return Err("圆角范围 / Radius 0–16".into());
        }
        if self
            .clip_exclude
            .split([';', '；'])
            .map(str::trim)
            .any(|name| name.contains(['/', '\\', '*', '?', '\r', '\n']))
        {
            return Err(
                "请输入程序文件名，如 KeePass.exe;vault.exe / Use executable names only".into(),
            );
        }
        if self.clips && self.clip_key && hotkey(&self.hotkey) == hotkey("Ctrl+Alt+V") {
            return Err("剪贴板快捷键与唤起键冲突 / Shortcut conflict".into());
        }
        if !(1..=200).contains(&self.image_mb) {
            return Err("图片预算 1–200 MB / Image budget".into());
        }
        if self.clip_minutes > 525600 {
            return Err("剪贴板过期时间 0–525600 分钟 / Invalid expiry".into());
        }
        if self.placement > 2 || !(1..=100).contains(&self.clip_limit) {
            return Err(
                "请检查窗口位置或剪贴板容量（1–100） / Invalid position or clipboard limit".into(),
            );
        }
        if !(480..=1200).contains(&self.width)
            || !(14..=19).contains(&self.font)
            || !(11..=16).contains(&self.path_font)
            || !(70..=100).contains(&self.opacity)
        {
            return Err("请检查外观数值范围 / Check appearance limits".into());
        }
        crate::plugins::parse(&self.plugins)?;
        crate::tools::aliases(&self.aliases)?;
        if self.theme as usize >= crate::themes::FIRST as usize + crate::themes::NAMES.len() {
            return Err("无效主题 / Invalid theme".into());
        }
        if self.index.depth > 8
            || self
                .index
                .folders
                .iter()
                .any(|x| !Path::new(x).is_absolute() || x.contains('\0'))
        {
            return Err(
                "请输入绝对目录，深度 0–8 / Absolute folders and depth 0–8 required".into(),
            );
        }
        if self.version != 1
            || self.home_mode > 2
            || !(1..=20).contains(&self.rows)
            || self.mode > 2
            || hotkey(&self.hotkey).is_none()
        {
            return Err("请检查快捷键和行数 / Check shortcut and rows".into());
        }
        if templates(&render(self))? != self.templates {
            return Err("Invalid templates".into());
        }
        Ok(())
    }
    fn bytes(file: &Path) -> std::io::Result<Vec<u8>> {
        let mut bytes = fs::read(file)?;
        if bytes.starts_with(b"\xef\xbb\xbf") {
            bytes.drain(..3);
        }
        Ok(bytes)
    }
    fn read(file: &Path) -> Option<Self> {
        let c: Config = serde_json::from_slice(&Self::bytes(file).ok()?).ok()?;
        c.validate().ok()?;
        Some(c)
    }
    pub fn reset_theme(dir: &Path) -> Result<(), String> {
        let mut c = Self::read(&dir.join("settings.json")).ok_or("Invalid or missing settings")?;
        let defaults = Self::default();
        c.theme = defaults.theme;
        c.colors = defaults.colors;
        c.radius = defaults.radius;
        c.width = defaults.width;
        c.font = defaults.font;
        c.path_font = defaults.path_font;
        c.opacity = defaults.opacity;
        c.save(dir)
    }
    pub fn load(dir: &Path) -> Self {
        Self::read(&dir.join("settings.json"))
            .or_else(|| {
                Self::read(&dir.join("settings.bak")).map(|mut backup| {
                    // Never silently re-enable clipboard capture from an older backup.
                    backup.clips = false;
                    backup.clip_images = false;
                    backup.clip_files = false;
                    backup.clip_store = false;
                    backup.clip_key = false;
                    backup.check_updates = false;
                    backup.plugins = backup
                        .plugins
                        .lines()
                        .map(|line| {
                            let line = line.trim();
                            if let Some(rest) = line.strip_prefix('+') {
                                format!("-{rest}")
                            } else {
                                line.to_owned()
                            }
                        })
                        .collect::<Vec<_>>()
                        .join("\n");
                    backup
                })
            })
            .unwrap_or_else(|| Self {
                pinyin: dir.join("pinyin").exists(),
                ..Self::default()
            })
    }
    pub fn transfer(file: &Path) -> Result<Self, String> {
        let bytes = Self::bytes(file).map_err(|e| e.to_string())?;
        let data: serde_json::Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        if data["version"] != 1 || !data["hotkey"].is_string() || !data["templates"].is_object() {
            return Err("无效的配置文件 / Invalid configuration".into());
        }
        let c: Self = serde_json::from_value(data).map_err(|e| e.to_string())?;
        c.validate()?;
        Ok(c)
    }
    pub fn export(&self, dir: &Path) -> Result<std::path::PathBuf, String> {
        use std::io::Write;
        self.validate()?;
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let path = dir.join(format!("WoxRust-{stamp}.json"));
        let bytes = serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?;
        fs::File::create_new(&path)
            .and_then(|mut f| f.write_all(&bytes))
            .map_err(|e| e.to_string())?;
        Ok(path)
    }
    pub fn save(&self, dir: &Path) -> Result<(), String> {
        if crate::safe_mode() {
            return Err("安全模式下配置只读 / Read-only safe mode".into());
        }
        self.validate()?;
        let write = || -> std::io::Result<()> {
            fs::create_dir_all(dir)?;
            let file = dir.join("settings.json");
            // A downgrade must not replace settings or backups from a newer schema.
            for path in [&file, &dir.join("settings.bak")] {
                match Self::bytes(path) {
                    Ok(bytes) => {
                        if serde_json::from_slice::<serde_json::Value>(&bytes)
                            .ok()
                            .and_then(|v| v["version"].as_u64())
                            .is_some_and(|v| v > 1)
                        {
                            return Err(std::io::Error::new(
                                std::io::ErrorKind::Unsupported,
                                "配置来自更高版本 / Newer settings schema",
                            ));
                        }
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                    Err(err) => return Err(err),
                }
            }
            let replace = |dest: &Path, bytes: &[u8]| -> std::io::Result<()> {
                use std::io::Write;
                let tmp = dest.with_extension(format!(
                    "{}.tmp",
                    windows::core::GUID::new()
                        .map_err(std::io::Error::other)?
                        .data1
                ));
                let mut out = fs::File::create_new(&tmp)?;
                let result = (|| {
                    out.write_all(bytes)?;
                    out.sync_all()?;
                    drop(out);
                    fs::rename(&tmp, dest)
                })();
                if result.is_err() {
                    let _ = fs::remove_file(&tmp);
                }
                result
            };
            let bytes = serde_json::to_vec_pretty(self)?;
            if let Some(valid) = Self::read(&file) {
                replace(
                    &dir.join("settings.bak"),
                    &serde_json::to_vec_pretty(&valid)?,
                )?;
            }
            replace(&file, &bytes)
        };
        write().map_err(|e| e.to_string())
    }
}
pub fn autostart(on: bool) -> std::io::Result<()> {
    use winreg::{RegKey, enums::HKEY_CURRENT_USER};
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER)
        .create_subkey(r"Software\Microsoft\Windows\CurrentVersion\Run")?;
    if on {
        key.set_value(
            "WoxRust",
            &format!("\"{}\"", std::env::current_exe()?.display()),
        )
    } else {
        match key.delete_value("WoxRust") {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            r => r,
        }
    }
}
#[test]
fn settings() {
    assert_eq!(hotkey("Ctrl+Alt+Space"), Some((0x4003, 32)));
    assert!(hotkey("a").is_none());
    let dir = std::env::temp_dir().join(format!(
        "wox-config-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let mut a = Config::default();
    a.save(&dir).unwrap();
    a.rows = 8;
    a.save(&dir).unwrap();
    assert_eq!(Config::load(&dir), a);
    let copy = a.export(&dir).unwrap();
    assert_eq!(Config::transfer(&copy).unwrap(), a);
    fs::write(&copy, "{}").unwrap();
    assert!(Config::transfer(&copy).is_err());
    fs::remove_file(copy).unwrap();
    fs::write(dir.join("settings.json"), "broken").unwrap();
    assert_eq!(Config::load(&dir), Config::default());
    let file = dir.join("settings.json");
    fs::write(&file, "\u{feff}{\"version\":1,\"rows\":7}").unwrap();
    let old = Config::load(&dir);
    assert_eq!(old.rows, 7);
    assert_eq!(old.home_mode, 0);
    assert_eq!(Config::default().home_mode, 1);
    assert!(old.plugins.is_empty());
    old.save(&dir).unwrap();
    fs::write(&file, "{").unwrap();
    assert_eq!(Config::load(&dir), old);
    let newer = br#"{"version":99,"extra":"keep"}"#;
    fs::write(&file, newer).unwrap();
    assert!(old.save(&dir).is_err());
    assert_eq!(fs::read(&file).unwrap(), newer);
    for f in ["settings.json", "settings.bak"] {
        fs::remove_file(dir.join(f)).unwrap()
    }
    fs::remove_dir(dir).unwrap()
}
#[derive(serde::Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Legacy {
    max_results_to_show: Option<usize>,
    should_use_pinyin: Option<bool>,
    language: Option<String>,
    last_query_mode: Option<serde_json::Value>,
    theme: Option<String>,
}
#[derive(serde::Deserialize)]
struct Sources {
    #[serde(rename = "SearchSources")]
    sources: Vec<serde_json::Value>,
}
fn legacy<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, String> {
    let data = fs::read_to_string(path).map_err(|e| e.to_string())?;
    serde_json::from_str(data.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())
}
pub fn preview(base: &Config, dir: &Path, web: bool) -> Result<(Config, String), String> {
    let mut next = base.clone();
    let mut report = String::new();
    if web {
        let old: Sources = legacy(&dir.join("Plugins/Wox.Plugin.WebSearch/Settings.json"))?;
        for row in old.sources {
            let key = row["ActionKeyword"]
                .as_str()
                .unwrap_or("")
                .trim()
                .to_lowercase();
            let url = row["Url"].as_str().unwrap_or("");
            let status = if row["Enabled"] != true {
                "跳过 / Disabled"
            } else if key.contains(char::is_whitespace)
                || url.contains(['\n', '\r'])
                || templates(&format!("{key} {url}")).is_err()
            {
                "不兼容 / Invalid"
            } else if next.templates.contains_key(&key) {
                "保留已有 / Keep current"
            } else {
                next.templates.insert(key.clone(), url.to_owned());
                "新增 / Add"
            };
            report.push_str(&format!("{key}   {status}\n"));
        }
    } else {
        let old: Legacy = legacy(&dir.join("Settings.json"))?;
        if let Some(rows @ 1..=20) = old.max_results_to_show {
            next.rows = rows
        }
        if let Some(py) = old.should_use_pinyin {
            next.pinyin = py
        }
        match old.language.as_deref() {
            Some("en") => next.english = true,
            Some("zh-cn" | "zh-tw") => next.english = false,
            _ => (),
        }
        next.mode = match old.last_query_mode.as_ref().and_then(|v| v.as_str()) {
            Some("Selected") => 0,
            Some("Preserved") => 1,
            Some("Empty") => 2,
            _ => next.mode,
        };
        let name = old.theme.as_deref().unwrap_or_default();
        let matched = crate::themes::NAMES
            .iter()
            .position(|n| n.eq_ignore_ascii_case(name));
        if let Some(i) = matched {
            next.theme = crate::themes::FIRST + i as u8;
        }
        report = format!(
            "行数 / Rows  {} → {}\n拼音 / Pinyin  {} → {}\nEnglish  {} → {}\n查询模式 / Query mode  {} → {}\n主题 / Theme  {} → {}",
            base.rows,
            next.rows,
            base.pinyin,
            next.pinyin,
            base.english,
            next.english,
            base.mode,
            next.mode,
            name,
            matched.map_or("保持原样 / Unchanged", |i| crate::themes::NAMES[i])
        );
    }
    next.validate()?;
    Ok((next, report))
}
#[test]
fn upgrade_profile_roundtrip() {
    let dir = std::env::temp_dir().join(format!(
        "wox-upgrade-{:?}",
        windows::core::GUID::new().unwrap()
    ));
    fs::create_dir(&dir).unwrap();
    let file = dir.join("settings.json");
    let old = r#"{"version":1,"rows":5,"theme":1,"hotkey":"Ctrl+Shift+J","pinyin":true}"#;
    fs::write(&file, old).unwrap();
    let cfg = Config::load(&dir);
    assert_eq!(cfg.hotkey, "Ctrl+Shift+J");
    assert!(cfg.pinyin && cfg.show_on_start);
    assert_eq!(fs::read_to_string(&file).unwrap(), old);
    cfg.save(&dir).unwrap();
    assert_eq!(Config::load(&dir), cfg);
    fs::remove_dir_all(dir).unwrap();
}
#[test]
fn upgrade_120_keeps_opt_in_without_enabling_storage() {
    let dir =
        std::env::temp_dir().join(format!("wox-120-{:?}", windows::core::GUID::new().unwrap()));
    fs::create_dir(&dir).unwrap();
    let expected = Config {
        clips: true,
        clip_limit: 42,
        ..Config::default()
    };
    let mut old = serde_json::to_value(&expected).unwrap();
    for field in ["clip_key", "clip_minutes", "clip_store", "clip_exclude"] {
        old.as_object_mut().unwrap().remove(field).unwrap();
    }
    fs::write(dir.join("settings.json"), serde_json::to_vec(&old).unwrap()).unwrap();
    let loaded = Config::load(&dir);
    assert_eq!(loaded, expected);
    assert!(!loaded.clip_store && !loaded.clip_key);
    loaded.save(&dir).unwrap();
    assert_eq!(Config::load(&dir), expected);
    fs::remove_dir_all(dir).unwrap();
}
#[test]
fn appearance_limits() {
    let mut cfg = Config {
        rows: 20,
        path_font: 16,
        ..Config::default()
    };
    assert!(cfg.validate().is_ok());
    cfg.rows = 21;
    assert!(cfg.validate().is_err());
    cfg.rows = 1;
    cfg.path_font = 10;
    assert!(cfg.validate().is_err());
}
#[test]
fn legacy_settings_defaults() {
    let cfg: Config = serde_json::from_str(r#"{"version":1,"rows":5,"theme":1}"#).unwrap();
    assert!(cfg.show_on_start && cfg.hide_on_blur && cfg.footer);
    assert_eq!(
        (cfg.rows, cfg.theme, cfg.placement, cfg.clip_limit),
        (5, 1, 0, 30)
    );
    cfg.validate().unwrap();
}
#[test]
fn legacy_selection() {
    let root = std::env::temp_dir().join(format!("wox-import-test-{}", std::process::id()));
    let dir = root.join("Plugins/Wox.Plugin.WebSearch");
    fs::create_dir_all(&dir).unwrap();
    fs::write(root.join("Settings.json"),r#"{"Theme":"Metro Server","MaxResultsToShow":8,"Language":"en","ShouldUsePinyin":true,"Hotkey":"Alt+Space","StartWoxOnSystemStartup":true}"#).unwrap();
    let mut rows:Vec<_>=(0..21).map(|i|serde_json::json!({"ActionKeyword":format!("k{i}"),"Enabled":true,"Url":"https://example.org/?q={q}"})).collect();
    rows[0]["ActionKeyword"] = "g".into();
    rows[1]["Enabled"] = false.into();
    rows[2]["Url"] = "file:///bad".into();
    fs::write(
        dir.join("Settings.json"),
        serde_json::json!({"SearchSources":rows}).to_string(),
    )
    .unwrap();
    let base = Config::default();
    let (basic, _) = preview(&base, &root, false).unwrap();
    assert_eq!(basic.rows, 8);
    assert_eq!(basic.theme, crate::themes::FIRST + 6);
    assert!(basic.english && basic.pinyin && !basic.startup);
    assert_eq!(basic.hotkey, base.hotkey);
    assert_eq!(basic.templates, base.templates);
    let (web, report) = preview(&base, &root, true).unwrap();
    assert_eq!(report.lines().count(), 21);
    assert_eq!(web.templates.len(), 20);
    assert_eq!(web.rows, 6);
    assert_eq!(web.templates["g"], base.templates["g"]);
    assert!(!root.join("settings.bak").exists());
    fs::remove_file(dir.join("Settings.json")).unwrap();
    fs::remove_dir(dir).unwrap();
    fs::remove_dir(root.join("Plugins")).unwrap();
    fs::remove_file(root.join("Settings.json")).unwrap();
    fs::remove_dir(root).unwrap()
}

#[test]
fn clipboard_recovery_is_opt_in() {
    let path = std::env::temp_dir().join(format!("wox-privacy-{}", std::process::id()));
    let enabled = Config {
        clips: true,
        clip_key: true,
        clip_store: true,
        rows: 7,
        ..Default::default()
    };
    enabled.save(&path).unwrap();
    assert!(Config::load(&path).clip_store);
    Config::default().save(&path).unwrap();
    std::fs::write(path.join("settings.json"), b"{").unwrap();
    let recovered = Config::load(&path);
    assert_eq!(recovered.rows, 7);
    assert!(!recovered.clips && !recovered.clip_store && !recovered.clip_key);
    for file in ["settings.json", "settings.bak"] {
        std::fs::remove_file(path.join(file)).unwrap();
    }
    std::fs::remove_dir(path).unwrap();
}

#[test]
fn search_migration() {
    let mut cfg: Config = serde_json::from_str(r#"{"version":1,"pinyin":true}"#).unwrap();
    assert_eq!(cfg.search, Default::default());
    cfg.search.retroflex = true;
    cfg.search
        .synonyms
        .insert("开发".into(), vec!["Code".into()]);
    assert_eq!(
        serde_json::from_slice::<Config>(&serde_json::to_vec(&cfg).unwrap()).unwrap(),
        cfg
    );
    cfg.validate().unwrap();
}
#[test]
fn recovery_and_theme_reset() {
    let dir = std::env::temp_dir().join(format!(
        "wox-theme-{}",
        windows::core::GUID::new().unwrap().data1
    ));
    let c = Config {
        font: 19,
        english: true,
        check_updates: true,
        ..Default::default()
    };
    c.save(&dir).unwrap();
    Config::reset_theme(&dir).unwrap();
    let reset = Config::load(&dir);
    assert_eq!(reset.font, Config::default().font);
    assert!(reset.english);
    fs::write(dir.join("settings.json"), b"{").unwrap();
    assert!(Config::reset_theme(&dir).is_err());
    let recovered = Config::load(&dir);
    assert_eq!(recovered.font, 19);
    assert!(!recovered.check_updates);
    recovered.save(&dir).unwrap();
    assert_eq!(Config::read(&dir.join("settings.bak")), Some(c));
    for file in ["settings.json", "settings.bak"] {
        fs::remove_file(dir.join(file)).unwrap();
    }
    fs::remove_dir(dir).unwrap();
}
