use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};
static REBUILD: AtomicBool = AtomicBool::new(false);
pub fn rebuild() -> bool {
    REBUILD.load(Ordering::Relaxed)
}

fn log(dir: &Path, event: &str, line: u32) {
    let file = dir.join("crash.log");
    if fs::metadata(&file).is_ok_and(|m| m.len() >= 65536) {
        let _ = fs::rename(&file, dir.join("crash.previous.log"));
    }
    if let Ok(mut out) = fs::OpenOptions::new().create(true).append(true).open(file) {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let _ = writeln!(
            out,
            "{now} {} {event} line={line} pid={} arch={}",
            env!("CARGO_PKG_VERSION"),
            std::process::id(),
            std::env::consts::ARCH
        );
    }
}
fn begin(dir: &Path) -> bool {
    let _ = fs::create_dir_all(dir);
    let marker = dir.join("session.active");
    let dirty = marker.is_file();
    if dirty {
        log(dir, "unclean-exit-rebuild", 0);
    }
    let _ = fs::write(marker, b"v1");
    dirty
}
pub struct Session(PathBuf);
impl Session {
    pub fn start() -> Self {
        let dir = crate::worker::home();
        REBUILD.store(begin(&dir), Ordering::Relaxed);
        let dest = dir.clone();
        let ui_thread = std::thread::current().id();
        std::panic::set_hook(Box::new(move |info| {
            // Never write panic payloads, absolute paths or user input.
            if let Some(loc) = info.location() {
                let source = Path::new(loc.file())
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("unknown");
                let role = if std::thread::current().id() == ui_thread {
                    "main"
                } else {
                    "background"
                };
                log(&dest, &format!("panic {source} role={role}"), loc.line());
            } else {
                log(&dest, "panic", 0)
            }
        }));
        Self(dir)
    }
    pub fn finish(self) {
        let _ = fs::remove_file(self.0.join("session.active"));
    }
}
#[test]
fn interrupted_session() {
    let dir = std::env::temp_dir().join(format!(
        "wox-recovery-{}",
        windows::core::GUID::new().unwrap().data1
    ));
    assert!(!begin(&dir));
    assert!(begin(&dir));
    let path = dir.join("crash.log");
    assert!(
        fs::read_to_string(&path)
            .unwrap()
            .contains("unclean-exit-rebuild")
    );
    fs::write(&path, vec![0; 65536]).unwrap();
    log(&dir, "panic test.rs", 8);
    assert!(dir.join("crash.previous.log").is_file());
    assert!(
        fs::read_to_string(&path)
            .unwrap()
            .contains("test.rs line=8")
    );
    Session(dir.clone()).finish();
    assert!(!begin(&dir));
    Session(dir.clone()).finish();
    for file in ["crash.log", "crash.previous.log"] {
        fs::remove_file(dir.join(file)).unwrap();
    }
    fs::remove_dir(dir).unwrap();
}

#[test]
fn panic_privacy() {
    if std::env::var_os("WOX_TEST_PANIC_CHILD").is_some() {
        let _session = Session::start();
        panic!("sensitive-test-value");
    }
    let root = std::env::temp_dir().join(format!(
        "wox-panic-{:?}",
        windows::core::GUID::new().unwrap()
    ));
    let result = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "recovery::panic_privacy"])
        .env("WOX_TEST_PANIC_CHILD", "1")
        .env("LOCALAPPDATA", &root)
        .output()
        .unwrap();
    assert!(!result.status.success());
    let dir = root.join("WoxRust");
    let file = dir.join("crash.log");
    let data = fs::read_to_string(&file).unwrap();
    assert!(data.contains("panic recovery.rs role=main") && !data.contains("sensitive-test-value"));
    assert!(begin(&dir));
    Session(dir.clone()).finish();
    fs::remove_file(file).unwrap();
    fs::remove_dir(dir).unwrap();
    fs::remove_dir(root).unwrap();
}

pub fn diagnostics(dir: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dir)?;
    let cfg = crate::config::Config::load(dir);
    let summary = format!(
        "Wox Rust {} {}\nactive_marker={}\nsettings={} backup={} crash_log={}\nplugins_configured={}\n",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::ARCH,
        dir.join("session.active").exists(),
        dir.join("settings.json").is_file(),
        dir.join("settings.bak").is_file(),
        dir.join("crash.log").is_file(),
        !cfg.plugins.trim().is_empty()
    );
    fs::write(dir.join("diagnostics.txt"), summary)
}

#[test]
fn diagnostic_privacy() {
    let dir = std::env::temp_dir().join(format!("wox-diag-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("settings.json"), r#"{"aliases":"secret-value"}"#).unwrap();
    diagnostics(&dir).unwrap();
    let report = fs::read_to_string(dir.join("diagnostics.txt")).unwrap();
    assert!(report.contains(env!("CARGO_PKG_VERSION")) && !report.contains("secret-value"));
    for name in ["settings.json", "diagnostics.txt"] {
        fs::remove_file(dir.join(name)).unwrap();
    }
    fs::remove_dir(dir).unwrap();
}
