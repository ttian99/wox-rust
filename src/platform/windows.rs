#![cfg(feature = "everything")]
use std::os::windows::ffi::OsStrExt;
use std::{
    cell::Cell,
    time::{Duration, Instant},
};
use windows_sys::Win32::{Foundation::*, UI::WindowsAndMessaging::*};
use windows_sys::{
    Win32::{Foundation::FreeLibrary, System::LibraryLoader::*},
    core::w,
};
type Reply = unsafe extern "system" fn(u32, usize, isize, u32) -> i32;
thread_local! {static CALLBACK:Cell<Option<(Reply,u32)>>=const{Cell::new(None)};}
unsafe extern "system" fn receive(h: HWND, m: u32, a: usize, b: isize) -> isize {
    unsafe {
        if m == WM_COPYDATA && CALLBACK.get().is_some_and(|(cb, id)| cb(m, a, b, id) != 0) {
            CALLBACK.set(None);
            return 1;
        }
        DefWindowProcW(h, m, a, b)
    }
}

// Keep a reference only while the search worker is alive. Standalone probes
// still unload immediately so a missing DLL can be restored without restarting.
pub struct WarmSdk(HMODULE);
impl Drop for WarmSdk {
    fn drop(&mut self) {
        unsafe {
            FreeLibrary(self.0);
        }
    }
}
pub fn warm_sdk() -> Option<WarmSdk> {
    let file = std::env::current_exe()
        .ok()?
        .with_file_name("Everything64.dll");
    let path: Vec<_> = file.as_os_str().encode_wide().chain([0]).collect();
    let module = unsafe {
        LoadLibraryExW(
            path.as_ptr(),
            std::ptr::null_mut(),
            LOAD_LIBRARY_SEARCH_SYSTEM32 | LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR,
        )
    };
    if module.is_null() {
        None
    } else {
        Some(WarmSdk(module))
    }
}

pub fn probe() -> Result<(), i32> {
    let rows = lookup("notepad.exe", 1)?;
    if rows.is_empty() { Err(23) } else { Ok(()) }
}
pub fn lookup(text: &str, id: u32) -> Result<Vec<String>, i32> {
    lookup_with_timeout(text, id, Duration::from_millis(900))
}
pub(crate) fn lookup_with_timeout(
    text: &str,
    id: u32,
    timeout: Duration,
) -> Result<Vec<String>, i32> {
    warm_sdk().ok_or(20)?.search(text, id, timeout, || false)
}
impl WarmSdk {
    pub fn search(
        &self,
        text: &str,
        id: u32,
        timeout: Duration,
        mut superseded: impl FnMut() -> bool,
    ) -> Result<Vec<String>, i32> {
        // The worker owns the module until after callback cleanup and SDK reset.
        let module = self.0;
        unsafe {
            macro_rules! api {
                ($name:literal,$ty:ty) => {
                    std::mem::transmute::<unsafe extern "system" fn() -> isize, $ty>(
                        GetProcAddress(module, concat!($name, "\0").as_ptr()).ok_or(21)?,
                    )
                };
            }
            let instance = GetModuleHandleW(std::ptr::null());
            let name = w!("WoxRustEverythingReply");
            let class = WNDCLASSW {
                lpfnWndProc: Some(receive),
                hInstance: instance,
                lpszClassName: name,
                ..std::mem::zeroed()
            };
            RegisterClassW(&class);
            let window = CreateWindowExW(
                0,
                name,
                name,
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                std::ptr::null_mut(),
                instance,
                std::ptr::null(),
            );
            #[cfg(test)]
            crate::worker::lookup_trace::mark(id as u64, "window");
            if window.is_null() {
                return Err(24);
            }
            let result = (|| {
                let search = api!(
                    "Everything_SetSearchW",
                    unsafe extern "system" fn(*const u16)
                );
                let limit = api!("Everything_SetMax", unsafe extern "system" fn(u32));
                let query = api!("Everything_QueryW", unsafe extern "system" fn(i32) -> i32);
                let count = api!(
                    "Everything_GetNumResults",
                    unsafe extern "system" fn() -> u32
                );
                let get = api!(
                    "Everything_GetResultFullPathNameW",
                    unsafe extern "system" fn(u32, *mut u16, u32) -> u32
                );
                let reply = api!("Everything_IsQueryReply", Reply);
                api!("Everything_SetReplyWindow", unsafe extern "system" fn(HWND))(window);
                api!("Everything_SetReplyID", unsafe extern "system" fn(u32))(id);
                let plan = crate::filters::request(text)
                    .map(crate::filters::plan)
                    .transpose()
                    .map_err(|_| 24)?;
                let text = if let Some((query, order)) = &plan {
                    if let Some(order) = order {
                        api!("Everything_SetSort", unsafe extern "system" fn(u32))(*order);
                    }
                    query.as_str()
                } else {
                    crate::filters::native(text).unwrap_or(text)
                };
                let wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
                search(wide.as_ptr());
                limit(30);
                CALLBACK.set(Some((reply, id)));
                #[cfg(test)]
                crate::worker::lookup_trace::mark(id as u64, "query_start");
                if query(0) == 0 {
                    return Err(22);
                }
                #[cfg(test)]
                crate::worker::lookup_trace::mark(id as u64, "query_sent");
                let start = Instant::now();
                while CALLBACK.get().is_some() {
                    if superseded() {
                        return Err(28);
                    }
                    if start.elapsed() >= timeout {
                        return Err(25);
                    }
                    let mut msg = std::mem::zeroed();
                    if PeekMessageW(&mut msg, window, 0, 0, PM_REMOVE) != 0 {
                        DispatchMessageW(&msg);
                    } else if CALLBACK.get().is_some() {
                        // WM_COPYDATA is sent cross-thread. Sleep until a sender arrives or the deadline expires.
                        let ms = timeout
                            .saturating_sub(start.elapsed())
                            .as_millis()
                            .clamp(1, 24) as u32;
                        if MsgWaitForMultipleObjectsEx(
                            0,
                            std::ptr::null(),
                            ms,
                            QS_SENDMESSAGE,
                            MWMO_INPUTAVAILABLE,
                        ) == WAIT_FAILED
                        {
                            return Err(25);
                        }
                    }
                }
                #[cfg(test)]
                crate::worker::lookup_trace::mark(id as u64, "reply");
                let mut rows = vec![];
                let mut buffer = [0u16; 32768];
                for i in 0..count().min(30) {
                    let n = get(i, buffer.as_mut_ptr(), buffer.len() as _) as usize;
                    if n > 0 && n < buffer.len() {
                        rows.push(String::from_utf16_lossy(&buffer[..n]))
                    }
                }

                Ok(rows)
            })();
            CALLBACK.set(None);
            // Release SDK state on IPC failure and timeout as well as success.
            if let Some(reset) = GetProcAddress(module, c"Everything_Reset".as_ptr().cast()) {
                std::mem::transmute::<
                    unsafe extern "system" fn() -> isize,
                    unsafe extern "system" fn(),
                >(reset)();
            }
            DestroyWindow(window);
            result
        }
    }
}

#[test]
#[ignore = "run scripts/verify-offline.ps1"]
fn sdk_recovery() {
    if std::env::var_os("WOX_NO_SDK").is_some() {
        assert_eq!(lookup("notepad.exe", 77), Err(20));
        return;
    }
    // Only bind a new test thread to the noninteractive desktop. The user's
    // desktop and running Everything process are never switched or stopped.
    let offline = std::thread::spawn(|| unsafe {
        use windows_sys::Win32::System::{StationsAndDesktops::*, Threading::GetCurrentThreadId};
        let old = GetThreadDesktop(GetCurrentThreadId());
        let name: Vec<_> = format!("WoxTest-{}", std::process::id())
            .encode_utf16()
            .chain([0])
            .collect();
        let desk = CreateDesktopW(
            name.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            0,
            DESKTOP_CREATEWINDOW | DESKTOP_READOBJECTS | DESKTOP_WRITEOBJECTS,
            std::ptr::null(),
        );
        assert!(!desk.is_null());
        assert_ne!(SetThreadDesktop(desk), 0);
        let result = lookup("notepad.exe", 78);
        assert_ne!(SetThreadDesktop(old), 0);
        assert_ne!(CloseDesktop(desk), 0);
        result
    })
    .join()
    .unwrap();
    assert_eq!(offline, Err(22));
    assert_eq!(
        lookup_with_timeout("notepad.exe", 79, Duration::ZERO),
        Err(25)
    );
    let sdk = warm_sdk().unwrap();
    assert_eq!(
        sdk.search("notepad.exe", 80, Duration::from_millis(900), || true),
        Err(28)
    );
    assert!(
        !sdk.search("notepad.exe", 81, Duration::from_millis(900), || false)
            .unwrap()
            .is_empty()
    );
}
