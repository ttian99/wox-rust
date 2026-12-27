#![windows_subsystem = "windows"]
mod bookmarks;
mod clips;
mod core;
mod filters;
mod platform;
mod plugins;
mod program;
mod providers;
mod snippets;
mod storage;
mod switcher;
mod text_tools;
mod themes;
mod ui;
mod units;
mod update;
mod workflow;
fn safe_mode() -> bool {
    std::env::args_os().any(|a| a == "--safe-mode")
}
fn plugins_disabled() -> bool {
    static DISABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *DISABLED.get_or_init(|| safe_mode() || std::env::args_os().any(|a| a == "--disable-plugins"))
}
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
        Some(
            "--smoke" | "--verify-window" | "--safe-mode" | "--disable-plugins" | "--reset-theme",
        )
        | None => return ui::run(),
        Some("--diagnostics") => i32::from(recovery::diagnostics(&worker::home()).is_err()),
        _ => 1,
    };
    std::process::exit(code)
}
mod catalog;
mod config;
mod panel;
mod records;
mod recovery;
mod search;
mod settings;
mod tools;
mod worker;
