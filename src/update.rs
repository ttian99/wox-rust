use std::path::Path;
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");
pub fn kind() -> &'static str {
    let dir = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
        .open_subkey("Software\\WoxRust")
        .and_then(|k| k.get_value::<String, _>("InstallDir"));
    if let (Ok(path), Ok(exe)) = (dir, std::env::current_exe()) {
        if Path::new(&path)
            .join("wox-rust.exe")
            .canonicalize()
            .is_ok_and(|p| p == exe.canonicalize().unwrap_or_default())
        {
            return "msi";
        }
    }
    "zip"
}

use std::{
    io::{BufRead, BufReader},
    os::windows::process::CommandExt,
    process::{Command, Stdio},
    sync::Mutex,
};
use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
#[derive(Clone)]
pub struct Release {
    pub version: String,
    pub notes: String,
    pub size: u64,
}
#[derive(Clone, Default)]
pub enum State {
    #[default]
    Idle,
    Checking,
    Downloading(u8),
    Preparing,
    Exit,
    Ready(Release, std::path::PathBuf),
    Current,
    Available(Release),
    Error(String),
}
static STATE: Mutex<State> = Mutex::new(State::Idle);
pub fn state() -> State {
    STATE.lock().unwrap().clone()
}
fn set(s: State) {
    *STATE.lock().unwrap() = s;
}
fn skipped() -> std::path::PathBuf {
    crate::worker::home().join("skip-version.txt")
}
pub fn skip(version: &str) -> Result<()> {
    std::fs::write(skipped(), version).map_err(|e| e.to_string())?;
    set(State::Idle);
    Ok(())
}
pub fn check(auto: Option<usize>) {
    let mut state = STATE.lock().unwrap();
    if !matches!(*state, State::Idle | State::Current | State::Error(_)) {
        return;
    }
    *state = State::Checking;
    drop(state);
    std::thread::spawn(move || {
        let next = match latest() {
            Ok(Some(info)) => State::Available(info),
            Ok(None) => State::Current,
            Err(e) => State::Error(e),
        };
        if let (Some(hwnd), State::Available(info)) = (auto, &next) {
            if std::fs::read_to_string(skipped()).ok().as_ref() == Some(&info.version) {
                set(State::Idle);
                return;
            }
            unsafe {
                windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(
                    hwnd as _,
                    windows_sys::Win32::UI::WindowsAndMessaging::WM_APP + 15,
                    0,
                    0,
                );
            }
        }
        set(next)
    });
}

type Result<T> = std::result::Result<T, String>;
fn command(mode: &str) -> Result<Command> {
    let mut buf = [0u16; 512];
    let n = unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), 512) } as usize;
    if n == 0 || n >= buf.len() {
        return Err("Windows system directory unavailable".into());
    }
    let system = String::from_utf16_lossy(&buf[..n]);
    let mut cmd = Command::new(Path::new(&system).join(r"WindowsPowerShell\v1.0\powershell.exe"));
    cmd.creation_flags(0x08000000)
        .current_dir(system)
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            include_str!("update.ps1"),
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .env("WOX_MODE", mode)
        .env("WOX_MODULUS", include_str!("update-key.txt").trim());
    Ok(cmd)
}
fn version(raw: &str) -> Option<[u32; 3]> {
    let mut parts = raw.split('.');
    let mut out = [0; 3];
    for value in &mut out {
        let s = parts.next()?;
        *value = s.parse().ok()?;
        if value.to_string() != s {
            return None;
        }
    }
    parts.next().is_none().then_some(out)
}
fn decode(data: &[u8], current: &str, ext: &str) -> Result<Option<Release>> {
    let invalid = "GitHub 版本或附件异常 / Invalid release";
    let json: serde_json::Value = serde_json::from_slice(data).map_err(|_| invalid)?;
    if json["draft"] != false || json["prerelease"] != false {
        return Err(invalid.into());
    }
    let tag = json["tag_name"]
        .as_str()
        .and_then(|t| t.strip_prefix('v'))
        .ok_or(invalid)?;
    if version(tag).ok_or(invalid)? <= version(current).ok_or(invalid)? {
        return Ok(None);
    }
    let name = format!("WoxRust-{tag}-windows-x64.{ext}");
    let files = json["assets"].as_array().ok_or(invalid)?;
    let file = files.iter().find(|f| f["name"] == name).ok_or(invalid)?;
    let size = file["size"]
        .as_u64()
        .filter(|v| (1..=5_000_000).contains(v))
        .ok_or(invalid)?;
    let notes = json["body"]
        .as_str()
        .unwrap_or_default()
        .chars()
        .filter(|c| !c.is_control() || *c == '\n')
        .take(580)
        .collect();
    Ok(Some(Release {
        version: tag.into(),
        notes,
        size,
    }))
}
fn latest() -> Result<Option<Release>> {
    let output = command("latest")?.output().map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err("检查失败，请检查网络或稍后重试 / Check failed".into());
    }
    decode(&output.stdout, CURRENT, kind())
}
#[test]
fn stable_updates() {
    assert!(version("1.10.0") > version("1.9.99"));
    for s in ["1.2", "1.0.0-beta", "01.1.2", "1.0.0.3", "1.0.0/../"] {
        assert!(version(s).is_none())
    }
    let mut release = serde_json::json!({"draft":false,"prerelease":false,"tag_name":"v1.10.0","body":"说明","assets":[{"name":"count-1.0.0.zip","size":88},{"name":"WoxRust-1.10.0-windows-x64.zip","size":1234}]});
    let check = |r: &serde_json::Value, ext| decode(&serde_json::to_vec(r).unwrap(), "1.9.9", ext);
    assert_eq!(check(&release, "zip").unwrap().unwrap().size, 1234);
    assert!(check(&release, "msi").is_err());
    release["prerelease"] = true.into();
    assert!(check(&release, "zip").is_err());
    release["prerelease"] = false.into();
    release["assets"][1]["size"] = 5000001.into();
    assert!(check(&release, "zip").is_err());
}
#[test]
#[ignore = "public GitHub API"]
fn live_release() {
    let output = command("latest").unwrap().output().unwrap();
    assert!(output.status.success());
    for kind in ["zip", "msi"] {
        let info = decode(&output.stdout, "0.0.0", kind).unwrap().unwrap();
        println!("v{} {kind} {}", info.version, info.size);
        assert!(
            decode(&output.stdout, &info.version, kind)
                .unwrap()
                .is_none()
        );
    }
}

pub fn download(info: Release) {
    let mut lock = STATE.lock().unwrap();
    if !matches!(&*lock,State::Available(r) if r.version==info.version) {
        return;
    }
    *lock = State::Downloading(0);
    drop(lock);
    std::thread::spawn(move || {
        let dest = crate::worker::home().join("updates");
        let next = match fetch(&info, &dest) {
            Ok(path) => State::Ready(info, path),
            Err(e) => State::Error(e),
        };
        set(next)
    });
}
fn fetch(info: &Release, root: &Path) -> Result<std::path::PathBuf> {
    let make = || "无法创建更新目录 / Cannot stage update".to_owned();
    let stage = root.join(format!(
        "{:?}",
        windows::core::GUID::new().map_err(|_| make())?
    ));
    std::fs::create_dir_all(root)
        .and_then(|_| std::fs::create_dir(&stage))
        .map_err(|_| make())?;
    let name = format!("WoxRust-{}-windows-x64.{}", info.version, kind());
    let result = (|| {
        let mut child = command("fetch")?
            .env("WOX_STAGE", &stage)
            .env("WOX_VERSION", &info.version)
            .env("WOX_PACKAGE", &name)
            .env("WOX_SIZE", info.size.to_string())
            .spawn()
            .map_err(|e| e.to_string())?;
        for line in BufReader::new(child.stdout.take().unwrap())
            .lines()
            .map_while(std::result::Result::ok)
        {
            if let Ok(n) = line.parse::<u8>() {
                set(State::Downloading(n.min(99)))
            }
        }
        let status = child.wait().map_err(|e| e.to_string())?;
        if !status.success() {
            return Err(match status.code() {
                Some(23) => "校验或签名失败，已阻止更新 / Verification failed",
                _ => "下载失败或缺少签名，请重试 / Download failed",
            }
            .into());
        }
        Ok(stage.join(name))
    })();
    if result.is_err() {
        let _ = std::fs::remove_dir_all(stage);
    }
    result
}

pub fn apply(info: Release, file: std::path::PathBuf) {
    set(State::Preparing);
    std::thread::spawn(move || {
        let result = (|| -> Result<()> {
            let err = "安装前复核失败 / Pre-install check failed";
            let mut child = command("apply")?
                .env("WOX_EXE", std::env::current_exe().map_err(|_| err)?)
                .env("WOX_PARENT", std::process::id().to_string())
                .env("WOX_VERSION", &info.version)
                .env("WOX_SIZE", info.size.to_string())
                .env("WOX_PACKAGE", file.file_name().ok_or(err)?)
                .env("WOX_STAGE", file.parent().ok_or(err)?)
                .spawn()
                .map_err(|_| err)?;
            let mut msg = String::new();
            BufReader::new(child.stdout.take().unwrap())
                .read_line(&mut msg)
                .map_err(|_| err)?;
            if msg.trim() != "READY" {
                let _ = child.wait();
                return Err(err.into());
            }
            Ok(())
        })();
        set(match result {
            Ok(()) => State::Exit,
            Err(e) => State::Error(e),
        })
    });
}
