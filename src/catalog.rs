use crate::core::{App, Source};
use std::{collections::BTreeMap, path::Path};
use windows::{
    Win32::{System::Com::*, UI::Shell::*},
    core::*,
};
use winreg::{RegKey, enums::*};
type Entries = BTreeMap<String, App>;
unsafe fn take(p: PWSTR) -> String {
    unsafe {
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0.cast()));
        s
    }
}
fn add(out: &mut Entries, path: &Path, source: Source) {
    if !path.is_absolute() || !path.is_file() {
        return;
    }
    let ext = path
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase();
    if !matches!(ext.as_str(), "exe" | "lnk" | "bat" | "appref-ms") {
        return;
    }
    let mut alias = String::new();
    let id = path.to_string_lossy().to_string();
    if ext == "lnk" {
        unsafe {
            let Ok(link) =
                CoCreateInstance::<_, IShellLinkW>(&ShellLink, None, CLSCTX_INPROC_SERVER)
            else {
                return;
            };
            let Ok(file) = link.cast::<IPersistFile>() else {
                return;
            };
            if file.Load(&HSTRING::from(id.as_str()), STGM_READ).is_err() {
                return;
            }
            let mut buf = [0; 4096];
            if link.GetPath(&mut buf, std::ptr::null_mut(), 0).is_ok() {
                let target = String::from_utf16_lossy(
                    &buf[..buf.iter().position(|&x| x == 0).unwrap_or(buf.len())],
                );
                let t = Path::new(&target);
                if t.is_absolute() && !t.exists() {
                    return;
                }
                // Keep the absolute alias only for plain links. Launch via the original id.
                buf.fill(0);
                let no_args = link.GetArguments(&mut buf).is_ok() && buf[0] == 0;
                buf.fill(0);
                let plain = t.is_absolute()
                    && t.extension().is_some_and(|x| x.eq_ignore_ascii_case("exe"))
                    && no_args
                    && link.GetWorkingDirectory(&mut buf).is_ok()
                    && buf[0] == 0;
                if plain {
                    alias = target;
                } else {
                    alias = t
                        .file_stem()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned();
                }
            }
        }
    }
    out.entry(id.to_lowercase()).or_insert(App {
        name: path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
        id,
        source,
        alias,
    });
}
fn menu(out: &mut Entries, path: &Path) {
    if let Ok(entries) = path.read_dir() {
        for entry in entries.flatten() {
            if let Ok(kind) = entry.file_type() {
                if kind.is_dir() {
                    menu(out, &entry.path())
                } else if kind.is_file() {
                    add(out, &entry.path(), Source::Menu)
                }
            }
        }
    }
}
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Rules {
    pub folders: Vec<String>,
    pub depth: u8,
    pub exclude: Vec<String>,
}
impl Default for Rules {
    fn default() -> Self {
        Self {
            folders: vec![],
            depth: 2,
            exclude: vec!["unins*.exe".into()],
        }
    }
}
fn matches_name(name: &str, pattern: &str) -> bool {
    let Some((first, last)) = pattern.split_once('*') else {
        return name == pattern;
    };
    let Some(mut rest) = name.strip_prefix(first) else {
        return false;
    };
    let mut parts = last.split('*').peekable();
    while let Some(part) = parts.next() {
        if parts.peek().is_none() {
            return rest.ends_with(part);
        }
        let Some((_, tail)) = rest.split_once(part) else {
            return false;
        };
        rest = tail;
    }
    false
}
fn visit(out: &mut Entries, dir: &Path, left: u8, exclude: &[String]) {
    use std::os::windows::fs::MetadataExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT as REPARSE;
    if !std::fs::symlink_metadata(dir).is_ok_and(|m| m.file_attributes() & REPARSE == 0) {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_lowercase();
        if exclude.iter().any(|x| matches_name(&name, x)) {
            continue;
        }
        let Ok(m) = entry.metadata() else { continue };
        if m.file_attributes() & REPARSE != 0 {
            continue;
        }
        if m.is_dir() {
            if left > 0 {
                visit(out, &entry.path(), left - 1, exclude)
            }
        } else if m.is_file() {
            add(out, &entry.path(), Source::Custom)
        }
    }
}
impl Rules {
    fn collect(&self, out: &mut Entries) {
        let exclude: Vec<_> = self.exclude.iter().map(|s| s.to_lowercase()).collect();
        for root in &self.folders {
            FOUND.store(out.len(), Ordering::Relaxed);
            visit(out, Path::new(root), self.depth, &exclude)
        }
    }
}
#[test]
fn portable_folders() {
    use std::fs;
    let root = std::env::temp_dir().join(format!("wox-index-{}", std::process::id()));
    for d in ["tools", "SKIP"] {
        fs::create_dir_all(root.join(d)).unwrap()
    }
    for file in [
        "OK.EXE",
        "tools/便携.bat",
        "SKIP/test.exe",
        "Uninstall.exe",
        "readme.txt",
    ] {
        fs::write(root.join(file), []).unwrap()
    }
    let mut r = Rules {
        folders: vec![root.display().to_string(); 2],
        depth: 0,
        ..Default::default()
    };
    r.exclude.push("skip".into());
    let mut out = Entries::new();
    r.collect(&mut out);
    assert_eq!(out.len(), 1);
    r.depth = 1;
    r.collect(&mut out);
    assert_eq!(out.len(), 2);
    assert!(out.values().any(|a| a.name == "便携"));
    fs::remove_dir_all(root).unwrap();
}
#[cfg(test)]
pub fn scan() -> Result<Vec<App>> {
    scan_with(&Rules::default())
}
use std::sync::atomic::{AtomicUsize, Ordering};
static STAGE: AtomicUsize = AtomicUsize::new(0);
static FOUND: AtomicUsize = AtomicUsize::new(0);
pub fn progress() -> (usize, usize) {
    (STAGE.load(Ordering::Relaxed), FOUND.load(Ordering::Relaxed))
}
fn progress_at(stage: usize, n: usize) {
    FOUND.store(n, Ordering::Relaxed);
    STAGE.store(stage, Ordering::Relaxed);
}
pub fn scan_with(rules: &Rules) -> Result<Vec<App>> {
    struct EndScan;
    impl Drop for EndScan {
        fn drop(&mut self) {
            progress_at(0, 0)
        }
    }
    let _end = EndScan;
    progress_at(1, 0);
    let mut out = Entries::new();
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        struct Guard;
        impl Drop for Guard {
            fn drop(&mut self) {
                unsafe { CoUninitialize() }
            }
        }
        let _guard = Guard;
        for folder in [FOLDERID_Programs, FOLDERID_CommonPrograms] {
            let path = take(SHGetKnownFolderPath(&folder, KF_FLAG_DEFAULT, None)?);
            menu(&mut out, Path::new(&path));
        }
        progress_at(2, out.len());
        for hive in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
            for view in [KEY_WOW64_32KEY, KEY_WOW64_64KEY] {
                if let Ok(root) = RegKey::predef(hive).open_subkey_with_flags(
                    r"Software\Microsoft\Windows\CurrentVersion\App Paths",
                    KEY_READ | view,
                ) {
                    for key in root.enum_keys().flatten() {
                        if let Ok(value) = root
                            .open_subkey(key)
                            .and_then(|k| k.get_value::<String, _>(""))
                        {
                            add(
                                &mut out,
                                Path::new(value.trim_matches('"')),
                                Source::Registry,
                            )
                        }
                    }
                }
            }
        }
        progress_at(3, out.len());
        let folder: IShellItem = SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)?;
        let items: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
        loop {
            let mut slot = [None];
            items.Next(&mut slot, None)?;
            let Some(item) = slot[0].take() else { break };
            let Ok(p) = item.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING) else {
                continue;
            };
            let raw = take(p);
            let key = raw.rsplit('\\').next().unwrap_or_default();
            if !key.contains('!') {
                continue;
            }
            if let Ok(p) = item.GetDisplayName(SIGDN_NORMALDISPLAY) {
                out.insert(
                    key.to_lowercase(),
                    App {
                        name: take(p),
                        id: format!("shell:AppsFolder\\{key}"),
                        source: Source::Packaged,
                        alias: String::new(),
                    },
                );
            }
        }
        progress_at(4, out.len());
        rules.collect(&mut out);
    }
    Ok(out.into_values().collect())
}
#[test]
#[ignore]
fn installed() {
    let items = scan().unwrap();
    for source in [Source::Menu, Source::Registry, Source::Packaged] {
        let n = items.iter().filter(|a| a.source == source).count();
        println!("{source:?} {n}");
        assert!(n > 0)
    }
}
