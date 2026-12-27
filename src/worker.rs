use crate::core::{App, Source};
use std::{
    collections::HashMap,
    fs,
    path::PathBuf,
    sync::mpsc::{self, Receiver, SyncSender},
};
use windows_sys::Win32::{
    System::Com::*,
    UI::{Shell::*, WindowsAndMessaging::*},
};
pub fn home() -> PathBuf {
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap()).join("WoxRust")
}
fn encode(items: &[App]) -> String {
    let mut body = String::new();
    for a in items {
        body.push_str(&format!(
            "{:?}\t{}\t{}\t{}\n",
            a.source, a.name, a.id, a.alias
        ))
    }
    format!("M1:{}\n{body}", items.len())
}
fn decode(raw: &str) -> Option<Vec<App>> {
    let mut lines = raw.lines();
    let count = lines.next()?.strip_prefix("M1:")?.parse::<usize>().ok()?;
    let mut items = vec![];
    for line in lines {
        let mut fields = line.split('\t');
        let source = match fields.next()? {
            "Custom" => Source::Custom,
            "Menu" => Source::Menu,
            "Registry" => Source::Registry,
            "Packaged" => Source::Packaged,
            _ => return None,
        };
        let name = fields.next()?.to_owned();
        let id = fields.next()?.to_owned();
        let alias = fields.next()?.to_owned();
        if fields.next().is_some() || id.contains('\0') || name.is_empty() {
            return None;
        }
        items.push(App {
            name,
            id,
            source,
            alias,
        })
    }
    (count > 0 && items.len() == count).then_some(items)
}
pub enum Event {
    Rows(u64, Vec<crate::tools::Row>),
    Files(u64, Result<Vec<String>, i32>),
    Local(u64, Vec<String>),
    Snapshot(Vec<App>),
    Done(bool),
    Icon(String, IconSize, Icon),
}
pub struct Icon(pub usize);
impl Drop for Icon {
    fn drop(&mut self) {
        if self.0 != 0 {
            unsafe {
                DestroyIcon(self.0 as _);
            }
        }
    }
}
#[derive(Default, Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum IconSize {
    #[default]
    Normal,
    Large,
    Jumbo,
}
impl IconSize {
    fn for_pixels(px: i32) -> Self {
        match px {
            ..=32 => Self::Normal,
            33..=48 => Self::Large,
            _ => Self::Jumbo,
        }
    }
}
#[test]
fn icon_scaling() {
    for (px, size) in [
        (32, IconSize::Normal),
        (40, IconSize::Large),
        (48, IconSize::Large),
        (64, IconSize::Jumbo),
    ] {
        assert_eq!(IconSize::for_pixels(px), size);
    }
}
fn load_icon(id: &str, size: IconSize) -> Icon {
    let path: Vec<u16> = id.encode_utf16().chain([0]).collect();
    unsafe {
        let mut info: SHFILEINFOW = std::mem::zeroed();
        let pidl = ILCreateFromPathW(path.as_ptr());
        if !pidl.is_null() {
            let found = SHGetFileInfoW(
                pidl.cast(),
                0,
                &mut info,
                std::mem::size_of_val(&info) as _,
                SHGFI_ICON | SHGFI_PIDL | SHGFI_SYSICONINDEX,
            );
            CoTaskMemFree(pidl.cast());
            if found != 0 {
                use windows::Win32::UI::{
                    Controls::{IImageList, ILD_TRANSPARENT},
                    Shell::{SHGetImageList, SHIL_EXTRALARGE, SHIL_JUMBO},
                };
                if size == IconSize::Normal && !info.hIcon.is_null() {
                    return Icon(info.hIcon as _);
                }
                let list = if size == IconSize::Jumbo {
                    SHIL_JUMBO
                } else {
                    SHIL_EXTRALARGE
                };
                if let Ok(icon) = SHGetImageList::<IImageList>(list as _)
                    .and_then(|list| list.GetIcon(info.iIcon, ILD_TRANSPARENT.0))
                {
                    if !info.hIcon.is_null() {
                        DestroyIcon(info.hIcon);
                    }
                    return Icon(icon.0 as _);
                }
            }
        }
        Icon(info.hIcon as _)
    }
}
pub fn navigation(raw: &str) -> Option<&str> {
    let path = raw.trim_start().strip_prefix("cd ")?.trim();
    Some(
        path.strip_prefix('"')
            .and_then(|p| p.strip_suffix('"'))
            .unwrap_or(path),
    )
}
fn folders(raw: &str) -> Result<Vec<String>, i32> {
    use std::path::Path;
    let home = std::env::var("USERPROFILE").unwrap_or_default();
    let expanded;
    let path = Path::new(
        if let Some(sub) = raw.strip_prefix("~/").or_else(|| raw.strip_prefix("~\\")) {
            expanded = if sub.is_empty() {
                Path::new(&home).to_owned()
            } else {
                Path::new(&home).join(sub)
            };
            expanded.to_str().ok_or(1)?
        } else if raw.is_empty() || raw == "~" {
            home.as_str()
        } else {
            raw
        },
    );
    if !path.is_absolute() {
        return Err(1);
    }
    let (dir, prefix) = if path.is_dir() {
        (path, String::new())
    } else {
        (
            path.parent().ok_or(1)?,
            path.file_name().ok_or(1)?.to_string_lossy().to_lowercase(),
        )
    };
    let mut children = Vec::new();
    for item in fs::read_dir(dir).map_err(|_| 1)?.flatten() {
        if item
            .file_name()
            .to_string_lossy()
            .to_lowercase()
            .starts_with(&prefix)
            && item.file_type().is_ok_and(|t| t.is_dir())
        {
            children.push(item.path().display().to_string());
        }
    }
    children.sort_by_key(|s| s.to_lowercase());
    children.truncate(100);
    if prefix.is_empty() {
        children.insert(0, dir.display().to_string());
    }
    Ok(children)
}
#[test]
fn browse_folders() {
    let root = std::env::current_dir().unwrap();
    let rows = folders(&root.join("sr").display().to_string()).unwrap();
    assert!(rows.contains(&root.join("src").display().to_string()));
    assert!(folders("relative").is_err());
    assert_eq!(navigation(r#"cd "C:\My Files""#), Some(r"C:\My Files"));
    assert_eq!(folders("~/").unwrap(), folders("~").unwrap());
}
// Coalesce explicit requests in the bounded channel. A timeout is a background scan.
fn next_scan(rx: &Receiver<()>, interval: std::time::Duration) -> Option<bool> {
    match rx.recv_timeout(interval) {
        Ok(()) => Some(true),
        Err(mpsc::RecvTimeoutError::Timeout) => Some(false),
        Err(mpsc::RecvTimeoutError::Disconnected) => None,
    }
}
#[test]
fn refresh_modes() {
    let (tx, rx) = mpsc::sync_channel(1);
    let zero = std::time::Duration::ZERO;
    assert_eq!(next_scan(&rx, zero), Some(false));
    tx.try_send(()).unwrap();
    assert_eq!(next_scan(&rx, zero), Some(true));
    drop(tx);
    assert_eq!(next_scan(&rx, zero), None);
}
fn fingerprint(data: &str) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut state = DefaultHasher::new();
    data.hash(&mut state);
    state.finish()
}
pub struct Worker {
    pub plugins: SyncSender<PluginJob>,
    pub files: mpsc::Sender<(u64, String)>,
    pub rx: Receiver<Event>,
    refresh: SyncSender<()>,
    last_scan: std::sync::Arc<std::sync::Mutex<Option<std::time::Instant>>>,
    icons: SyncSender<(String, IconSize)>,
    caches: HashMap<IconSize, IconCache>,
}
// Catch only one request at a time. A failed source must not terminate its queue.
pub fn guarded<T>(job: impl FnOnce() -> T) -> Option<T> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(job)).ok()
}
#[test]
fn failed_request_keeps_queue_alive() {
    let results = std::thread::spawn(|| {
        [0, 1].map(|i| {
            guarded(|| {
                assert_ne!(i, 0);
                i
            })
        })
    })
    .join()
    .unwrap();
    assert_eq!(results, [None, Some(1)]);
}
#[derive(Default)]
struct IconCache {
    order: std::collections::VecDeque<String>,
    icons: HashMap<String, Option<Icon>>,
}
pub type PluginJob = (u64, String, String, u64, String);
impl Worker {
    pub fn start(wake: impl Fn() + Send + Clone + 'static) -> Self {
        Self::start_in(wake, home(), std::time::Duration::from_secs(600))
    }
    fn start_in(
        wake: impl Fn() + Send + Clone + 'static,
        dir: PathBuf,
        interval: std::time::Duration,
    ) -> Self {
        let (tx, rx) = mpsc::channel();
        let log_dir = dir.clone();
        let (plugins, jobs) = mpsc::sync_channel::<PluginJob>(0);
        let output = tx.clone();
        let notify = wake.clone();
        std::thread::spawn(move || {
            for (seq, path, query, epoch, expected) in jobs {
                let started = std::time::Instant::now();
                crate::plugins::report(&path, "运行中 / Running");
                let rows = guarded(|| {
                    let result =
                        crate::plugins::package::verify(std::path::Path::new(&path), &expected)
                            .and_then(|_verified| {
                                crate::plugins::invoke(
                                    &path,
                                    &query,
                                    std::time::Duration::from_secs(3),
                                    epoch,
                                )
                            });
                    crate::plugins::report(
                        &path,
                        result.as_ref().err().copied().unwrap_or("成功 / OK"),
                    );
                    result.unwrap_or_else(|e| {
                        vec![(e.into(), path.clone(), crate::core::Action::Ignore)]
                    })
                })
                .unwrap_or_else(|| {
                    crate::plugins::report(&path, "插件异常 / Plugin failed");
                    vec![(
                        "插件异常 / Plugin failed".into(),
                        String::new(),
                        crate::core::Action::Ignore,
                    )]
                });
                crate::plugins::log(&log_dir, &path, started.elapsed());
                if epoch != crate::plugins::generation() {
                    continue;
                }
                if output.send(Event::Rows(seq, rows)).is_err() {
                    break;
                }
                notify()
            }
        });
        let (refresh, requests) = mpsc::sync_channel(1);
        let last_scan = std::sync::Arc::new(std::sync::Mutex::new(None));
        let finished = last_scan.clone();
        let (icons, jobs) = mpsc::sync_channel::<(String, IconSize)>(12);
        let (files, queries) = mpsc::channel::<(u64, String)>();
        let reply = tx.clone();
        let signal = wake.clone();
        std::thread::spawn(move || {
            let mut library = crate::bookmarks::Library::default();
            #[cfg(feature = "everything")]
            let mut sdk = None;
            #[allow(unused_mut)]
            let mut next = None;
            while let Some(first) = next.take().or_else(|| queries.recv().ok()) {
                let (seq, q) = queries.try_iter().last().unwrap_or(first);
                if q.trim().is_empty() {
                    continue;
                }
                let event = guarded(|| {
                    if let Some(term) = crate::core::arguments(q.trim(), ":dir") {
                        let rows =
                            crate::tools::directories(&crate::config::Config::load(&home()), term);
                        return Event::Rows(seq, rows);
                    }
                    if let Some(term) = crate::core::arguments(q.trim(), ":bm") {
                        let rows = library.search(home().parent().unwrap(), term);
                        return Event::Rows(seq, rows);
                    }
                    let result = if let Some(path) = navigation(&q) {
                        folders(path)
                    } else {
                        #[cfg(feature = "everything")]
                        let result = {
                            #[cfg(test)]
                            lookup_trace::mark(seq, "dequeued");
                            if sdk.is_none() {
                                sdk = crate::platform::windows::warm_sdk();
                            }
                            #[cfg(test)]
                            lookup_trace::mark(seq, "sdk_loaded");
                            let result = sdk.as_ref().ok_or(20).and_then(|library| {
                                library.search(
                                    &q,
                                    seq as u32,
                                    std::time::Duration::from_millis(900),
                                    || {
                                        next = queries.try_recv().ok();
                                        next.is_some()
                                    },
                                )
                            });
                            #[cfg(test)]
                            lookup_trace::mark(seq, "sdk_done");
                            if result.is_err() && result != Err(28) {
                                sdk = None;
                            }
                            result
                        };
                        #[cfg(not(feature = "everything"))]
                        let result = Err(20);
                        let path = std::path::Path::new(q.trim());
                        if !crate::filters::explicit(&q) && path.is_absolute() && path.is_dir() {
                            let mut rows: Vec<String> = result.unwrap_or_default();
                            rows.insert(0, q.trim().to_owned());
                            rows.truncate(30);
                            Ok(rows)
                        } else {
                            result
                        }
                    };
                    if matches!(result, Err(20..=22 | 25))
                        && let Some(items) = limited_files(&q)
                    {
                        return Event::Local(seq, items);
                    }
                    Event::Files(seq, result)
                })
                .unwrap_or_else(|| {
                    library = Default::default();
                    if [":bm", ":dir"]
                        .iter()
                        .any(|k| crate::core::arguments(q.trim(), k).is_some())
                    {
                        Event::Rows(
                            seq,
                            vec![(
                                "查询失败 / Search failed".into(),
                                String::new(),
                                crate::core::Action::Ignore,
                            )],
                        )
                    } else {
                        Event::Files(seq, Err(26))
                    }
                });
                if next.is_some() {
                    continue;
                }
                if reply.send(event).is_err() {
                    break;
                }
                signal();
            }
        });
        let send = tx.clone();
        let notify = wake.clone();
        std::thread::spawn(move || {
            let initialized =
                unsafe { CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as _) >= 0 };
            for (id, size) in jobs {
                let icon = guarded(|| load_icon(&id, size)).unwrap_or(Icon(0));
                if send
                    .send(Event::Icon(id.to_lowercase(), size, icon))
                    .is_err()
                {
                    break;
                }
                notify()
            }
            if initialized {
                unsafe { CoUninitialize() }
            }
        });
        std::thread::spawn(move || {
            let _ = fs::create_dir_all(&dir);
            let file = dir.join("apps.v1");
            let rules = || crate::config::Config::load(&dir).index;
            let header =
                |r: &crate::catalog::Rules| format!("{}\n", serde_json::to_string(r).unwrap());
            let mut previous = None;
            if let Some(raw) = (!crate::recovery::rebuild())
                .then(|| fs::read_to_string(&file).ok())
                .flatten()
            {
                if let Some(items) = raw.strip_prefix(&header(&rules())).and_then(decode) {
                    previous = Some(fingerprint(&raw));
                    let _ = tx.send(Event::Snapshot(items));
                    wake();
                }
            }
            let mut manual = true;
            loop {
                *finished.lock().unwrap() = None;
                let current = rules();
                let items = guarded(|| crate::catalog::scan_with(&current))
                    .and_then(Result::ok)
                    .filter(|a| !a.is_empty());
                if current != rules() {
                    continue;
                }
                let ok = items.is_some();
                let mut changed = false;
                if let Some(items) = items {
                    let data = header(&current) + &encode(&items);
                    let signature = Some(fingerprint(&data));
                    if previous != signature {
                        previous = signature;
                        let tmp = dir.join("apps.tmp");
                        if fs::write(&tmp, data).is_ok() {
                            let _ = fs::rename(tmp, &file);
                        }
                        if tx.send(Event::Snapshot(items)).is_err() {
                            break;
                        }
                        changed = true;
                    }
                }
                if manual || changed {
                    if tx.send(Event::Done(ok)).is_err() {
                        break;
                    }
                    wake();
                }
                *finished.lock().unwrap() = Some(std::time::Instant::now());
                let Some(trigger) = next_scan(&requests, interval) else {
                    break;
                };
                manual = trigger;
            }
        });
        Self {
            plugins,
            files,
            rx,
            refresh,
            last_scan,
            icons,
            caches: HashMap::new(),
        }
    }
    pub fn refresh_if_stale(&self) {
        // Never block the foreground thread on the indexer.
        if let Ok(mut last) = self.last_scan.try_lock()
            && last.is_some_and(|t| t.elapsed() >= std::time::Duration::from_secs(180))
        {
            *last = None;
            self.rebuild();
        }
    }
    pub fn rebuild(&self) {
        let _ = self.refresh.try_send(());
    }
    pub fn insert(&mut self, id: String, size: IconSize, i: Icon) {
        if let Some(slot) = self
            .caches
            .get_mut(&size)
            .and_then(|cache| cache.icons.get_mut(&id))
        {
            *slot = Some(i);
        }
    }
    // Borrow the closest ready size while the worker fetches the requested one.
    fn fallback(&self, id: &str, size: IconSize) -> usize {
        use IconSize::*;
        let alternatives = match size {
            Normal => [Large, Jumbo],
            Large => [Normal, Jumbo],
            Jumbo => [Large, Normal],
        };
        alternatives
            .into_iter()
            .find_map(|other| {
                let icon = self.caches.get(&other)?.icons.get(id)?.as_ref()?.0;
                (icon != 0).then_some(icon)
            })
            .unwrap_or_default()
    }
    pub fn icon(&mut self, id: &str, px: i32) -> usize {
        // Windows paths are case insensitive. Keep a single pending request per size.
        let key = id.to_lowercase();
        let original = id;
        let id = key.as_str();
        let size = IconSize::for_pixels(px);
        let cache = self.caches.entry(size).or_default();
        if let Some(i) = cache.icons.get(id) {
            if let Some(pos) = cache.order.iter().position(|x| x == id) {
                let key = cache.order.remove(pos).unwrap();
                cache.order.push_back(key);
            }
            let ready = i.as_ref().map_or(0, |i| i.0);
            return if ready != 0 {
                ready
            } else {
                self.fallback(id, size)
            };
        }

        if !id.is_empty() && self.icons.try_send((original.to_owned(), size)).is_ok() {
            if cache.icons.len() >= if size == IconSize::Jumbo { 24 } else { 64 } {
                if let Some(old) = cache.order.pop_front() {
                    cache.icons.remove(&old);
                }
            }
            cache.order.push_back(id.to_owned());
            cache.icons.insert(id.to_owned(), None);
        }
        self.fallback(id, size)
    }
}
#[test]
fn cache_validation() {
    let a = [App {
        name: "微信".into(),
        id: "x".into(),
        alias: String::new(),
        source: Source::Menu,
    }];
    let s = encode(&a);
    assert_eq!(decode(&s).unwrap(), a);
    assert!(decode("M1:3\n").is_none());
    assert!(decode("broken").is_none())
}
#[test]
#[ignore = "scans installed software in an isolated profile"]
fn automatic_changes() {
    use std::time::Duration;
    let dir = std::env::temp_dir().join(format!(
        "wox-watch-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let mut cfg = crate::config::Config::default();
    cfg.index.folders.push(dir.display().to_string());
    cfg.save(&dir).unwrap();
    let item = dir.join("WatchFixture.exe");
    let worker = Worker::start_in(|| {}, dir.clone(), Duration::from_millis(200));
    let wait = |expected: bool| {
        let start = std::time::Instant::now();
        while start.elapsed() < Duration::from_secs(15) {
            if let Event::Snapshot(items) = worker.rx.recv_timeout(Duration::from_secs(10)).unwrap()
            {
                if items.iter().any(|a| std::path::Path::new(&a.id) == item) == expected {
                    return;
                }
            }
        }
        panic!("index did not converge")
    };
    wait(false);
    fs::write(&item, []).unwrap();
    wait(true);
    fs::remove_file(item.clone()).unwrap();
    wait(false);
    drop(worker);
    for name in ["settings.json", "apps.v1"] {
        fs::remove_file(dir.join(name)).unwrap();
    }
    fs::remove_dir(dir).unwrap();
}

#[test]
fn stale_activation_coalesces() {
    let (icons, loads) = mpsc::sync_channel(100);
    let (refresh, requests) = mpsc::sync_channel(1);
    let mut worker = Worker {
        plugins: mpsc::sync_channel(0).0,
        files: mpsc::channel().0,
        rx: mpsc::channel().1,
        refresh,
        last_scan: std::sync::Arc::new(std::sync::Mutex::new(Some(std::time::Instant::now()))),
        icons,
        caches: HashMap::new(),
    };
    worker.icon("Demo", 32);
    worker.icon("demo", 32);
    assert_eq!(loads.try_iter().count(), 1);
    let icon =
        unsafe { windows_sys::Win32::UI::WindowsAndMessaging::CopyIcon(crate::ui::app_icon(32)) };
    assert!(!icon.is_null());
    worker.insert("demo".into(), IconSize::Normal, Icon(icon as usize));
    assert_eq!(worker.icon("DEMO", 64), icon as usize);
    for i in 0..70 {
        worker.icon(&i.to_string(), 64);
    }
    assert_eq!(worker.caches[&IconSize::Jumbo].icons.len(), 24);
    worker.refresh_if_stale();
    assert!(requests.try_recv().is_err());
    *worker.last_scan.lock().unwrap() =
        Some(std::time::Instant::now() - std::time::Duration::from_secs(181));
    worker.refresh_if_stale();
    assert!(requests.try_recv().is_ok());
    worker.refresh_if_stale();
    assert!(requests.try_recv().is_err());
}

pub(crate) fn local_path(path: &std::path::Path) -> bool {
    use std::{
        os::windows::fs::MetadataExt,
        path::{Component, Prefix},
    };
    use windows_sys::Win32::Storage::FileSystem::*;
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return false;
    };
    let Prefix::Disk(letter) = prefix.kind() else {
        return false;
    };
    let drive = [letter as u16, 58, 92, 0];
    path.is_absolute()
        && path.components().count() <= 128
        && !path.components().any(|c| matches!(c, Component::ParentDir))
        && unsafe { GetDriveTypeW(drive.as_ptr()) } == 3
        && path
            .ancestors()
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .all(|a| {
                std::fs::symlink_metadata(a).is_ok_and(|m| {
                    m.file_attributes() & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_OFFLINE)
                        == 0
                })
            })
}

// Never guess a root or broaden unsupported Everything expressions.
fn limited_files(raw: &str) -> Option<Vec<String>> {
    use std::{
        collections::VecDeque,
        os::windows::fs::MetadataExt,
        time::{Duration, Instant},
    };
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_REPARSE_POINT,
    };
    let term = crate::filters::request(raw)?;
    let mut root = None;
    let mut max_depth = 2;
    let mut terms = Vec::new();
    let mut suffixes = Vec::new();
    let mut dirs = false;
    for word in crate::filters::words(term).ok()? {
        let lower = word.to_lowercase();
        match lower.split_once(':') {
            Some((key @ ("in" | "parent"), _)) if root.is_none() => {
                let path = PathBuf::from(word.split_once(':')?.1.trim_matches('"'));
                if path.parent().is_none()
                    || !local_path(&path)
                    || !path.is_dir()
                    || path.canonicalize().ok()?.parent().is_none()
                {
                    return None;
                }
                root = Some(path);
                if key == "parent" {
                    max_depth = 0
                }
            }
            Some(("type", "folder")) => dirs = true,
            Some(("type", "file")) => dirs = false,
            Some(("type" | "ext", _)) => {
                let filter = crate::filters::compile(word).ok()?;
                suffixes.push(filter.strip_prefix("file: ext:")?.to_owned());
            }
            None if !word.contains(['*', '?', '|', '!', '<', '>']) => {
                terms.push(lower.trim_matches('"').to_owned())
            }
            _ => return None,
        }
    }
    let mut queue = VecDeque::from([(root?, 0)]);
    let mut rows = Vec::new();
    let mut remaining = 512;
    let start = Instant::now();
    while let Some((dir, depth)) = queue.pop_front() {
        if remaining == 0 || start.elapsed() > Duration::from_millis(120) {
            break;
        }
        if !local_path(&dir) {
            continue;
        }
        let Ok(items) = dir.read_dir() else { continue };
        for entry in items {
            if remaining == 0 || start.elapsed() > Duration::from_millis(120) {
                return Some(rows);
            }
            remaining -= 1;
            let Ok(entry) = entry else { continue };
            let Ok(meta) = entry.metadata() else { continue };
            if meta.file_attributes() & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_OFFLINE) != 0
            {
                continue;
            }
            let path = entry.path();
            if meta.is_dir() && depth < max_depth {
                queue.push_back((path.clone(), depth + 1))
            }
            if dirs != meta.is_dir() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_lowercase();
            let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("");
            if terms.iter().all(|s| name.contains(s))
                && suffixes
                    .iter()
                    .all(|list| list.split(';').any(|e| ext.eq_ignore_ascii_case(e)))
            {
                rows.push(path.display().to_string());
                if rows.len() == 30 {
                    return Some(rows);
                }
            }
        }
    }
    Some(rows)
}
#[test]
fn offline_scope() {
    for q in [
        r#":file in:"C:\""#,
        r":file in:\\server\share",
        ":file name",
        ":es file:",
        ":file in:relative",
    ] {
        assert!(limited_files(q).is_none())
    }
    let root = std::env::current_dir()
        .unwrap()
        .join("target")
        .join(format!("p23 scope {}", std::process::id()));
    std::fs::create_dir_all(root.join("one/two/three")).unwrap();
    for sub in ["", "one", "one/two", "one/two/three"] {
        std::fs::write(root.join(sub).join("demo.rs"), "abc").unwrap();
    }
    let q = format!(r#":file demo in:"{}" type:code"#, root.display());
    assert_eq!(limited_files(&q).unwrap().len(), 3);
    assert_eq!(
        limited_files(&q.replace("in:", "parent:")).unwrap().len(),
        1
    );
    assert!(limited_files(&format!("{q} modified:today")).is_none());
    std::fs::remove_dir_all(root).unwrap();
}

#[cfg(test)]
pub(crate) mod lookup_trace {
    use std::{sync::Mutex, time::Instant};
    struct Trace {
        start: Instant,
        seq: u64,
        marks: Vec<(&'static str, u128)>,
    }
    static TRACE: Mutex<Option<Trace>> = Mutex::new(None);
    pub fn start(seq: u64) {
        if std::env::var_os("WOX_MEASURE").is_some() {
            *TRACE.lock().unwrap() = Some(Trace {
                seq,
                start: Instant::now(),
                marks: vec![],
            });
        }
    }
    pub fn mark(seq: u64, stage: &'static str) {
        if let Some(trace) = TRACE.lock().unwrap().as_mut().filter(|t| t.seq == seq) {
            trace.marks.push((stage, trace.start.elapsed().as_micros()));
        }
    }
    pub fn report() {
        if let Some(t) = TRACE.lock().unwrap().take() {
            println!("file_trace_us seq={} {:?}", t.seq, t.marks)
        }
    }
}
