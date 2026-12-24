use crate::core::{App, Source};
use std::path::Path;
fn extension(path: &str, ext: &str) -> bool {
    Path::new(path)
        .extension()
        .is_some_and(|v| v.eq_ignore_ascii_case(ext))
}
pub fn candidate(app: &App) -> bool {
    app.source != Source::Packaged
        && Path::new(&app.id).is_absolute()
        && (extension(&app.id, "exe") || extension(&app.id, "lnk"))
}
struct Program {
    exe: String,
    params: String,
    dir: String,
}
fn decode(buf: &[u16]) -> Option<String> {
    String::from_utf16(&buf[..buf.iter().position(|x| *x == 0)?]).ok()
}
fn resolve(app: &App) -> Option<Program> {
    use windows::{
        Win32::{System::Com::*, UI::Shell::*},
        core::{HSTRING, Interface},
    };
    if !candidate(app) {
        return None;
    }
    let mut result = Program {
        exe: app.id.clone(),
        params: String::new(),
        dir: String::new(),
    };
    if extension(&app.id, "lnk") {
        // The launcher UI thread owns a COM apartment.
        unsafe {
            let link: IShellLinkW =
                CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
            let file: IPersistFile = link.cast().ok()?;
            file.Load(&HSTRING::from(app.id.as_str()), STGM_READ).ok()?;
            let mut buf = vec![0; 32768];
            link.GetPath(&mut buf, std::ptr::null_mut(), 0).ok()?;
            result.exe = decode(&buf)?;
            buf.fill(0);
            link.GetArguments(&mut buf).ok()?;
            result.params = decode(&buf)?;
            buf.fill(0);
            link.GetWorkingDirectory(&mut buf).ok()?;
            result.dir = decode(&buf)?;
        }
    }
    let path = Path::new(&result.exe);
    (path.is_absolute() && extension(&result.exe, "exe") && path.is_file()).then_some(result)
}
fn append(original: &str, extra: &str) -> Option<String> {
    if extra.contains(['\0', '\r', '\n']) {
        return None;
    }
    let args = match (original.is_empty(), extra.is_empty()) {
        (_, true) => original.to_owned(),
        (true, _) => extra.to_owned(),
        _ => format!("{original} {extra}"),
    };
    (args.encode_utf16().count() < 32767).then_some(args)
}
#[test]
fn quoted_args() {
    assert_eq!(
        append("--profile", "\"My Folder\"").unwrap(),
        "--profile \"My Folder\""
    );
    assert!(append("", "a\0b").is_none())
}
pub fn launch(app: &App, extra: Option<&str>) -> bool {
    use windows_sys::{
        Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
        core::w,
    };
    let Some(p) = resolve(app) else { return false };
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
    let dir = wide(&p.dir);
    let Some(args) = append(&p.params, extra.unwrap_or_default()) else {
        return false;
    };
    unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            if extra.is_some() {
                w!("open")
            } else {
                w!("runas")
            },
            wide(&p.exe).as_ptr(),
            wide(&args).as_ptr(),
            if p.dir.is_empty() {
                std::ptr::null()
            } else {
                dir.as_ptr()
            },
            SW_SHOWNORMAL,
        ) as usize
            > 32
    }
}
#[test]
fn launch_targets() {
    let mut item = App {
        id: std::env::current_exe().unwrap().display().to_string(),
        name: String::new(),
        source: Source::File,
        alias: String::new(),
    };
    assert!(resolve(&item).is_some());
    for value in [
        "relative.exe",
        r"C:\note.txt",
        r"C:\test.bat",
        "shell:AppsFolder\\name",
    ] {
        item.id = value.into();
        assert!(!candidate(&item))
    }
}
#[test]
fn shortcut_arguments() {
    use windows::{
        Win32::{System::Com::*, UI::Shell::*},
        core::{HSTRING, Interface},
    };
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
        let exe = std::env::current_exe().unwrap();
        let dir = exe.parent().unwrap();
        let path = dir.join(format!("arg-fixture-{}.lnk", std::process::id()));
        {
            let link: IShellLinkW =
                CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
            link.SetPath(&HSTRING::from(exe.as_os_str())).unwrap();
            link.SetWorkingDirectory(&HSTRING::from(dir.as_os_str()))
                .unwrap();
            link.SetArguments(&HSTRING::from("--flag")).unwrap();
            let file: IPersistFile = link.cast().unwrap();
            file.Save(&HSTRING::from(path.as_os_str()), true).unwrap();
        }
        let item = App {
            name: String::new(),
            source: Source::Menu,
            id: path.display().to_string(),
            alias: String::new(),
        };
        let p = resolve(&item).unwrap();
        std::fs::remove_file(path).unwrap();
        CoUninitialize();
        assert!(p.exe.eq_ignore_ascii_case(&exe.display().to_string()));
        assert_eq!(append(&p.params, "abc").unwrap(), "--flag abc");
        assert!(p.dir.eq_ignore_ascii_case(&dir.display().to_string()));
    }
}
