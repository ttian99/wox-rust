#![windows_subsystem = "windows"]
mod clips;
mod core;
mod filters;
mod platform;
mod program;
mod providers;
mod storage;
mod switcher;
mod ui;
fn main() {
    let option = std::env::args().nth(1);
    let code = match option.as_deref() {
        #[cfg(feature = "rusqlite")]
        Some("--sqlite") => {
            if storage::roundtrip().is_ok() {
                0
            } else {
                10
            }
        }
        #[cfg(feature = "pinyin")]
        Some("--pinyin") => {
            if providers::plain("微信") == "weixin" {
                0
            } else {
                11
            }
        }
        #[cfg(feature = "everything")]
        Some("--everything") => platform::windows::probe().err().unwrap_or(0),
        Some("--smoke") | None => return ui::run(),
        _ => 1,
    };
    std::process::exit(code)
}
mod catalog;
mod config;
mod panel;
mod records;
mod search;
mod settings;
mod tools;
mod worker;
