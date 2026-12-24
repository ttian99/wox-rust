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
    while PeekMessageW(&mut msg, h, 0, 0, PM_REMOVE) != 0 {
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
        let path = std::env::var("WOX_MEASURE").expect("run scripts/measure.ps1");
        let mut out = std::fs::File::create(path).unwrap();
        writeln!(out, "iteration,wake_us,app_us,file_us,handles,gdi,user").unwrap();
        let (h, e) = create_window();
        SetWindowPos(h, null_mut(), -30000, -30000, 800, 118, SWP_NOACTIVATE);
        panel::init(h);
        wait(h, true);
        bench::fixture();
        let process = windows_sys::Win32::System::Threading::GetCurrentProcess();
        for n in 0..=1000 {
            let query: Vec<_> = format!("Sample App {n}")
                .encode_utf16()
                .chain([0])
                .collect();
            let t = Instant::now();
            ShowWindow(h, SW_SHOW);
            SetFocus(e);
            pump(h);
            let wake = t.elapsed().as_micros();
            assert!(IsWindowVisible(h) != 0 && GetFocus() == e);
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
                file = t.elapsed().as_micros().to_string();
                assert!(bench::status().2 > 0, "no files");
                bench::enable(false);
            }
            SetWindowTextW(e, w!(""));
            ShowWindow(h, SW_HIDE);
            pump(h);
            assert_eq!(IsWindowVisible(h), 0);
            let mut handles = 0;
            GetProcessHandleCount(process, &mut handles);
            writeln!(
                out,
                "{n},{wake},{app},{file},{handles},{},{}",
                GetGuiResources(process, 0),
                GetGuiResources(process, 1)
            )
            .unwrap();
        }
        DestroyWindow(h);
        panel::shutdown();
    }
}
