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
    Files(u64, Result<Vec<String>, i32>),
    Snapshot(Vec<App>),
    Done(bool),
    Icon(String, Icon),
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
fn load_icon(id: &str) -> Icon {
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
                    Shell::{SHGetImageList, SHIL_EXTRALARGE},
                };
                if let Ok(icon) = SHGetImageList::<IImageList>(SHIL_EXTRALARGE as _)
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
    raw.trim_start().strip_prefix("cd ").map(str::trim)
}
fn folders(raw: &str) -> Result<Vec<String>, i32> {
    use std::path::Path;
    let home = std::env::var("USERPROFILE").unwrap_or_default();
    let path = Path::new(if raw.is_empty() || raw == "~" {
        home.as_str()
    } else {
        raw
    });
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
}
pub struct Worker {
    pub files: mpsc::Sender<(u64, String)>,
    pub rx: Receiver<Event>,
    refresh: SyncSender<()>,
    icons: SyncSender<String>,
    order: std::collections::VecDeque<String>,
    cache: HashMap<String, Option<Icon>>,
}
impl Worker {
    pub fn start(wake: impl Fn() + Send + Clone + 'static) -> Self {
        let (tx, rx) = mpsc::channel();
        let (refresh, requests) = mpsc::sync_channel(1);
        let (icons, jobs) = mpsc::sync_channel::<String>(12);
        let (files, queries) = mpsc::channel::<(u64, String)>();
        let reply = tx.clone();
        let signal = wake.clone();
        std::thread::spawn(move || {
            while let Ok(first) = queries.recv() {
                let (seq, q) = queries.try_iter().last().unwrap_or(first);
                if q.trim().is_empty() {
                    continue;
                }
                let result = if let Some(path) = navigation(&q) {
                    folders(path)
                } else {
                    #[cfg(feature = "everything")]
                    let result = crate::platform::windows::lookup(&q, seq as u32);
                    #[cfg(not(feature = "everything"))]
                    let result = Err(20);
                    let path = std::path::Path::new(q.trim());
                    if path.is_absolute() && path.is_dir() {
                        let mut rows: Vec<String> = result.unwrap_or_default();
                        rows.insert(0, q.trim().to_owned());
                        rows.truncate(30);
                        Ok(rows)
                    } else {
                        result
                    }
                };
                if reply.send(Event::Files(seq, result)).is_err() {
                    break;
                }
                signal();
            }
        });
        let send = tx.clone();
        let notify = wake.clone();
        std::thread::spawn(move || {
            unsafe {
                CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as _);
            }
            for id in jobs {
                let icon = load_icon(&id);
                if send.send(Event::Icon(id, icon)).is_err() {
                    break;
                }
                notify()
            }
            unsafe { CoUninitialize() }
        });
        std::thread::spawn(move || {
            let dir = home();
            let _ = fs::create_dir_all(&dir);
            let file = dir.join("apps.v1");
            let rules = || crate::config::Config::load(&dir).index;
            let header =
                |r: &crate::catalog::Rules| format!("{}\n", serde_json::to_string(r).unwrap());
            if let Some(items) = fs::read_to_string(&file)
                .ok()
                .and_then(|x| decode(x.strip_prefix(&header(&rules()))?))
            {
                let _ = tx.send(Event::Snapshot(items));
                wake()
            }
            loop {
                let current = rules();
                let items = crate::catalog::scan_with(&current)
                    .ok()
                    .filter(|a| !a.is_empty());
                if current != rules() {
                    continue;
                }
                let ok = items.is_some();
                if let Some(items) = items {
                    let tmp = dir.join("apps.tmp");
                    if fs::write(&tmp, header(&current) + &encode(&items)).is_ok() {
                        let _ = fs::rename(tmp, &file);
                    }
                    let _ = tx.send(Event::Snapshot(items));
                }
                let _ = tx.send(Event::Done(ok));
                wake();
                if requests.recv().is_err() {
                    break;
                }
            }
        });
        Self {
            files,
            rx,
            refresh,
            icons,
            order: Default::default(),
            cache: HashMap::new(),
        }
    }
    pub fn rebuild(&self) {
        let _ = self.refresh.try_send(());
    }
    pub fn insert(&mut self, id: String, i: Icon) {
        if self.cache.contains_key(&id) {
            self.cache.insert(id, Some(i));
        }
    }
    pub fn icon(&mut self, id: &str) -> usize {
        if let Some(i) = self.cache.get(id) {
            if let Some(pos) = self.order.iter().position(|x| x == id) {
                let key = self.order.remove(pos).unwrap();
                self.order.push_back(key);
            }
            return i.as_ref().map_or(0, |i| i.0);
        }

        if self.icons.try_send(id.to_owned()).is_ok() {
            if self.cache.len() >= 96 {
                if let Some(old) = self.order.pop_front() {
                    self.cache.remove(&old);
                }
            }
            self.order.push_back(id.to_owned());
            self.cache.insert(id.to_owned(), None);
        }
        0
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
