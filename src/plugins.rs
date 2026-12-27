pub mod package;
use crate::{core::Action, tools::Row};
use std::{
    collections::BTreeMap,
    io::{Read, Write},
    os::windows::process::CommandExt,
    path::Path,
    process::Stdio,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
pub fn parse(raw: &str) -> Result<BTreeMap<String, (bool, &str)>, String> {
    let mut list = BTreeMap::new();
    for (i, line) in raw.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let (key, file) = line.trim().split_once(' ').unwrap_or(("", ""));
        let id = key.trim_start_matches(['+', '-']).to_lowercase();
        let path = Path::new(file);
        if id.is_empty()
            || key.len() != id.len() + 1
            || !id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
            || !path.is_absolute()
            || file.starts_with(r"\\")
            || file.starts_with("//")
            || file.chars().any(char::is_control)
            || !package::managed(path)
                && !path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
            || list.insert(id, (key.starts_with('+'), file)).is_some()
        {
            return Err(format!(
                "插件名或 EXE / plugin.json 路径无效 / Invalid plugin #{}",
                i + 1
            ));
        }
    }
    Ok(list)
}
pub fn rows(raw: &str, term: &str) -> Vec<Row> {
    if crate::plugins_disabled() {
        return Vec::new();
    }
    let (name, input) = term
        .trim()
        .split_once(char::is_whitespace)
        .unwrap_or((term.trim(), ""));
    let name = name.to_lowercase();
    let mut rows = vec![];
    for (id, (active, path)) in parse(raw).unwrap_or_default() {
        if !active || !id.starts_with(&name) {
            continue;
        }
        let action = if name == id {
            Action::Plugin(path.into(), input.into())
        } else {
            Action::Restore(format!(":plug {id} "))
        };
        rows.push((
            format!(
                "{id}  ·  {}",
                if id == name {
                    "Enter 运行 / Run"
                } else {
                    "选择 / Select"
                }
            ),
            path.into(),
            action,
        ));
    }
    if rows.is_empty() {
        rows.push((
            "无启用的匹配插件 / No active plugins".into(),
            "设置 → 插件 / Settings → Plugins".into(),
            Action::Ignore,
        ))
    }
    rows
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Response {
    items: Vec<Item>,
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Item {
    title: String,
    text: String,
}
fn response(data: &[u8]) -> Result<Vec<Row>, &'static str> {
    let parsed: Response = serde_json::from_slice(data).map_err(|_| "无效 JSON / Invalid JSON")?;
    if parsed.items.is_empty() || parsed.items.len() > 30 {
        return Err("结果应为 1–30 项 / Invalid result count");
    }
    parsed
        .items
        .into_iter()
        .map(|item| {
            if item.title.trim().is_empty()
                || item.title.chars().any(char::is_control)
                || item.text.contains('\0')
            {
                return Err("无效文本 / Invalid text");
            }
            Ok((
                item.title,
                "Enter 复制插件结果 / Copy output".into(),
                Action::Text(item.text),
            ))
        })
        .collect()
}
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE},
    System::JobObjects::*,
};
pub(crate) struct Job(HANDLE);
impl Drop for Job {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}
pub(crate) fn attach(child: &std::process::Child) -> Option<Job> {
    use std::os::windows::io::AsRawHandle;
    unsafe {
        let h = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if h.is_null() {
            return None;
        }
        let job = Job(h);
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if SetInformationJobObject(
            h,
            JobObjectExtendedLimitInformation,
            (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            std::mem::size_of_val(&info) as _,
        ) == 0
            || AssignProcessToJobObject(h, child.as_raw_handle()) == 0
        {
            return None;
        }
        Some(job)
    }
}
#[test]
#[ignore = "build example echo first"]
fn example_roundtrip() {
    let path = echo_fixture();
    let path = path.to_str().unwrap();
    assert_eq!(
        invoke(
            path,
            "",
            Duration::from_secs(1),
            generation().wrapping_sub(1)
        )
        .err(),
        Some("插件已停止 / Stopped")
    );
    assert_eq!(
        run(path, "__crash", Duration::from_secs(3)).err(),
        Some("插件异常退出 / Plugin failed")
    );
    let rows = run(path, "中文：&", Duration::from_secs(3)).unwrap();
    assert!(matches!(&rows[0].2,Action::Text(s) if s=="中文：&"));
    assert!(matches!(
        run(path, "__timeout", Duration::from_millis(350)),
        Err("插件超时 / Timeout")
    ));
    assert!(matches!(
        run(path, "__large", Duration::from_secs(3)),
        Err("结果超过 64 KiB / Output too large")
    ));
}
use std::sync::atomic::{AtomicU64, Ordering};
static GENERATION: AtomicU64 = AtomicU64::new(0);
pub fn generation() -> u64 {
    GENERATION.load(Ordering::Acquire)
}
pub fn reload() {
    GENERATION.fetch_add(1, Ordering::AcqRel);
}
const MAX: u64 = 65536;
#[cfg(test)]
fn run(path: &str, input: &str, timeout: Duration) -> Result<Vec<Row>, &'static str> {
    invoke(path, input, timeout, generation())
}
pub fn invoke(
    path: &str,
    input: &str,
    timeout: Duration,
    epoch: u64,
) -> Result<Vec<Row>, &'static str> {
    let cancelled = "插件已停止 / Stopped";
    if crate::plugins_disabled() || epoch != generation() {
        return Err(cancelled);
    }
    let start = Instant::now();
    let (mut command, timeout, data) = package::prepare(Path::new(path), timeout, input)?;
    let mut child = command
        .creation_flags(0x08000000)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "插件启动失败 / Launch failed")?;
    let Some(_job) = attach(&child) else {
        let _ = child.kill();
        let _ = child.wait();
        return Err("插件进程管理失败 / Job failed");
    };
    let mut stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    thread::spawn(move || {
        let _ = stdin.write_all(&data);
    });
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut data = Vec::new();
        let result = stdout.take(MAX + 1).read_to_end(&mut data).map(|_| data);
        let _ = tx.send(result);
    });
    let result = (|| {
        let timeout_msg = "插件超时 / Timeout";
        let data = loop {
            if epoch != generation() {
                return Err(cancelled);
            }
            let remaining = timeout.saturating_sub(start.elapsed());
            if remaining.is_zero() {
                return Err(timeout_msg);
            }
            match rx.recv_timeout(remaining.min(Duration::from_millis(25))) {
                Ok(Ok(bytes)) => break bytes,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                _ => return Err("读取失败 / Read failed"),
            }
        };
        if data.len() > MAX as usize {
            return Err("结果超过 64 KiB / Output too large");
        }
        loop {
            if epoch != generation() {
                return Err(cancelled);
            }
            if let Some(status) = child.try_wait().map_err(|_| "进程状态读取失败")? {
                return if status.success() {
                    response(&data)
                } else {
                    Err("插件异常退出 / Plugin failed")
                };
            }
            if start.elapsed() >= timeout {
                return Err(timeout_msg);
            }
            thread::sleep(Duration::from_millis(5));
        }
    })();
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    result
}
#[test]
fn contract() {
    let raw = r"+echo C:\My Apps\echo.exe
-disabled C:\Tools\tool.exe";
    assert!(matches!(&rows(raw,"echo abc")[0].2,Action::Plugin(_,s) if s=="abc"));
    assert!(matches!(rows(raw, "disabled")[0].2, Action::Ignore));
    assert!(parse("+bad script.cmd").is_err());
    assert!(response(br#"{"items":[{"title":"test","text":"hi"}]}"#).is_ok());
    assert!(response(br#"{"items":[{"title":"test","text":"hi","command":"no"}]}"#).is_err());
}

static STATUS: std::sync::Mutex<BTreeMap<String, &'static str>> =
    std::sync::Mutex::new(BTreeMap::new());
pub fn status(path: &str) -> &'static str {
    STATUS
        .lock()
        .ok()
        .and_then(|map| map.get(path).copied())
        .unwrap_or("未运行 / Not run")
}
pub fn report(path: &str, state: &'static str) {
    if let Ok(mut map) = STATUS.lock() {
        if map.len() >= 128 && !map.contains_key(path) {
            map.pop_first();
        }
        map.insert(path.to_owned(), state);
    }
}
pub fn log_id(path: &str) -> u64 {
    std::hash::BuildHasher::hash_one(
        &std::hash::BuildHasherDefault::<std::collections::hash_map::DefaultHasher>::default(),
        path,
    )
}
pub fn log(dir: &Path, path: &str, elapsed: Duration) {
    use std::{
        fs,
        time::{SystemTime, UNIX_EPOCH},
    };
    let file = dir.join("plugins.log");
    if fs::metadata(&file).is_ok_and(|m| m.len() >= 128 * 1024)
        && fs::rename(&file, dir.join("plugins.old.log")).is_err()
    {
        return;
    }
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(file) {
        let seconds = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let id = log_id(path);
        let _ = writeln!(
            f,
            "{seconds} {id:016x} {}ms {}",
            elapsed.as_millis(),
            status(path)
        );
    }
}
pub fn version(path: &str) -> Option<String> {
    use windows_sys::Win32::Storage::FileSystem::*;
    let path: Vec<_> = path.encode_utf16().chain([0]).collect();
    // Read the fixed version resource without starting the executable.
    unsafe {
        let n = GetFileVersionInfoSizeW(path.as_ptr(), std::ptr::null_mut());
        if n == 0 || n > 4 * 1024 * 1024 {
            return None;
        }
        let mut buf = vec![0u8; n as usize];
        if GetFileVersionInfoW(path.as_ptr(), 0, n, buf.as_mut_ptr().cast()) == 0 {
            return None;
        }
        let mut raw = std::ptr::null_mut();
        let mut len = 0;
        if VerQueryValueW(
            buf.as_ptr().cast(),
            windows_sys::core::w!("\\"),
            &mut raw,
            &mut len,
        ) == 0
            || raw.is_null()
            || (len as usize) < std::mem::size_of::<VS_FIXEDFILEINFO>()
        {
            return None;
        }
        let info = raw.cast::<VS_FIXEDFILEINFO>().read_unaligned();
        let (a, b) = (info.dwFileVersionMS, info.dwFileVersionLS);
        Some(format!(
            "{}.{}.{}.{}",
            a >> 16,
            a & 65535,
            b >> 16,
            b & 65535
        ))
    }
}

#[test]
#[ignore = "build debug echo first"]
fn plugin_stress() {
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessHandleCount};
    let handles = || unsafe {
        let mut n = 0;
        assert_ne!(GetProcessHandleCount(GetCurrentProcess(), &mut n), 0);
        n
    };
    let exe = echo_fixture();
    let path = exe.to_str().unwrap();
    let digest = package::fingerprint(&exe).unwrap().digest;
    let before = handles();
    for n in 0..500 {
        let _guard = package::verify(&exe, &digest).unwrap();
        let (input, error) = match n % 50 {
            0 => ("__timeout", Some("插件超时 / Timeout")),
            1 => ("__crash", Some("插件异常退出 / Plugin failed")),
            2 => ("__large", Some("结果超过 64 KiB / Output too large")),
            _ => ("中文：🦀", None),
        };
        let result = run(
            path,
            input,
            Duration::from_millis(if input == "__timeout" { 150 } else { 3000 }),
        );
        assert_eq!(result.as_ref().err().copied(), error, "iteration {n}");
        if let Ok(rows) = result {
            assert!(matches!(&rows[0].2,Action::Text(s) if s==input))
        }
    }
    thread::sleep(Duration::from_millis(200));
    let after = handles();
    println!("500 iterations, handles {before} -> {after}");
    assert!(after <= before + 8);
}

#[cfg(test)]
fn echo_fixture() -> std::path::PathBuf {
    // Cargo may put the test harness under deps/ or build/.../out/.
    let test = std::env::current_exe().unwrap();
    test.ancestors()
        .find(|p| {
            matches!(
                p.file_name().and_then(|s| s.to_str()),
                Some("debug" | "release")
            )
        })
        .expect("expected a debug or release profile directory")
        .join("examples/echo.exe")
}
