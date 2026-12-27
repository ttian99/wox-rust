use super::*;
use std::{
    path::Path,
    sync::{Arc, Mutex},
};

pub(super) fn split(width: i32, dpi: i32) -> i32 {
    (width * 56 / 100).max((300 * dpi / 96).min(width * 62 / 100))
}
impl Panel {
    pub(super) fn file_at(&self, n: usize) -> Option<&str> {
        if self.overlay.is_some() || !self.error.is_empty() {
            return None;
        }
        let index = self.hits.get(n)?.index;
        let app = match self.tools.get(index) {
            Some(Action::Open(a)) => a,
            None => self.rows_data.get(index)?,
            _ => return None,
        };
        (app.source == Source::File && Path::new(&app.id).is_absolute()).then_some(&app.id)
    }
    pub(super) fn preview_path(&self) -> Option<&str> {
        if !self.preview.enabled || self.compact {
            return None;
        }
        self.file_at(self.selected)
    }
}
#[derive(Default)]
pub(super) struct Pane {
    pub enabled: bool,
    state: Arc<Mutex<State>>,
}
#[derive(Default)]
struct State {
    path: Option<String>,
    generation: u64,
    running: bool,
    page: Option<Page>,
}
#[derive(Default)]
struct Page {
    layout: (i32, i32),
    wrapped: Vec<String>,
    offset: usize,
    visible: usize,
    attributes: String,
    summary: String,
    lines: Vec<String>,
    image: Option<Bitmap>,
}
const MAX_IMAGE: u64 = 8 * 1024 * 1024;
struct Bitmap {
    w: i32,
    h: i32,
    pixels: Vec<u8>,
    original: (u32, u32),
}
fn fit(w: i32, h: i32, width: i32, height: i32) -> (i32, i32) {
    let factor = (width as f64 / w as f64)
        .min(height as f64 / h as f64)
        .min(1.);
    (
        ((w as f64 * factor) as i32).max(1),
        ((h as f64 * factor) as i32).max(1),
    )
}
fn valid_size(width: u32, height: u32) -> bool {
    (1..=32768).contains(&width)
        && (1..=32768).contains(&height)
        && u64::from(width) * u64::from(height) <= 16_777_216
}
fn decode(bytes: &[u8], cancel: &impl Fn() -> bool) -> Option<Bitmap> {
    use windows::Win32::{Graphics::Imaging::*, System::Com::*};
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe { CoUninitialize() }
        }
    }
    if bytes.is_empty() || bytes.len() > MAX_IMAGE as usize || cancel() {
        return None;
    }
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok().ok()?;
        let _com = Apartment;
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let stream = factory.CreateStream().ok()?;
        stream.InitializeFromMemory(bytes).ok()?;
        let decoder = factory
            .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)
            .ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        let (mut width, mut height) = (0, 0);
        frame.GetSize(&mut width, &mut height).ok()?;
        if !valid_size(width, height) || cancel() {
            return None;
        }
        let (w, h) = fit(width as i32, height as i32, 512, 384);
        let scaler = factory.CreateBitmapScaler().ok()?;
        scaler
            .Initialize(&frame, w as u32, h as u32, WICBitmapInterpolationModeLinear)
            .ok()?;
        let source = WICConvertBitmapSource(&GUID_WICPixelFormat32bppBGRA, &scaler).ok()?;
        if cancel() {
            return None;
        }
        let mut pixels = vec![0; (w * h * 4) as usize];
        source
            .CopyPixels(std::ptr::null(), w as u32 * 4, &mut pixels)
            .ok()?;
        if cancel() {
            return None;
        }
        Some(Bitmap {
            w,
            h,
            pixels,
            original: (width, height),
        })
    }
}
fn read_prefix(path: &Path, limit: u64) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut data = vec![];
    std::fs::File::open(path)
        .ok()?
        .take(limit)
        .read_to_end(&mut data)
        .ok()?;
    Some(data)
}
fn load(path: &Path, cancel: impl Fn() -> bool) -> Page {
    let mut page = Page {
        summary: "不可预览 / Unavailable".into(),
        ..Default::default()
    };
    // Render the checked-in fixtures without publishing the workstation path.
    #[cfg(test)]
    let fixture = path
        .strip_prefix(r"C:\Projects\WoxRust")
        .ok()
        .filter(|_| std::env::var_os("WOX_RENDER_TEST").is_some())
        .map(|relative| std::env::current_dir().unwrap().join(relative));
    #[cfg(test)]
    let path = fixture.as_deref().unwrap_or(path);
    if cancel() || !crate::worker::local_path(path) || cancel() {
        return page;
    }
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return page;
    };
    page.attributes = properties(&meta);
    if meta.is_dir() {
        if let Some((summary, lines)) = directory(path, &cancel) {
            page.summary = summary;
            page.lines = lines
        }
        return page;
    }
    page.summary = format!("{} B", meta.len());
    let ext = path
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    if meta.is_file()
        && matches!(
            ext.as_str(),
            "txt"
                | "md"
                | "log"
                | "json"
                | "toml"
                | "xml"
                | "yaml"
                | "yml"
                | "ini"
                | "csv"
                | "rs"
                | "js"
                | "ts"
                | "css"
                | "html"
                | "py"
                | "java"
                | "cpp"
                | "c"
                | "h"
                | "go"
                | "ps1"
                | "sql"
                | "sh"
                | "cs"
                | "vue"
        )
    {
        if let Some(bytes) = read_prefix(path, TEXT_LIMIT) {
            page.lines = text_lines(&bytes);
            if meta.len() > TEXT_LIMIT {
                page.summary.push_str(" · 截取 / Partial")
            }
        }
    } else if meta.is_file()
        && matches!(
            ext.as_str(),
            "png" | "jpg" | "jpeg" | "gif" | "bmp" | "webp" | "tif" | "tiff"
        )
    {
        if meta.len() <= MAX_IMAGE
            && let Some(bytes) = read_prefix(path, MAX_IMAGE + 1)
            && !cancel()
        {
            page.image = decode(&bytes, &cancel);
        }
        if let Some(bitmap) = &page.image {
            page.summary
                .push_str(&format!(" · {} × {}", bitmap.original.0, bitmap.original.1));
        } else {
            page.lines.push("过大或无法解码 / Unsupported".into());
        }
    }
    page
}
#[test]
fn wic_thumbnail() {
    let bytes = std::fs::read("docs/images/color-tools.png").unwrap();
    let img = decode(&bytes, &|| false).unwrap();
    assert!(img.w <= 512 && img.h <= 384 && img.pixels.len() <= 786432);
    assert!(decode(&bytes[..12], &|| false).is_none());
    assert!(decode(&bytes, &|| true).is_none());
}
impl Pane {
    #[cfg(test)]
    pub(super) fn ready(&self) -> bool {
        self.state.lock().unwrap().page.is_some()
    }
    pub(super) fn request(&self, h: HWND, id: Option<&str>) {
        let mut state = self.state.lock().unwrap();
        if state.path.as_deref() == id {
            return;
        }
        state.generation = state.generation.wrapping_add(1);
        state.page = None;
        state.path = id.map(str::to_owned);
        if id.is_none() || state.running {
            return;
        }
        state.running = true;
        let shared = self.state.clone();
        let hwnd = h as usize;
        if std::thread::Builder::new()
            .name("preview".into())
            .spawn(move || {
                loop {
                    let (id, gen_id) = {
                        let mut s = shared.lock().unwrap();
                        let Some(path) = s.path.clone() else {
                            s.running = false;
                            return;
                        };
                        (path, s.generation)
                    };
                    let cancel = || shared.lock().unwrap().generation != gen_id;
                    // Coalesce rapid keyboard navigation before opening another file.
                    std::thread::sleep(std::time::Duration::from_millis(65));
                    if cancel() {
                        continue;
                    }
                    let page =
                        crate::worker::guarded(|| load(Path::new(&id), cancel)).unwrap_or_default();
                    let mut s = shared.lock().unwrap();
                    if s.generation != gen_id {
                        continue;
                    }
                    s.page = Some(page);
                    s.running = false;
                    if hwnd != 0 {
                        unsafe {
                            PostMessageW(hwnd as HWND, WM_APP + 23, 0, 0);
                        }
                    }
                    return;
                }
            })
            .is_err()
        {
            state.running = false;
            state.page = Some(Page::default());
        }
    }
    pub(super) fn scroll(&self, down: bool) -> bool {
        let mut state = self.state.lock().unwrap();
        let Some(page) = state.page.as_mut() else {
            return false;
        };
        if page.wrapped.len() <= page.visible {
            return false;
        }
        let step = page.visible.saturating_sub(1).max(1);
        page.offset = if down {
            (page.offset + step).min(page.wrapped.len() - page.visible)
        } else {
            page.offset.saturating_sub(step)
        };
        true
    }
    pub(super) unsafe fn draw(&self, dc: HDC, r: RECT, id: &str, dpi: i32, en: bool) {
        let colors = crate::ui::colors();
        let px = |v: i32| v * dpi / 96;
        SetDCBrushColor(dc, colors.side);
        FillRect(dc, &r, GetStockObject(DC_BRUSH));
        SetDCBrushColor(
            dc,
            if colors.side == colors.bg {
                colors.text
            } else {
                colors.edge
            },
        );
        FillRect(
            dc,
            &RECT {
                right: r.left + px(1).max(1),
                ..r
            },
            GetStockObject(DC_BRUSH),
        );
        let left = r.left + px(12);
        let right = r.right - px(12);
        let mut y = r.top + px(6);
        let row = |y: &mut i32, text: &str, size, color| {
            let bottom = *y + px(size + 7);
            if bottom <= r.bottom {
                line(
                    dc,
                    RECT {
                        left,
                        right,
                        top: *y,
                        bottom,
                    },
                    px(size),
                    color,
                    text,
                    &[],
                );
            }
            *y = bottom;
        };
        row(
            &mut y,
            if en {
                "Preview    F3"
            } else {
                "文件预览    F3"
            },
            14,
            colors.accent,
        );
        let available = right - left;
        let old = SelectObject(dc, draw_font(px(12), false));
        let path = short_path(id, |s| {
            let wide: Vec<_> = s.encode_utf16().collect();
            let mut size = zeroed();
            GetTextExtentPoint32W(dc, wide.as_ptr(), wide.len() as i32, &mut size);
            size.cx <= available
        });
        SelectObject(dc, old);
        let path = if path.len() < id.len() && !path.contains('…') {
            format!("…\\{path}")
        } else {
            path.into_owned()
        };
        row(&mut y, &path, 12, colors.subtitle);
        let mut state = self.state.lock().unwrap();
        let current = state.path.as_deref() == Some(id);
        let Some(page) = state.page.as_mut().filter(|_| current) else {
            row(&mut y, "…", 14, colors.text);
            return;
        };
        row(&mut y, &page.summary, 13, colors.text);
        let attr = page
            .attributes
            .replace("修改 / Modified", if en { "Modified" } else { "修改" });
        row(&mut y, &attr, 12, colors.subtitle);
        if let Some(img) = &page.image
            && y + px(8) < r.bottom
        {
            let (w, h) = fit(img.w, img.h, right - left, r.bottom - y - px(6));
            let mut info: BITMAPINFO = zeroed();
            info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            info.bmiHeader.biWidth = img.w;
            info.bmiHeader.biHeight = -img.h;
            info.bmiHeader.biPlanes = 1;
            info.bmiHeader.biBitCount = 32;
            StretchDIBits(
                dc,
                left + (right - left - w) / 2,
                y,
                w,
                h,
                0,
                0,
                img.w,
                img.h,
                img.pixels.as_ptr().cast(),
                &info,
                DIB_RGB_COLORS,
                SRCCOPY,
            );
        }
        if page.lines.is_empty() {
            return;
        }
        if page.layout != (available, dpi) {
            let old = SelectObject(dc, draw_font(px(13), false));
            page.wrapped.clear();
            for s in &page.lines {
                if s.is_empty() {
                    page.wrapped.push(String::new());
                    continue;
                }
                let wide: Vec<u16> = s.encode_utf16().collect();
                let mut tail = wide.as_slice();
                while !tail.is_empty() {
                    let mut count = 0;
                    let mut size = zeroed();
                    GetTextExtentExPointW(
                        dc,
                        tail.as_ptr(),
                        tail.len() as _,
                        available.max(1),
                        &mut count,
                        null_mut(),
                        &mut size,
                    );
                    let n = utf16_boundary(tail, count.max(0) as usize);
                    let n = if n == 0 {
                        utf16_boundary(tail, 2.min(tail.len())).max(1)
                    } else {
                        n
                    };
                    page.wrapped.push(String::from_utf16_lossy(&tail[..n]));
                    tail = &tail[n..];
                }
            }
            SelectObject(dc, old);
            page.layout = (available, dpi);
        }
        let rows = ((r.bottom - y) / px(20)).max(1) as usize;
        page.visible = if page.wrapped.len() > rows {
            rows.saturating_sub(1).max(1)
        } else {
            rows
        };
        page.offset = page
            .offset
            .min(page.wrapped.len().saturating_sub(page.visible));
        for s in page.wrapped.iter().skip(page.offset).take(page.visible) {
            row(&mut y, s, 13, colors.text)
        }
        if page.wrapped.len() > page.visible {
            row(
                &mut y,
                &format!(
                    "{}–{} / {}    Shift + PgUp / PgDn",
                    page.offset + 1,
                    page.offset + page.visible,
                    page.wrapped.len()
                ),
                12,
                colors.accent,
            );
        }
    }
}

const TEXT_LIMIT: u64 = 16 * 1024;
fn text_lines(bytes: &[u8]) -> Vec<String> {
    let text = if let Some(raw) = bytes.strip_prefix(&[255, 254]) {
        let units: Vec<_> = raw
            .chunks_exact(2)
            .map(|p| u16::from_le_bytes([p[0], p[1]]))
            .collect();
        String::from_utf16_lossy(&units)
    } else {
        String::from_utf8_lossy(bytes.strip_prefix(&[239, 187, 191]).unwrap_or(bytes)).into_owned()
    };
    if text
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\t' | '\r' | '\n'))
    {
        return vec!["二进制 / Binary".into()];
    }
    text.lines()
        .take(48)
        .map(|s| {
            let mut chars = s.chars();
            let mut line = chars
                .by_ref()
                .take(512)
                .collect::<String>()
                .replace('\t', "  ");
            if chars.next().is_some() {
                line.push('…')
            }
            line
        })
        .collect()
}
#[test]
fn text_budget() {
    assert_eq!(text_lines(b"\xff\xfe\x2d\x4e"), ["中"]);
    assert_eq!(text_lines(b"abc\0"), ["二进制 / Binary"]);
    let lines = text_lines(("🦀".repeat(200) + "\n").repeat(100).as_bytes());
    assert_eq!((lines.len(), lines[0].chars().count()), (48, 200));
}

fn directory(path: &Path, cancel: &impl Fn() -> bool) -> Option<(String, Vec<String>)> {
    let mut files = 0;
    let mut dirs = 0;
    let mut partial = false;
    let mut lines = vec![];
    for (i, entry) in path.read_dir().ok()?.take(513).enumerate() {
        if cancel() {
            return None;
        }
        if i == 512 {
            partial = true;
            break;
        }
        let Ok(entry) = entry else {
            partial = true;
            continue;
        };
        let Ok(kind) = entry.file_type() else {
            partial = true;
            continue;
        };
        if kind.is_dir() {
            dirs += 1
        } else if kind.is_file() {
            files += 1
        } else {
            continue;
        }
        if lines.len() < 12 {
            lines.push(
                entry
                    .file_name()
                    .to_string_lossy()
                    .chars()
                    .take(180)
                    .collect(),
            )
        }
    }
    let suffix = if partial { " · 部分 / Partial" } else { "" };
    Some((
        format!("{dirs} 目录 / dirs · {files} 文件 / files{suffix}"),
        lines,
    ))
}
#[test]
fn direct_children() {
    let path = Path::new("src");
    let (summary, lines) = directory(path, &|| false).unwrap();
    assert!(summary.contains("目录") && lines.len() == 12);
    assert!(directory(path, &|| true).is_none());
}

fn properties(m: &std::fs::Metadata) -> String {
    use std::os::windows::fs::MetadataExt;
    use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
    let time = m.last_write_time();
    let ft = FILETIME {
        dwLowDateTime: time as u32,
        dwHighDateTime: (time >> 32) as u32,
    };
    let mut value = String::new();
    unsafe {
        let mut utc = zeroed();
        let mut local = zeroed();
        if FileTimeToSystemTime(&ft, &mut utc) != 0
            && SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut local) != 0
        {
            value = format!(
                "修改 / Modified {}-{:02}-{:02} {:02}:{:02}",
                local.wYear, local.wMonth, local.wDay, local.wHour, local.wMinute
            );
        }
    }
    if m.permissions().readonly() {
        value.push_str(" · 只读 / RO")
    }
    value
}

impl Drop for Pane {
    fn drop(&mut self) {
        self.request(null_mut(), None)
    }
}
#[test]
fn latest_only_and_release() {
    let root = std::env::current_dir().unwrap();
    let png = root.join("docs/images/color-tools.png");
    let code = root.join("src/core.rs");
    let pane = Pane::default();
    let wait = || {
        let start = std::time::Instant::now();
        while pane.state.lock().unwrap().running {
            assert!(start.elapsed().as_secs() < 5);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    };
    for _ in 0..32 {
        pane.request(null_mut(), code.to_str());
        pane.request(null_mut(), png.to_str());
    }
    wait();
    assert!(
        pane.state
            .lock()
            .unwrap()
            .page
            .as_ref()
            .unwrap()
            .image
            .is_some()
    );
    pane.request(null_mut(), code.to_str());
    wait();
    {
        let state = pane.state.lock().unwrap();
        let page = state.page.as_ref().unwrap();
        assert!(page.image.is_none() && !page.lines.is_empty() && !page.attributes.is_empty());
    }
    pane.request(null_mut(), png.to_str());
    pane.request(null_mut(), None);
    wait();
    let state = pane.state.lock().unwrap();
    assert!(state.page.is_none() && state.path.is_none());
}

#[test]
fn malformed_and_large_images() {
    assert!(valid_size(4096, 4096));
    for (w, h) in [
        (0, 1),
        (1, 0),
        (4097, 4096),
        (1, 40000),
        (u32::MAX, u32::MAX),
    ] {
        assert!(!valid_size(w, h))
    }
    for raw in [
        &b""[..],
        b"BM",
        b"\xff\xd8\xff",
        b"GIF89a",
        b"RIFFxxxxWEBP",
        b"\x89PNG\r\n\x1a\n",
    ] {
        assert!(decode(raw, &|| false).is_none())
    }
    assert!(decode(&vec![0; MAX_IMAGE as usize + 1], &|| false).is_none());
    let mut bmp = vec![0; 54 + 2048 * 1024 * 3];
    let len = bmp.len() as u32;
    bmp[..2].copy_from_slice(b"BM");
    for (pos, v) in [
        (2, len),
        (10, 54),
        (14, 40),
        (18, 2048),
        (22, 1024),
        (26, 1 | (24 << 16)),
    ] {
        bmp[pos..pos + 4].copy_from_slice(&v.to_le_bytes())
    }
    let image = decode(&bmp, &|| false).unwrap();
    assert_eq!((image.w, image.h), (512, 256));
    bmp[18..22].copy_from_slice(&65535u32.to_le_bytes());
    assert!(decode(&bmp, &|| false).is_none())
}

#[test]
fn split_across_monitors() {
    for dpi in [96, 120, 144, 168, 192, 216] {
        for width in [480, 640, 800, 1200] {
            let w = width * dpi / 96;
            let n = split(w, dpi);
            assert!(n >= 295 * dpi / 96 && w - n >= 182 * dpi / 96);
        }
    }
}
