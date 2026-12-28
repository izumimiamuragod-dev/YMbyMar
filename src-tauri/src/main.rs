// Prevents additional console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    std::panic::set_hook(Box::new(|info| {
        let dir = ym_maryf_lib::data_dir();
        let _ = std::fs::create_dir_all(&dir);
        let log_path = dir.join("crash.log");
        let msg = format!("{info}\n");
        let _ = std::fs::write(&log_path, &msg);
        eprintln!("[PANIC] {msg}");
    }));
    ym_maryf_lib::run();
}
