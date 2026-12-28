use super::*;
fn program(path: &str, args: &[String]) -> Result<std::process::Command> {
    use std::process::{Command, Stdio};
    if !local(path)
        || !Path::new(path)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
        || !Path::new(path).is_file()
        || !args_ok(args)
    {
        return Err("程序路径或参数无效".into());
    }
    let mut cmd = Command::new(path);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    Ok(cmd)
}
#[test]
fn program_arguments() {
    let path = std::env::current_exe().unwrap();
    for arg in ["中文 项目 & x", "a\" b | %x%"] {
        let args = vec!["--list".into(), arg.into()];
        let mut cmd = program(path.to_str().unwrap(), &args).unwrap();
        assert_eq!(cmd.get_args().nth(1).unwrap(), arg);
        assert!(cmd.status().unwrap().success())
    }
    assert!(program("x.cmd", &[]).is_err())
}

fn open_target(target: &str, folder: bool, control: &Control) -> Result<()> {
    use windows_sys::{
        Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
        core::w,
    };
    let invalid = if folder {
        !local(target) || !Path::new(target).is_dir()
    } else {
        !crate::tools::valid(target)
    };
    if invalid {
        return Err("目录不存在或网址无效".into());
    }
    control.check()?;
    let wide: Vec<_> = target.encode_utf16().chain([0]).collect();
    use windows_sys::Win32::System::Com::{
        COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize,
    };
    let rc = unsafe {
        if CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32) < 0 {
            return Err("无法初始化系统打开服务".into());
        }
        let code = ShellExecuteW(
            std::ptr::null_mut(),
            w!("open"),
            wide.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        );
        CoUninitialize();
        code
    };
    if rc as usize <= 32 {
        return Err("系统无法打开目标".into());
    }
    Ok(())
}
#[test]
fn destinations() {
    for (_, s) in Step::templates() {
        assert!(s.valid(), "{s:?}")
    }
    for url in [
        "javascript:void(0)",
        "file:///C:/a",
        "https://name@example.org",
        "https://a/ a",
    ] {
        assert!(open_target(url, false, &Control::new()).is_err())
    }
    assert!(open_target("relative", true, &Control::new()).is_err())
}

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
#[derive(Clone)]
struct Control {
    stop: Arc<AtomicBool>,
    deadline: Instant,
}
impl Control {
    fn new() -> Self {
        Self {
            stop: Arc::default(),
            deadline: Instant::now() + Duration::from_secs(120),
        }
    }
    fn check(&self) -> Result<()> {
        if self.stop.load(Ordering::Acquire) {
            return Err("已取消".into());
        }
        if Instant::now() >= self.deadline {
            return Err("运行超过 120 秒".into());
        }
        Ok(())
    }
    fn wait(&self, ms: u32, condition: Option<(&str, bool)>) -> Result<()> {
        let until = Instant::now() + Duration::from_millis(ms.into());
        loop {
            self.check()?;
            if let Some((path, absent)) = condition
                && Path::new(path)
                    .try_exists()
                    .map_err(|_| "无法检查等待路径")?
                    != absent
            {
                return Ok(());
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return if condition.is_none() {
                    Ok(())
                } else {
                    Err("等待条件超时".into())
                };
            }
            std::thread::sleep(left.min(Duration::from_millis(40)))
        }
    }
}
#[test]
fn conditions() {
    let c = Control::new();
    let existing = std::env::current_exe().unwrap();
    let file = existing.to_str().unwrap();
    c.wait(10, Some((file, false))).unwrap();
    assert!(c.wait(10, Some((file, true))).is_err());
    let start = Instant::now();
    c.wait(15, None).unwrap();
    assert!(start.elapsed() >= Duration::from_millis(15));
    c.stop.store(true, Ordering::Release);
    assert!(c.wait(30000, None).is_err())
}

pub struct Run {
    script_running: bool,
    locks: Arc<Vec<ScriptLock>>,
    control: Control,
    steps: std::vec::IntoIter<Step>,
    total: usize,
    task: Option<std::thread::JoinHandle<Result<()>>>,
}
impl Drop for Run {
    fn drop(&mut self) {
        self.cancel()
    }
}
impl Run {
    pub fn start(plan: Flow, locks: Vec<ScriptLock>) -> Self {
        Self {
            script_running: false,
            locks: Arc::new(locks),
            control: Control::new(),
            total: plan.steps.len(),
            steps: plan.steps.into_iter(),
            task: None,
        }
    }
    pub fn progress(&self) -> String {
        format!("{}/{}", self.total - self.steps.len(), self.total)
    }
    pub fn cancel(&self) {
        self.control.stop.store(true, Ordering::Release)
    }
    pub fn advance(&mut self, copy: impl FnOnce(&str) -> bool) -> Result<bool> {
        // Keep the run slot until a cancelled script has closed its job.
        if self.script_running && self.task.as_ref().is_some_and(|t| !t.is_finished()) {
            return Ok(false);
        }
        self.control.check()?;
        if let Some(task) = &self.task {
            if !task.is_finished() {
                return Ok(false);
            }
            self.task.take().unwrap().join().map_err(|_| "步骤异常")??;
        }
        let Some(step) = self.steps.next() else {
            return Ok(true);
        };
        self.script_running = matches!(step, Step::Script { .. });
        if let Step::Text { text } = step {
            if !copy(&text) {
                return Err("剪贴板被占用".into());
            }
        } else {
            let control = self.control.clone();
            let locks = self.locks.clone();
            self.task = Some(
                std::thread::Builder::new()
                    .name("workflow".into())
                    .spawn(move || {
                        control.check()?;
                        match step {
                            Step::Program { path, args } => {
                                let mut cmd = program(&path, &args)?;
                                control.check()?;
                                cmd.spawn().map_err(|_| "程序启动失败")?;
                                Ok(())
                            }
                            Step::Url { url } => open_target(&url, false, &control),
                            Step::Folder { path } => open_target(&path, true, &control),
                            Step::Delay { ms } => control.wait(ms, None),
                            Step::Wait { path, ms, absent } => {
                                control.wait(ms, Some((&path, absent)))
                            }
                            Step::Script { path, args } => {
                                if !locks.iter().any(|lock| lock.matches(&path, &args)) {
                                    Err("脚本未授权".into())
                                } else {
                                    script(&path, args, &control)
                                }
                            }
                            Step::Text { .. } => unreachable!(),
                        }
                    })
                    .map_err(|_| "无法创建工作线程")?,
            );
        }
        Ok(false)
    }
}
#[test]
fn sequence() {
    let mut flow = sample().flows.remove(0);
    flow.steps = vec![
        Step::Delay { ms: 5 },
        Step::Text {
            text: "first".into(),
        },
        Step::Text {
            text: "second".into(),
        },
    ];
    let mut run = Run::start(flow.clone(), vec![]);
    let mut seen = vec![];
    while !run
        .advance(|s| {
            seen.push(s.to_string());
            true
        })
        .unwrap()
    {
        std::thread::sleep(Duration::from_millis(3))
    }
    assert_eq!(seen, ["first", "second"]);
    assert_eq!(run.progress(), "3/3");
    let mut run = Run::start(flow, vec![]);
    run.advance(|_| true).unwrap();
    run.cancel();
    assert!(run.advance(|_| panic!()).is_err())
}

pub struct ScriptLock {
    file: fs::File,
    path: String,
    args: Vec<String>,
}
impl ScriptLock {
    fn matches(&self, path: &str, args: &[String]) -> bool {
        if self.path != path || self.args != args {
            return false;
        }
        let Ok(now) = fs::File::open(path) else {
            return false;
        };
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::{
            BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
        };
        let identity = |f: &fs::File| unsafe {
            let mut info: BY_HANDLE_FILE_INFORMATION = std::mem::zeroed();
            (GetFileInformationByHandle(f.as_raw_handle(), &mut info) != 0).then_some((
                info.dwVolumeSerialNumber,
                info.nFileIndexHigh,
                info.nFileIndexLow,
            ))
        };
        identity(&self.file).is_some_and(|id| Some(id) == identity(&now))
    }
}
impl Flow {
    pub fn lock_scripts(&self) -> Result<Vec<ScriptLock>> {
        use std::os::windows::fs::OpenOptionsExt;
        let mut files = vec![];
        for s in &self.steps {
            if let Step::Script { path, args } = s {
                use std::os::windows::fs::MetadataExt;
                if !s.valid()
                    || Path::new(path).ancestors().any(|part| {
                        !fs::symlink_metadata(part).is_ok_and(|m| m.file_attributes() & 0x400 == 0)
                    })
                {
                    return Err("脚本必须位于普通本机路径，不支持重解析点".into());
                }
                let file = fs::File::options()
                    .read(true)
                    .share_mode(1)
                    .open(path)
                    .map_err(|_| "无法锁定脚本")?;
                let meta = file.metadata().map_err(|_| "无法读取脚本")?;
                if !meta.is_file() || meta.len() > 1048576 {
                    return Err("脚本必须是 1 MiB 内的本地文件".into());
                }
                files.push(ScriptLock {
                    file,
                    path: path.clone(),
                    args: args.clone(),
                })
            }
        }
        Ok(files)
    }
}
fn script(path: &str, args: Vec<String>, control: &Control) -> Result<()> {
    use std::{
        io::Write,
        os::windows::process::CommandExt,
        process::{Command, Stdio},
    };
    use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
    let mut dir = [0u16; 512];
    let n = unsafe { GetSystemDirectoryW(dir.as_mut_ptr(), 512) } as usize;
    if n == 0 || n >= dir.len() {
        return Err("系统目录不可用".into());
    }
    let system = String::from_utf16(&dir[..n]).map_err(|_| "系统目录不可用")?;
    // Constant bootstrap. The child cannot invoke the file before it joins the kill-on-close job.
    const BOOT: &str = r#"$ErrorActionPreference='Stop'
if ([Console]::ReadLine() -ne 'go') { exit 1 }
$target=$env:WOX_FLOW_SCRIPT
$argv=@((ConvertFrom-Json -InputObject $env:WOX_FLOW_ARGS).values)
Remove-Item Env:WOX_FLOW_SCRIPT,Env:WOX_FLOW_ARGS
& $target @argv
if (-not $?) {exit 1}
if ($LASTEXITCODE) {exit $LASTEXITCODE}"#;
    control.check()?;
    let json =
        serde_json::to_string(&serde_json::json!({"values":args})).map_err(|_| "参数无效")?;
    let mut child = Command::new(Path::new(&system).join(r"WindowsPowerShell\v1.0\powershell.exe"))
        .args(["-NoProfile", "-NonInteractive", "-Command", BOOT])
        .env("WOX_FLOW_SCRIPT", path)
        .env("WOX_FLOW_ARGS", json)
        .creation_flags(0x08000000)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "PowerShell 启动失败")?;
    let result = (|| {
        let _job = crate::plugins::attach(&child).ok_or("脚本进程隔离失败")?;
        control.check()?;
        child
            .stdin
            .take()
            .ok_or("无法启动脚本")?
            .write_all(b"go\r\n")
            .map_err(|_| "脚本输入失败")?;
        let start = Instant::now();
        loop {
            control.check()?;
            if let Some(status) = child.try_wait().map_err(|_| "脚本状态不可用")? {
                return if status.success() {
                    Ok(())
                } else {
                    Err(format!("脚本退出码 {}", status.code().unwrap_or(-1)))
                };
            }
            if start.elapsed() > Duration::from_secs(30) {
                return Err("脚本超过 30 秒".into());
            }
            std::thread::sleep(Duration::from_millis(40))
        }
    })();
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    result
}
#[test]
fn trust() {
    assert!(
        !Step::Program {
            path: r"C:\Windows\System32\cmd.exe".into(),
            args: vec![]
        }
        .valid()
    );
    let mut b = sample();
    b.flows[0].enabled = true;
    b.flows[0].steps = vec![Step::Script {
        path: r"C:\missing.ps1".into(),
        args: vec![],
    }];
    assert!(
        b.plan(
            0,
            "",
            &Config {
                shell: false,
                ..Default::default()
            }
        )
        .is_err()
    );
    let mut run = Run::start(b.flows.remove(0), vec![]);
    run.advance(|_| false).unwrap();
    loop {
        match run.advance(|_| false) {
            Ok(false) => std::thread::sleep(Duration::from_millis(5)),
            r => {
                assert_eq!(r.unwrap_err(), "脚本未授权");
                break;
            }
        }
    }
}
#[test]
#[ignore = "offline controlled PowerShell fixture"]
fn script_fixture() {
    let path = std::env::temp_dir().join(format!("wox-flow-{}.ps1", std::process::id()));
    use std::io::Write;
    fs::File::create_new(&path).unwrap().write_all(b"if ($args.Count -ne 2 -or $args[0] -ne 'a & b' -or $args[1] -ne '$name') {exit 19}\r\nexit 0\r\n").unwrap();
    let mut flow = sample().flows.remove(0);
    flow.steps = vec![Step::Script {
        path: path.to_string_lossy().into_owned(),
        args: vec![],
    }];
    let locks = flow.lock_scripts().unwrap();
    assert!(locks[0].matches(path.to_str().unwrap(), &[]));
    assert!(!locks[0].matches(path.to_str().unwrap(), &["different".into()]));
    assert!(fs::rename(&path, path.with_extension("replaced")).is_err());
    assert!(fs::OpenOptions::new().write(true).open(&path).is_err());
    let result = script(
        path.to_str().unwrap(),
        vec!["a & b".into(), "$name".into()],
        &Control::new(),
    );
    drop(locks);
    fs::remove_file(path).unwrap();
    result.unwrap()
}

#[test]
fn recovery() {
    let mut flow = sample().flows.remove(0);
    flow.steps = vec![
        Step::Text { text: "one".into() },
        Step::Text { text: "two".into() },
    ];
    let mut run = Run::start(flow.clone(), vec![]);
    run.control.deadline = Instant::now();
    assert!(run.advance(|_| panic!()).is_err());
    let mut fail = Run::start(flow.clone(), vec![]);
    assert!(fail.advance(|_| false).is_err());
    drop(fail);
    let mut retry = Run::start(flow, vec![]);
    assert!(!retry.advance(|_| true).unwrap());
    retry.cancel();
    assert!(retry.advance(|_| panic!()).is_err())
}
#[test]
#[ignore = "controlled script timeout and cancellation"]
fn stop_fixture() {
    let path = std::env::temp_dir().join(format!("wox-wait-{}.ps1", std::process::id()));
    use std::io::Write;
    fs::File::create_new(&path)
        .unwrap()
        .write_all(b"Start-Sleep -Seconds 15\r\n")
        .unwrap();
    for cancel in [true, false] {
        let mut flow = sample().flows.remove(0);
        flow.steps = vec![
            Step::Script {
                path: path.to_string_lossy().into_owned(),
                args: vec![],
            },
            Step::Text {
                text: "unreachable".into(),
            },
        ];
        let locks = flow.lock_scripts().unwrap();
        let mut run = Run::start(flow, locks);
        let start = Instant::now();
        run.control.deadline = start + Duration::from_millis(1100);
        run.advance(|_| panic!()).unwrap();
        std::thread::sleep(Duration::from_millis(600));
        if cancel {
            run.cancel()
        }
        loop {
            match run.advance(|_| panic!()) {
                Ok(false) => std::thread::sleep(Duration::from_millis(15)),
                r => {
                    let e = r.unwrap_err();
                    assert!(e.contains(if cancel { "取消" } else { "超过" }));
                    break;
                }
            }
            assert!(start.elapsed() < Duration::from_secs(5));
        }
    }
    fs::remove_file(path).unwrap()
}
