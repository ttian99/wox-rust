#![cfg(feature = "everything")]
use std::os::windows::ffi::OsStrExt;
use windows_sys::{
    Win32::{Foundation::FreeLibrary, System::LibraryLoader::*},
    core::w,
};
// Executed in a short-lived probe process. The parent enforces a timeout.
pub fn probe() -> Result<(), i32> {
    let dll = std::env::current_exe()
        .map_err(|_| 20)?
        .with_file_name("Everything64.dll");
    let path: Vec<u16> = dll.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: absolute SDK path, signatures from Everything.h, module stays
    // loaded for the entire query. The probe has only one calling thread.
    unsafe {
        let module = LoadLibraryExW(
            path.as_ptr(),
            std::ptr::null_mut(),
            LOAD_LIBRARY_SEARCH_SYSTEM32 | LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR,
        );
        if module.is_null() {
            return Err(20);
        }
        macro_rules! api {
            ($name:literal,$ty:ty) => {
                std::mem::transmute::<unsafe extern "system" fn() -> isize, $ty>(
                    GetProcAddress(module, concat!($name, "\0").as_ptr()).ok_or(21)?,
                )
            };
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
            search(w!("notepad.exe"));
            limit(1);
            if query(1) == 0 {
                return Err(22);
            }
            let mut buffer = [0u16; 32768];
            if count() == 0 || get(0, buffer.as_mut_ptr(), buffer.len() as u32) == 0 {
                return Err(23);
            }
            Ok(())
        })();
        FreeLibrary(module);
        result
    }
}
