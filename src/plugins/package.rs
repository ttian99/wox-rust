use std::{fs, io::Read, path::Path, time::Duration};
type Result<T> = std::result::Result<T, &'static str>;
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub protocol: u32,
    pub id: String,
    pub version: String,
    pub entry: String,
    pub permissions: Vec<String>,
    #[serde(default = "default_timeout")]
    pub timeout_ms: u64,
}
fn default_timeout() -> u64 {
    3000
}
fn read(path: &Path) -> Result<Vec<u8>> {
    let mut data = vec![];
    fs::File::open(path)
        .and_then(|f| f.take(16385).read_to_end(&mut data))
        .map_err(|_| "插件文件读取失败 / Read error")?;
    if data.len() > 16384 {
        return Err("插件文件超过 16 KiB");
    }
    Ok(data)
}
pub fn manifest(path: &Path) -> Result<Manifest> {
    let m: Manifest =
        serde_json::from_slice(&read(path)?).map_err(|_| "清单格式错误 / Invalid manifest")?;
    let valid = |s: &str| {
        !s.is_empty()
            && s.len() <= 64
            && s.bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
    };
    if m.protocol != 1
        || !valid(&m.id)
        || m.id != m.id.to_ascii_lowercase()
        || m.version.split('.').count() != 3
        || !m
            .version
            .split('.')
            .all(|v| v.parse::<u32>().is_ok_and(|n| n.to_string() == v))
        || !m.entry.strip_suffix(".exe").is_some_and(valid)
        || !(100..=3000).contains(&m.timeout_ms)
        || m.permissions.len() > 5
        || !m.permissions.iter().all(|p| {
            matches!(
                p.as_str(),
                "files" | "network" | "clipboard" | "process" | "system"
            )
        })
    {
        return Err("清单版本、权限或入口无效 / Invalid manifest fields");
    }
    if !path.with_file_name(&m.entry).is_file() {
        return Err("插件入口不存在 / Missing entry");
    }
    Ok(m)
}
pub fn managed(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|n| n.eq_ignore_ascii_case("plugin.json"))
}
pub fn prepare(
    path: &Path,
    timeout: Duration,
    input: &str,
) -> Result<(std::process::Command, Duration, Vec<u8>)> {
    let mut request = serde_json::json!({"version":1,"query":input});
    let (cmd, timeout) = if managed(path) {
        let m = manifest(path)?;
        let config = path.with_file_name("config.json");
        let settings = match config.try_exists() {
            Ok(false) => serde_json::json!({}),
            Ok(true) => serde_json::from_slice(&read(&config)?)
                .map_err(|_| "配置 JSON 无效 / Invalid config")?,
            Err(_) => return Err("配置文件不可访问"),
        };
        if !settings.is_object() {
            return Err("插件配置必须是 JSON 对象");
        }
        request["config"] = settings;
        let mut cmd = std::process::Command::new(path.with_file_name(m.entry));
        cmd.current_dir(path.parent().unwrap());
        (cmd, timeout.min(Duration::from_millis(m.timeout_ms)))
    } else {
        (std::process::Command::new(path), timeout)
    };
    let data = serde_json::to_vec(&request).map_err(|_| "请求编码失败")?;
    if data.len() > 65536 {
        return Err("请求超过 64 KiB");
    }
    Ok((cmd, timeout, data))
}

pub fn install(zip: &Path, root: &Path) -> Result<(String, String)> {
    use std::{
        os::windows::process::CommandExt,
        process::{Command, Stdio},
        time::Instant,
    };
    use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
    let error = "ZIP 安装失败，请检查包内文件及 Windows PowerShell";
    if !zip.is_absolute()
        || zip.to_string_lossy().starts_with([char::from(92), '/'])
        || !fs::metadata(zip).is_ok_and(|f| f.is_file() && f.len() <= 32 * 1024 * 1024)
    {
        return Err("请选择本地 ZIP，最大 32 MiB");
    }
    let mut sys = [0; 512];
    let n = unsafe { GetSystemDirectoryW(sys.as_mut_ptr(), 512) } as usize;
    if n == 0 || n >= 512 {
        return Err(error);
    }
    let shell = Path::new(&String::from_utf16_lossy(&sys[..n]))
        .join(r"WindowsPowerShell\v1.0\powershell.exe");
    fs::create_dir_all(root).map_err(|_| error)?;
    let stage = root.join(format!(
        ".stage-{:?}",
        windows::core::GUID::new().map_err(|_| error)?
    ));
    fs::create_dir(&stage).map_err(|_| error)?;
    let result = (|| {
        let mut child = Command::new(shell)
            .creation_flags(0x08000000)
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                include_str!("unpack.ps1"),
            ])
            .env("WOX_ARCHIVE", zip)
            .env("WOX_STAGE", &stage)
            .current_dir(&stage)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| error)?;
        let start = Instant::now();
        loop {
            match child.try_wait() {
                Ok(Some(status)) if status.success() => break,
                Ok(None) if start.elapsed() < Duration::from_secs(10) => {
                    std::thread::sleep(Duration::from_millis(20))
                }
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(error);
                }
            }
        }
        let m = manifest(&stage.join("plugin.json"))?;
        let dest = root.join(format!("{}-{}", m.id, m.version));
        fs::rename(&stage, &dest).map_err(|_| "同版本已安装或无法写入 / Cannot install")?;
        Ok((m.id, dest.join("plugin.json").display().to_string()))
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(stage);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn package_contract() {
        let dir = std::env::temp_dir().join(format!(
            "wox-test-{:?}",
            windows::core::GUID::new().unwrap()
        ));
        fs::create_dir(&dir).unwrap();
        let file = dir.join("plugin.json");
        let spec = include_str!("../../examples/plugins/echo.json");
        fs::write(dir.join("echo.exe"), []).unwrap();
        for invalid in [
            spec.replace("echo.exe", "../echo.exe"),
            spec.replace("1.0.0", "01.0.0"),
            spec.replace("3000", "3001"),
            spec.replace("[]", r#"["unknown"]"#),
            spec.replace(":1,", ":2,"),
        ] {
            fs::write(&file, invalid).unwrap();
            assert!(manifest(&file).is_err());
        }
        fs::write(&file, spec).unwrap();
        let config = dir.join("config.json");
        fs::write(&config, "[]").unwrap();
        assert!(prepare(&file, default_duration(), "").is_err());
        fs::write(&config, r#"{"prefix":"你好"}"#).unwrap();
        let (_, timeout, data) = prepare(&file, default_duration(), "世界").unwrap();
        assert_eq!(timeout, Duration::from_secs(3));
        let request: serde_json::Value = serde_json::from_slice(&data).unwrap();
        assert_eq!(request["config"]["prefix"], "你好");
        fs::write(dir.join("plugins.log"), vec![0; 131072]).unwrap();
        super::super::log(&dir, "private-path", timeout);
        assert!(dir.join("plugins.old.log").exists());
        assert!(
            !fs::read_to_string(dir.join("plugins.log"))
                .unwrap()
                .contains("private-path")
        );
        fs::remove_dir_all(dir).unwrap();
    }
    fn default_duration() -> Duration {
        Duration::from_secs(5)
    }
    #[test]
    #[ignore = "build echo example first; needs Windows PowerShell"]
    fn zip_roundtrip() {
        let dir = std::env::temp_dir().join(format!(
            "wox zip 中文 {:?}",
            windows::core::GUID::new().unwrap()
        ));
        fs::create_dir(&dir).unwrap();
        let exe = std::env::current_exe()
            .unwrap()
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("examples/echo.exe");
        fs::copy(exe, dir.join("echo.exe")).unwrap();
        fs::write(
            dir.join("plugin.json"),
            include_str!("../../examples/plugins/echo.json"),
        )
        .unwrap();
        let ok = std::process::Command::new("powershell.exe")
            .current_dir(&dir)
            .args([
                "-NoProfile",
                "-Command",
                r#"$ErrorActionPreference='Stop'
 Compress-Archive -Path echo.exe,plugin.json -DestinationPath test.zip
 Add-Type -AssemblyName System.IO.Compression.FileSystem
 $z=[IO.Compression.ZipFile]::Open('bad.zip','Create')
 [void]$z.CreateEntry('../outside.exe')
 [void]$z.CreateEntry('plugin.json')
 $z.Dispose()"#,
            ])
            .status()
            .unwrap();
        assert!(ok.success());
        let root = dir.join("installed");
        assert!(install(&dir.join("bad.zip"), &root).is_err());
        assert!(!root.join("outside.exe").exists());
        assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
        let zip = dir.join("test.zip");
        let (id, path) = install(&zip, &root).unwrap();
        assert_eq!(id, "echo");
        assert!(install(&zip, &root).is_err());
        let config = Path::new(&path).with_file_name("config.json");
        for prefix in ["hello", "你好"] {
            fs::write(&config, serde_json::json!({"prefix":prefix}).to_string()).unwrap();
            let rows = super::super::run(&path, "：🦀", default_duration()).unwrap();
            assert!(
                matches!(&rows[0].2,crate::core::Action::Text(t) if *t==format!("{prefix}：🦀"))
            );
        }
        fs::remove_dir_all(dir).unwrap();
    }
}
