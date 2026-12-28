use super::*;
use crate::panel::{self, bench};
use std::{
    io::Write,
    time::{Duration, Instant},
};
#[link(name = "user32")]
unsafe extern "system" {
    fn GetGuiResources(proc: HANDLE, kind: u32) -> u32;
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetProcessHandleCount(proc: HANDLE, count: *mut u32) -> i32;
}
unsafe fn pump(h: HWND) {
    let mut msg = zeroed();
    // Match the production message loop. A launcher-only filter leaves
    // thread and auxiliary IME messages queued across thousands of cycles.
    while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    UpdateWindow(h);
}
unsafe fn wait(h: HWND, loading: bool) {
    let start = Instant::now();
    loop {
        pump(h);
        let (busy, pending, _) = bench::status();
        if !(if loading { busy } else { pending }) {
            return;
        }
        assert!(start.elapsed() < Duration::from_secs(10), "timeout");
        std::thread::sleep(Duration::from_millis(1));
    }
}
#[test]
#[ignore = "requires isolated desktop test profile and SDK"]
fn stability() {
    unsafe {
        // Optional comparison for this isolated test thread only. Never change
        // keyboard layout, global IME settings or the production launcher.
        if std::env::var_os("WOX_TEST_NO_IME").is_some() {
            assert_ne!(
                ImmDisableIME(windows_sys::Win32::System::Threading::GetCurrentThreadId()),
                0
            );
            println!("IME disabled on benchmark thread only");
        }
        let path = std::env::var("WOX_MEASURE").expect("run scripts/measure.ps1");
        let mut out = std::fs::File::create(path).unwrap();
        writeln!(
            out,
            "iteration,wake_us,app_us,file_us,handles,gdi,user,private_bytes,show_us,focus_us,paint_us"
        )
        .unwrap();
        let mut seen = std::collections::HashSet::new();
        let boot = Instant::now();
        let (h, e) = create_window();
        SetWindowPos(h, null_mut(), -30000, -30000, 800, 118, SWP_NOACTIVATE);
        panel::init(h);
        let init = boot.elapsed();
        wait(h, true);
        println!("window+init={init:?}, index ready={:?}", boot.elapsed());
        bench::fixture();
        let process = windows_sys::Win32::System::Threading::GetCurrentProcess();
        let cycles = std::env::var("WOX_CYCLES").map_or(1000, |n| n.parse::<usize>().unwrap());
        assert!((1000..=50000).contains(&cycles));
        for n in 0..=cycles {
            let query: Vec<_> = format!("Sample App {}", n % 5000)
                .encode_utf16()
                .chain([0])
                .collect();
            let t = Instant::now();
            ShowWindow(h, SW_SHOW);
            let show = t.elapsed().as_micros();
            focus_input(h, e);
            let focused = t.elapsed().as_micros();
            pump(h);
            let wake = t.elapsed().as_micros();
            let focus = focused - show;
            let paint = wake - focused;
            if IsWindowVisible(h) == 0 || GetFocus() != e {
                let visible = IsWindowVisible(h) != 0;
                let foreground = GetForegroundWindow();
                let active = foreground == h;
                let mut class = [0u16; 128];
                let nclass = GetClassNameW(foreground, class.as_mut_ptr(), class.len() as i32);
                let role = String::from_utf16_lossy(&class[..nclass as usize]);
                let parent_focus = GetFocus() == h;
                let composing = IME.get();
                DestroyWindow(h);
                panel::shutdown();
                panic!(
                    "cycle={n} visible={visible} foreground={active} parent_focus={parent_focus} composing={composing} class={role}"
                );
            }
            let t = Instant::now();
            SetWindowTextW(e, query.as_ptr());
            pump(h);
            let app = t.elapsed().as_micros();
            if n % 10 == 0 {
                std::thread::sleep(Duration::from_millis(3));
            }
            bench::stale();
            let mut file = String::new();
            if n % 10 == 0 {
                bench::enable(true);
                let t = Instant::now();
                SetWindowTextW(e, w!("ext:pdf"));
                wait(h, false);
                let elapsed = t.elapsed().as_micros();
                file = elapsed.to_string();
                if n == 0 || elapsed > 80000 || bench::status().2 == 0 {
                    crate::worker::lookup_trace::report()
                }
                if bench::status().2 == 0 {
                    let error = bench::file_error();
                    // Release the test window and writer before unwinding the UI thread.
                    DestroyWindow(h);
                    panel::shutdown();
                    panic!("no files at cycle={n}, file_us={file}, lookup_error={error:?}");
                }
                bench::enable(false);
            }
            SetWindowTextW(e, w!(""));
            ShowWindow(h, SW_HIDE);
            pump(h);
            assert_eq!(IsWindowVisible(h), 0);
            let mut handles = 0;
            GetProcessHandleCount(process, &mut handles);
            use windows_sys::Win32::System::ProcessStatus::*;
            let mut memory: PROCESS_MEMORY_COUNTERS_EX = zeroed();
            memory.cb = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as _;
            assert_ne!(
                K32GetProcessMemoryInfo(
                    process,
                    (&mut memory as *mut PROCESS_MEMORY_COUNTERS_EX).cast(),
                    memory.cb
                ),
                0
            );
            if n % 250 == 0 || n == 1 {
                let mut modules = [null_mut(); 1024];
                let mut bytes = 0;
                if K32EnumProcessModules(
                    process,
                    modules.as_mut_ptr(),
                    size_of_val(&modules) as _,
                    &mut bytes,
                ) != 0
                {
                    let root = std::env::var("SystemRoot")
                        .unwrap_or_default()
                        .to_lowercase();
                    for &module in modules.iter().take(bytes as usize / size_of::<HANDLE>()) {
                        let mut path = [0u16; 1024];
                        let len = K32GetModuleFileNameExW(
                            process,
                            module,
                            path.as_mut_ptr(),
                            path.len() as _,
                        ) as usize;
                        let path = String::from_utf16_lossy(&path[..len]);
                        if !path.to_lowercase().starts_with(&root) && seen.insert(module as usize) {
                            println!(
                                "cycle={n} private={} module={}",
                                memory.PrivateUsage,
                                path.rsplit('\\').next().unwrap_or("")
                            );
                        }
                    }
                }
            }
            writeln!(
                out,
                "{n},{wake},{app},{file},{handles},{},{},{},{show},{focus},{paint}",
                GetGuiResources(process, 0),
                GetGuiResources(process, 1),
                memory.PrivateUsage
            )
            .unwrap();
        }
        bench::enable(true);
        // Force a timeout after an accepted request. The next normal lookup must recover.
        #[cfg(feature = "everything")]
        assert_eq!(
            crate::platform::windows::lookup_with_timeout("notepad.exe", u32::MAX, Duration::ZERO),
            Err(25)
        );
        let name = format!("wox-filter-{}", std::process::id());
        let sample = crate::worker::home().join(format!("{name}.txt"));
        std::fs::write(&sample, [b'x'; 4096]).unwrap();
        let query: Vec<_> = format!(":file {name} type:txt size:>1kb modified:today")
            .encode_utf16()
            .chain([0])
            .collect();
        for _ in 0..12 {
            std::thread::sleep(Duration::from_millis(200));
            SetWindowTextW(e, query.as_ptr());
            wait(h, false);
            if bench::first_path().is_some() {
                break;
            }
        }
        assert!(
            bench::first_path()
                .is_some_and(|s| s.eq_ignore_ascii_case(&sample.display().to_string())),
            "Everything did not return the indexed fixture"
        );
        let child = crate::worker::home().join("P14 test folder");
        std::fs::create_dir_all(&child).unwrap();
        let larger = child.join(format!("{name}-large.txt"));
        std::fs::write(&larger, [b'x'; 8192]).unwrap();
        for (q, expected) in [
            (
                format!(
                    r#":file {name} in:"{}" sort:-size"#,
                    crate::worker::home().display()
                ),
                &larger,
            ),
            (
                format!(
                    r#":file {name} parent:"{}" min:2kb max:5kb created:today sort:name"#,
                    crate::worker::home().display()
                ),
                &sample,
            ),
            (format!(r#":es "{name}-large" ext:txt"#), &larger),
        ] {
            let wide: Vec<_> = q.encode_utf16().chain([0]).collect();
            let matches = || {
                bench::first_path()
                    .is_some_and(|s| s.eq_ignore_ascii_case(&expected.display().to_string()))
            };
            for _ in 0..12 {
                std::thread::sleep(Duration::from_millis(200));
                SetWindowTextW(e, wide.as_ptr());
                wait(h, false);
                if matches() {
                    break;
                }
            }
            assert!(
                matches(),
                "unexpected result for {q}: {:?}",
                bench::first_path()
            );
        }
        std::fs::remove_file(larger).unwrap();
        std::fs::remove_dir(child).unwrap();
        std::fs::remove_file(sample).unwrap();
        println!("combined filters OK");
        assert!(bench::font_count() <= 12);
        DestroyWindow(h);
        assert_eq!(bench::font_count(), 0);
        panel::shutdown();
    }
}

// Render only test-owned windows. Optional BMPs help review layout without a live profile.
pub(crate) unsafe fn snapshot(h: HWND, name: &str) {
    let mut rect = zeroed();
    GetWindowRect(h, &mut rect);
    let (w, height) = (rect.right - rect.left, rect.bottom - rect.top);
    assert!(w > 0 && height > 0);
    let capture = std::env::var_os("WOX_RENDER_TEST").is_some();
    if capture {
        SetWindowPos(
            h,
            null_mut(),
            -30000,
            -30000,
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        UpdateWindow(h);
    }
    let mut info: BITMAPINFO = zeroed();
    info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as _;
    info.bmiHeader.biWidth = w;
    info.bmiHeader.biHeight = height;
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    let dc = CreateCompatibleDC(null_mut());
    let mut bits = null_mut();
    let bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    assert!(!bmp.is_null());
    let old = SelectObject(dc, bmp);
    SendMessageW(
        h,
        WM_PRINT,
        dc as _,
        (PRF_NONCLIENT | PRF_CLIENT | PRF_CHILDREN | PRF_ERASEBKGND) as _,
    );
    GdiFlush();
    if matches!(name, "commands" | "commands-light") || name.starts_with("wox-theme-") {
        let theme = colors();
        let d = GetDpiForWindow(h) as i32;
        // Sample solid areas away from text and the input control.
        if !theme.blur {
            assert_eq!(GetPixel(dc, 3 * d / 96, 44 * d / 96), theme.bg);
        }
        assert_eq!(GetPixel(dc, w / 2, 80 * d / 96), theme.selection);
        assert_eq!(GetPixel(dc, 11 * d / 96, 84 * d / 96), theme.highlight);
    }
    let data = std::slice::from_raw_parts(bits.cast::<u8>(), (w * height * 4) as usize);
    assert!(data.chunks_exact(4).any(|p| p[..3] != data[..3]));
    if capture {
        let mut bytes = vec![66, 77];
        for v in [
            54 + data.len() as u32,
            0,
            54,
            40,
            w as u32,
            height as u32,
            0x00200001,
            0,
            0,
            0,
            0,
            0,
            0,
        ] {
            bytes.extend(v.to_le_bytes())
        }
        bytes.extend(data);
        std::fs::write(format!("target/{name}.bmp"), bytes).unwrap();
    }
    SelectObject(dc, old);
    DeleteObject(bmp);
    DeleteDC(dc);
}

#[test]
fn launcher_render() {
    unsafe {
        let (h, edit) = create_window();
        SetWindowPos(h, null_mut(), 0, 0, 800, 146, SWP_NOACTIVATE | SWP_NOZORDER);
        SetWindowTextW(edit, w!(":sys"));
        assert_eq!(bench::status().2, 8);
        bench::opacity(80);
        update_theme(h);
        SendMessageW(h, WM_SIZE, 0, 0);
        assert_ne!(GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_LAYERED, 0);
        assert_ne!(GetWindowRgnBox(h, &mut zeroed()), 0);
        assert!(!colors().blur);
        bench::opacity(100);
        update_theme(h);
        SendMessageW(h, WM_SIZE, 0, 0);
        assert_eq!(GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_LAYERED, 0);
        SendMessageW(
            h,
            WM_MOUSEMOVE,
            0,
            ((135 * GetDpiForWindow(h) as isize / 96) << 16) + 30,
        );
        assert_eq!(bench::cursor(), (0, Some(1)));
        SendMessageW(h, WM_MOUSEWHEEL, ((-120i16 as u16) as usize) << 16, 0);
        assert_eq!(bench::cursor().1, None);
        snapshot(h, "launcher");
        SetWindowTextW(edit, w!(":"));
        COLORS.set(DARK);
        snapshot(h, "commands");
        COLORS.set(LIGHT);
        snapshot(h, "commands-light");
        SetWindowTextW(edit, w!("： 转换"));
        // Four conversion tools plus the base conversion title in Math.
        assert_eq!(bench::status().2, 5);
        snapshot(h, "tool-filter");
        bench::enable(true);
        SetWindowTextW(edit, w!(":file"));
        assert_eq!(bench::status().2, 7);
        snapshot(h, "file-help");
        SetWindowTextW(edit, w!(":color #2374cf"));
        assert_eq!(bench::status().2, 3);
        snapshot(h, "p16-color");
        SetWindowTextW(edit, w!(":"));
        for (i, name) in crate::themes::NAMES.iter().enumerate() {
            COLORS.set(palette(crate::themes::FIRST + i as u8));
            snapshot(h, &format!("wox-theme-{name}"));
        }
        COLORS.set(DARK);
        let expected = bench::status();
        assert_eq!(
            expected.2,
            crate::tools::route(":", &Default::default()).len()
        );
        SetWindowTextW(edit, w!("：set 蓝牙"));
        SendMessageW(edit, WM_IME_STARTCOMPOSITION, 0, 0);
        assert!(composing(edit));
        SetWindowTextW(edit, w!("："));
        assert_eq!(bench::status().2, 1);
        SendMessageW(edit, WM_IME_ENDCOMPOSITION, 0, 0);
        assert_eq!(bench::status(), expected);
        for sample in [
            "：ｔｅｘｔ　b64　你好：📁",
            "：ｃａｌｃ　1+2",
            "：set 蓝牙",
            "：text url e\u{301}👩‍💻",
        ] {
            let wide: Vec<u16> = sample.encode_utf16().chain([0]).collect();
            for _ in 0..25 {
                SetWindowTextW(edit, w!("："));
                SendMessageW(edit, WM_IME_STARTCOMPOSITION, 0, 0);
                SetWindowTextW(edit, wide.as_ptr());
                assert_eq!(bench::status(), expected);
                SendMessageW(edit, WM_IME_ENDCOMPOSITION, 0, 0);
                assert_eq!(bench::status(), (false, false, 1), "{sample}");
            }
        }
        SendMessageW(edit, WM_IME_COMPOSITION, 0, GCS_COMPSTR as isize);
        assert!(IME.get());
        SetWindowTextW(edit, w!("：set 蓝牙"));
        SendMessageW(edit, WM_IME_ENDCOMPOSITION, 0, 0);
        assert!(!IME.get());
        assert_eq!(bench::status(), (false, false, 1));
        let mut partial = vec![0x4e2du16; 1023];
        partial.extend([0xd83d, 0]);
        SetWindowTextW(edit, partial.as_ptr());
        SendMessageW(edit, WM_IME_STARTCOMPOSITION, 0, 0);
        SendMessageW(edit, WM_KILLFOCUS, 0, 0);
        assert!(!IME.get());
        for _ in 0..10 {
            SetWindowTextW(edit, w!("："));
            assert_eq!(bench::status(), expected);
            assert!(!bench::status().1);
            SetWindowTextW(edit, w!("：set 蓝牙"));
            assert_eq!(bench::status().2, 1);
        }
        SetWindowTextW(edit, w!("报告：测试"));
        assert!(bench::status().1);
        DestroyWindow(h);
    }
}

// Only test-owned, off-screen windows participate. Clipboard fallback is
// forbidden, so a failed focus handshake cannot write to the system clipboard.
#[test]
#[ignore = "requires a desktop foreground handshake"]
fn paste_window_pair() {
    test_pair(false)
}
#[test]
#[ignore = "isolated cross-process EDIT without clipboard or foreground changes"]
fn ordered_edit_pair() {
    test_pair(true)
}
fn test_pair(direct: bool) {
    unsafe {
        let child = std::env::var("WOX_TEST_EDITOR").ok();
        let name = child
            .clone()
            .unwrap_or_else(|| format!("WoxFixture-{}", std::process::id()));
        let wide: Vec<_> = name.encode_utf16().chain([0]).collect();
        if child.is_some() {
            let editor = CreateWindowExW(
                0,
                w!("EDIT"),
                wide.as_ptr(),
                (if direct { 0 } else { WS_VISIBLE }) | WS_OVERLAPPEDWINDOW | ES_MULTILINE as u32,
                -30000,
                -30000,
                500,
                200,
                null_mut(),
                null_mut(),
                null_mut(),
                null(),
            );
            assert!(!editor.is_null());
            SetFocus(editor);
            let start = Instant::now();
            while IsWindow(editor) != 0 && start.elapsed() < Duration::from_secs(15) {
                pump(editor);
                std::thread::sleep(Duration::from_millis(5));
            }
            return;
        }
        let (h, e) = create_window();
        let mut peer = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                if direct {
                    "ordered_edit_pair"
                } else {
                    "paste_window_pair"
                },
                "--ignored",
                "--nocapture",
            ])
            .env("WOX_TEST_EDITOR", &name)
            .spawn()
            .unwrap();
        let start = Instant::now();
        let editor = loop {
            let editor = FindWindowW(w!("EDIT"), wide.as_ptr());
            if !editor.is_null() {
                break editor;
            }
            assert!(start.elapsed() < Duration::from_secs(6), "editor not found");
            std::thread::sleep(Duration::from_millis(25));
        };
        let mut pid = 0;
        GetWindowThreadProcessId(editor, &mut pid);
        assert_eq!(peer.id(), pid);
        SendMessageW(editor, 0xb1, 0, -1);
        let path = crate::platform::process_path(pid).unwrap();
        let exe = std::env::current_exe().unwrap();
        assert!(crate::clips::blocked(
            exe.file_name().unwrap().to_str().unwrap(),
            Some(&path)
        ));
        println!("source exclusion OK");
        bench::clipboard_fixture();
        assert!(crate::settings::bind_clip(h), "hotkey {}", GetLastError());
        struct Peer(HWND);
        impl Drop for Peer {
            fn drop(&mut self) {
                unsafe {
                    PostMessageW(self.0, WM_CLOSE, 0, 0);
                }
            }
        }
        let guard = Peer(editor);
        if direct {
            SendMessageW(h, WM_HOTKEY, 9, 0);
            let sequence = bench::order_fixture(h);
            assert!(replace_selection(editor, &sequence));
            let mut text = [0u16; 64];
            let n = SendMessageW(editor, WM_GETTEXT, 64, text.as_mut_ptr() as isize);
            assert_eq!(
                String::from_utf16_lossy(&text[..n as usize]),
                "纯文本 🦀\r\n下一行"
            );
            drop(guard);
            assert!(peer.wait().unwrap().success());
            DestroyWindow(h);
            panel::shutdown();
            return;
        }
        SetWindowPos(h, null_mut(), -30000, -30000, 800, 150, SWP_SHOWWINDOW);
        SetForegroundWindow(h);
        SetFocus(e);
        pump(h);
        ShowWindow(editor, SW_MINIMIZE);
        assert_ne!(IsIconic(editor), 0);
        let row = crate::switcher::rows(&name).remove(0);
        let crate::core::Action::Switch(target) = row.2 else {
            panic!("fixture missing")
        };
        assert!(target.activate());
        let start = Instant::now();
        while IsIconic(editor) != 0 || GetForegroundWindow() != editor {
            pump(h);
            assert!(start.elapsed() < Duration::from_secs(2));
            std::thread::sleep(Duration::from_millis(5));
        }
        println!("restore and activate OK");
        SendMessageW(h, WM_HOTKEY, 9, 0);
        assert_eq!(GetWindowTextLengthW(e), 6);
        assert_eq!(bench::status().2, 1);
        println!("clipboard hotkey OK");
        assert_eq!(paste_target(), Some(editor));
        bench::paste_fixture(h);
        let mut text = [0u16; 64];
        let n = SendMessageW(editor, WM_GETTEXT, 64, text.as_mut_ptr() as isize);
        assert_eq!(
            String::from_utf16_lossy(&text[..n as usize]),
            "纯文本 🦀\r\n下一行"
        );
        println!("cross-process paste OK");
        drop(guard);
        assert!(peer.wait().unwrap().success());
        DestroyWindow(h);
        panel::shutdown();
    }
}

#[test]
fn preview_navigation() {
    unsafe {
        let (h, edit) = create_window_class(w!("WoxRustPreviewTest"));
        SetWindowPos(
            h,
            null_mut(),
            -30000,
            -30000,
            800,
            146,
            SWP_NOACTIVATE | SWP_NOZORDER | SWP_SHOWWINDOW,
        );
        bench::enable(true);
        SetWindowTextW(edit, w!(":file in:\"C:\\Projects\\WoxRust\""));
        bench::preview_fixture();
        bench::press(h, VK_F3, false);
        let ready = || {
            let start = Instant::now();
            while !bench::preview_status().0 {
                assert!(start.elapsed() < Duration::from_secs(4));
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        ready();
        snapshot(h, "p23-image");
        let y = 85 * GetDpiForWindow(h) as isize / 96;
        SendMessageW(h, WM_RBUTTONUP, 0, (y << 16) + 700);
        assert_eq!(bench::preview_status(), (true, 0, false));
        bench::press(h, VK_INSERT, false);
        bench::press(h, VK_DOWN, false);
        bench::press(h, VK_INSERT, false);
        ready();
        snapshot(h, "p23-code");
        assert!(bench::scroll(true));
        assert!(bench::scroll(false));
        let original = colors();
        COLORS.set(DARK);
        snapshot(h, "p23-dark");
        COLORS.set(Colors {
            bg: 0,
            input: 0,
            text: 0xffffff,
            side: 0,
            selection: 0xffffff,
            active: 0,
            highlight: 0,
            accent: 0xffffff,
            ..DARK
        });
        snapshot(h, "p23-contrast");
        COLORS.set(original);
        bench::press(h, VK_K, true);
        assert_eq!(bench::preview_status(), (false, 2, true));
        assert!(panel::back(h));
        assert_eq!(bench::preview_status().1, 2);
        assert!(panel::back(h));
        assert_eq!(bench::preview_status().1, 0);
        bench::press(h, VK_L, true);
        snapshot(h, "p23-filters");
        assert!(panel::back(h));
        ready();
        ShowWindow(h, SW_HIDE);
        assert_eq!(bench::preview_status(), (false, 0, false));
        DestroyWindow(h);
        panel::shutdown();
    }
}

#[test]
#[ignore = "run alone for process resource sampling"]
fn preview_stress() {
    unsafe {
        use windows_sys::Win32::System::{ProcessStatus::*, Threading::GetCurrentProcess};
        let (h, edit) = create_window_class(w!("WoxRustPreviewStress"));
        SetWindowPos(
            h,
            null_mut(),
            -30000,
            -30000,
            800,
            146,
            SWP_NOACTIVATE | SWP_NOZORDER | SWP_SHOWWINDOW,
        );
        bench::enable(true);
        SetWindowTextW(edit, w!(":file in:\"C:\\Projects\\WoxRust\""));
        bench::preview_fixture();
        bench::press(h, VK_F3, false);
        let mut samples = vec![];
        let proc = GetCurrentProcess();
        for i in 0..160 {
            let start = Instant::now();
            while !bench::preview_status().0 {
                assert!(start.elapsed() < Duration::from_secs(5));
                std::thread::sleep(Duration::from_millis(4));
            }
            pump(h);
            let mut m: PROCESS_MEMORY_COUNTERS_EX = zeroed();
            m.cb = size_of_val(&m) as _;
            assert_ne!(
                K32GetProcessMemoryInfo(
                    proc,
                    (&mut m as *mut PROCESS_MEMORY_COUNTERS_EX).cast(),
                    m.cb
                ),
                0
            );
            let mut handles = 0;
            assert_ne!(GetProcessHandleCount(proc, &mut handles), 0);
            samples.push([
                m.PrivateUsage as i64,
                handles as i64,
                GetGuiResources(proc, 0) as i64,
                GetGuiResources(proc, 1) as i64,
            ]);
            bench::press(h, if i % 8 < 4 { VK_DOWN } else { VK_UP }, false);
        }
        ShowWindow(h, SW_HIDE);
        assert!(!bench::preview_status().0);
        DestroyWindow(h);
        panel::shutdown();
        for (j, limit) in [4194304, 16, 16, 16].into_iter().enumerate() {
            let mean = |n| samples[n..n + 32].iter().map(|s| s[j]).sum::<i64>() / 32;
            println!(
                "resource {j}: warm={} late={} peak={}",
                mean(32),
                mean(128),
                samples.iter().map(|s| s[j]).max().unwrap()
            );
            assert!(mean(128) - mean(32) <= limit)
        }
    }
}

#[test]
#[ignore = "isolated desktop hotkey registration"]
fn workflow_hotkey() {
    unsafe {
        let (h, edit) = create_window_class(w!("WoxFlowTest"));
        let (mods, key) = panel::flow::hotkey_fixture(h);
        panel::flow::unbind(h);
        assert_ne!(RegisterHotKey(h, 777, mods, key), 0);
        panel::flow::bind(h);
        assert!(panel::flow::hotkey(300).is_none());
        UnregisterHotKey(h, 777);
        for (msg, code) in [(WM_WTSSESSION_CHANGE, 8), (WM_POWERBROADCAST, 18)] {
            SendMessageW(h, msg, code, 0);
            assert_eq!(panel::flow::hotkey(300).as_deref(), Some("开发"));
        }
        SendMessageW(h, WM_HOTKEY, 300, 0);
        let mut data = [0; 32];
        let n = GetWindowTextW(edit, data.as_mut_ptr(), 32);
        assert_eq!(String::from_utf16_lossy(&data[..n as usize]), "@开发 ");
        assert_eq!(bench::status().2, 1);
        panel::flow::unbind(h);
        assert!(panel::flow::hotkey(300).is_none());
        DestroyWindow(h);
        panel::shutdown()
    }
}

#[test]
fn p251_render() {
    unsafe {
        let (h, e) = create_window_class(w!("WoxP251Render"));
        SetWindowPos(
            h,
            null_mut(),
            -30000,
            -30000,
            800,
            146,
            SWP_NOACTIVATE | SWP_NOZORDER,
        );
        bench::p251_fixture();
        COLORS.set(LIGHT);
        SetWindowTextW(e, w!(":clip "));
        assert_eq!(bench::status().2, 4);
        snapshot(h, "p251-clips");
        COLORS.set(DARK);
        SetWindowTextW(e, w!(":flow /开发"));
        assert!(bench::status().2 >= 8);
        snapshot(h, "p251-flow");
        DestroyWindow(h);
        panel::shutdown()
    }
}
