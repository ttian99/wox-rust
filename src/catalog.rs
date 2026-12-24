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
                alias = t
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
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
pub fn scan() -> Result<Vec<App>> {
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
