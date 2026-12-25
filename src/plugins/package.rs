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
    if !managed(path)
        || !path.is_absolute()
        || path.to_string_lossy().starts_with(['/', char::from(92)])
    {
        return Err("请选择本地 plugin.json");
    }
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

pub fn config_body(file: &Path) -> std::result::Result<String, String> {
    if !file.try_exists().map_err(|e| e.to_string())? {
        return Ok("{}".into());
    }
    let data = read(file)?;
    let raw = String::from_utf8(data).map_err(|e| e.to_string())?;
    Ok(raw.replace("\r\n", "\n").replace('\n', "\r\n"))
}
pub fn save_config(file: &Path, raw: &str) -> std::result::Result<(), String> {
    let raw = raw.replace("\r\n", "\n");
    let value: serde_json::Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
    if !value.is_object() || raw.len() > 16384 {
        return Err("需要 16 KiB 以内的 JSON 对象 / Expected object".into());
    }
    use std::io::Write;
    let tmp = file.with_file_name(format!(
        "{:?}.tmp",
        windows::core::GUID::new().map_err(|e| e.to_string())?
    ));
    let mut out = fs::File::create_new(&tmp).map_err(|e| e.to_string())?;
    let result = out.write_all(raw.as_bytes()).and_then(|_| out.sync_all());
    drop(out);
    if let Err(e) = result.and_then(|_| fs::rename(&tmp, file)) {
        let _ = fs::remove_file(tmp);
        return Err(e.to_string());
    }
    Ok(())
}

fn installed(root: &Path, file: &Path) -> Result<Manifest> {
    use std::os::windows::fs::MetadataExt;
    let m = manifest(file)?;
    let dir = root.join(format!("{}-{}", m.id, m.version));
    let normal = |p: &Path| fs::symlink_metadata(p).is_ok_and(|a| a.file_attributes() & 1024 == 0);
    if file != dir.join("plugin.json")
        || !normal(root)
        || !normal(&dir)
        || !normal(file)
        || !normal(&dir.join(&m.entry))
    {
        return Err("只支持应用安装的本地插件 / Not managed");
    }
    Ok(m)
}
pub fn uninstall(root: &Path, file: &Path) -> Result<()> {
    let m = installed(root, file)?;
    let dir = file.parent().unwrap();
    let err = "清理失败，检查占用或额外文件 / Check for extra files";
    let allowed = ["plugin.json", "config.json", m.entry.as_str()];
    for entry in fs::read_dir(dir).map_err(|_| err)? {
        let entry = entry.map_err(|_| err)?;
        if !entry.file_type().is_ok_and(|t| t.is_file())
            || !entry
                .file_name()
                .to_str()
                .is_some_and(|s| allowed.contains(&s))
        {
            return Err(err);
        }
    }
    fs::remove_file(dir.join(m.entry)).map_err(|_| err)?;
    let config = dir.join("config.json");
    if config.exists() {
        fs::remove_file(config).map_err(|_| err)?
    }
    fs::remove_file(file)
        .and_then(|_| fs::remove_dir(dir))
        .map_err(|_| err)
}

pub fn upgrade(root: &Path, old: &Path, new: &Path) -> Result<bool> {
    let a = installed(root, old)?;
    let b = installed(root, new)?;
    let version = |s: &str| {
        s.split('.')
            .filter_map(|n| n.parse::<u32>().ok())
            .collect::<Vec<_>>()
    };
    if a.id != b.id || version(&a.version) >= version(&b.version) {
        return Err("不是同一插件的新版本");
    }
    Ok(old.with_file_name("config.json").is_file() && !new.with_file_name("config.json").exists())
}
pub fn migrate(root: &Path, old: &Path, new: &Path) -> Result<()> {
    use std::io::Write;
    if !upgrade(root, old, new)? {
        return Err("无可迁移配置或目标配置已存在");
    }
    let bytes = read(&old.with_file_name("config.json"))?;
    if !serde_json::from_slice::<serde_json::Value>(&bytes).is_ok_and(|v| v.is_object()) {
        return Err("旧配置无效");
    }
    let dest = new.with_file_name("config.json");
    let mut out = fs::File::create_new(&dest).map_err(|_| "无法创建新配置")?;
    if out.write_all(&bytes).and_then(|_| out.sync_all()).is_err() {
        drop(out);
        let _ = fs::remove_file(dest);
        return Err("迁移写入失败");
    }
    Ok(())
}

pub struct Verified {
    pub digest: String,
    _locks: Vec<fs::File>,
}
pub fn fingerprint(path: &Path) -> Result<Verified> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::{Win32::Security::Cryptography::CryptHashCertificate2, core::w};
    let mut locks = vec![];
    let mut digest = String::new();
    let mut hash = |file: &Path, limit: u64| -> Result<()> {
        let err = "插件校验失败 / Cannot verify plugin";
        let mut lock = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(file)
            .map_err(|_| err)?;
        let mut data = vec![];
        (&mut lock)
            .take(limit + 1)
            .read_to_end(&mut data)
            .map_err(|_| err)?;
        if data.len() as u64 > limit {
            return Err("插件文件过大 / Plugin too large");
        }
        let mut buf = [0u8; 32];
        let mut n = 32;
        if unsafe {
            CryptHashCertificate2(
                w!("SHA256"),
                0,
                std::ptr::null(),
                data.as_ptr(),
                data.len() as u32,
                buf.as_mut_ptr(),
                &mut n,
            )
        } == 0
            || n != 32
        {
            return Err(err);
        }
        digest.push_str(&buf.iter().map(|v| format!("{v:02x}")).collect::<String>());
        locks.push(lock);
        Ok(())
    };
    if managed(path) {
        hash(path, 16384)?;
        hash(
            &path.with_file_name(manifest(path)?.entry),
            32 * 1024 * 1024,
        )?;
    } else {
        hash(path, 64 * 1024 * 1024)?
    }
    Ok(Verified {
        digest,
        _locks: locks,
    })
}
pub fn verify(path: &Path, expected: &str) -> Result<Verified> {
    if expected.is_empty() {
        return Err("请在设置中保存并确认插件 / Trust plugin first");
    }
    let current = fingerprint(path)?;
    if current.digest != expected {
        return Err("文件变更，已阻止运行。请核实后重新保存 / Plugin changed");
    }
    Ok(current)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "build Python ZIP with examples/plugins/build.ps1 -Python first"]
    fn python_zip() {
        let root = std::env::temp_dir().join(format!(
            "wox Python 中文 {:?}",
            windows::core::GUID::new().unwrap()
        ));
        let zip = std::env::current_dir()
            .unwrap()
            .join("target/plugin-examples/pyecho/pyecho-1.0.0.zip");
        let (_, path) = install(&zip, &root).unwrap();
        let file = Path::new(&path);
        save_config(&file.with_file_name("config.json"), r#"{"prefix":"插件"}"#).unwrap();
        let hash = fingerprint(file).unwrap().digest;
        let guard = verify(file, &hash).unwrap();
        let rows = super::super::run(&path, "中文：🦀", Duration::from_secs(3)).unwrap();
        assert!(matches!(&rows[0].2,crate::core::Action::Text(t) if t=="插件中文：🦀"));
        drop(guard);
        uninstall(&root, file).unwrap();
        fs::remove_dir(root).unwrap();
    }
    #[test]
    #[ignore = "build count ZIP first"]
    fn count_zip() {
        let root = std::env::temp_dir().join(format!(
            "wox-count-{:?}",
            windows::core::GUID::new().unwrap()
        ));
        let zip = std::env::current_dir()
            .unwrap()
            .join("target/plugin-examples/count/count-1.0.0.zip");
        let (_, path) = install(&zip, &root).unwrap();
        let rows = super::super::run(&path, "你好 🦀", Duration::from_secs(3)).unwrap();
        assert_eq!(rows.len(), 3);
        for (row, n) in rows.iter().zip(["4", "3", "11"]) {
            assert!(matches!(&row.2,crate::core::Action::Text(t) if t==n));
        }
        uninstall(&root, Path::new(&path)).unwrap();
        fs::remove_dir(root).unwrap();
    }
    #[test]
    fn lifecycle() {
        let root = std::env::temp_dir().join(format!(
            "wox-upgrade-{:?}",
            windows::core::GUID::new().unwrap()
        ));
        let make = |version: &str| {
            let dir = root.join(format!("echo-{version}"));
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("echo.exe"), b"abc").unwrap();
            let p = dir.join("plugin.json");
            fs::write(
                &p,
                include_str!("../../examples/plugins/echo.json").replace("1.0.0", version),
            )
            .unwrap();
            p
        };
        let old = make("1.2.0");
        let new = make("1.10.0");
        let cfg = old.with_file_name("config.json");
        save_config(&cfg, r#"{"prefix":"你好"}"#).unwrap();
        assert!(save_config(&cfg, "[]").is_err());
        assert!(migrate(&root, &new, &old).is_err());
        migrate(&root, &old, &new).unwrap();
        assert_eq!(
            config_body(&new.with_file_name("config.json")).unwrap(),
            config_body(&cfg).unwrap()
        );
        assert!(migrate(&root, &old, &new).is_err());
        let digest = fingerprint(&old).unwrap().digest;
        assert!(
            digest.ends_with("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
        );
        assert!(verify(&old, "").is_err());
        fs::write(old.with_file_name("echo.exe"), b"modified").unwrap();
        assert!(verify(&old, &digest).is_err());
        let extra = old.with_file_name("user.txt");
        fs::write(&extra, b"keep").unwrap();
        assert!(uninstall(&root, &old).is_err());
        assert!(extra.exists());
        fs::remove_file(extra).unwrap();
        assert!(uninstall(&root.join("foreign"), &old).is_err());
        uninstall(&root, &old).unwrap();
        assert!(new.exists());
        uninstall(&root, &new).unwrap();
        fs::remove_dir(root).unwrap();
    }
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
