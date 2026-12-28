use std::path::Path;

/// Prevent Windows display/system sleep while music is playing (when enabled in settings).
#[cfg(windows)]
pub fn set_app_suspension(prevent_sleep: bool, prevent_display: bool) {
    use windows_sys::Win32::System::Power::{
        SetThreadExecutionState, ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED,
    };
    let flags = if prevent_sleep {
        if prevent_display {
            ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED
        } else {
            ES_CONTINUOUS | ES_SYSTEM_REQUIRED
        }
    } else {
        ES_CONTINUOUS
    };
    unsafe {
        SetThreadExecutionState(flags);
    }
}

#[cfg(not(windows))]
pub fn set_app_suspension(_prevent_sleep: bool, _prevent_display: bool) {}

/// Manage Windows autostart via HKCU Run registry key (zero dependencies, instant).
#[cfg(windows)]
pub fn set_autostart(enabled: bool, minimized: bool) -> Result<(), String> {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (key, _) = hkcu
        .create_subkey(r"Software\Microsoft\Windows\CurrentVersion\Run")
        .map_err(|e| e.to_string())?;
    let entry_name = "YandexMusicByMaryf";

    if enabled {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let val = if minimized {
            format!("\"{}\" --minimized", exe.display())
        } else {
            format!("\"{}\"", exe.display())
        };
        key.set_value(entry_name, &val).map_err(|e| e.to_string())?;
    } else {
        let _ = key.delete_value(entry_name);
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn set_autostart(_enabled: bool, _minimized: bool) -> Result<(), String> {
    Ok(())
}

#[cfg(windows)]
pub fn get_autostart_status() -> bool {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    if let Ok(key) = hkcu.open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Run") {
        let val: Result<String, _> = key.get_value("YandexMusicByMaryf");
        val.is_ok()
    } else {
        false
    }
}

#[cfg(not(windows))]
pub fn get_autostart_status() -> bool {
    false
}

/// Open a folder or file with the system default handler.
pub fn open_path(path: &Path) -> Result<(), String> {
    open::that(path).map_err(|e| e.to_string())
}

/// Open an external URL in the user's default browser (only http/https/discord allowed).
pub fn open_external_url(url: &str) -> Result<(), String> {
    let trimmed = url.trim();
    if trimmed.starts_with("https://")
        || trimmed.starts_with("http://")
        || trimmed.starts_with("discord://")
        || trimmed.starts_with("yandexmusic://")
    {
        open::that(trimmed).map_err(|e| e.to_string())
    } else {
        Err("Blocked unsafe URL scheme".to_string())
    }
}

/// Aggressively trim working-set RAM of ym-maryf.exe AND all descendant msedgewebview2.exe processes.
/// Frees idle/startup/decoded pages back to Windows without breaking playback or state.
#[cfg(windows)]
pub fn trim_app_memory() {
    use std::collections::{HashMap, HashSet};
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::ProcessStatus::K32EmptyWorkingSet;
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_QUOTA,
    };

    unsafe {
        let _ = K32EmptyWorkingSet(GetCurrentProcess());

        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap.is_null() || snap == -1isize as _ {
            return;
        }
        let my_pid = std::process::id();
        let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;

        if Process32FirstW(snap, &mut entry) != 0 {
            loop {
                children
                    .entry(entry.th32ParentProcessID)
                    .or_default()
                    .push(entry.th32ProcessID);
                if Process32NextW(snap, &mut entry) == 0 {
                    break;
                }
            }
        }
        CloseHandle(snap);

        // BFS all descendant processes (WebView2 browser, renderer, GPU, utilities)
        let mut queue = vec![my_pid];
        let mut visited = HashSet::new();
        visited.insert(my_pid);
        while let Some(pid) = queue.pop() {
            if let Some(kids) = children.get(&pid) {
                for &kid in kids {
                    if visited.insert(kid) {
                        queue.push(kid);
                        let h = OpenProcess(
                            PROCESS_SET_QUOTA | PROCESS_QUERY_LIMITED_INFORMATION,
                            0,
                            kid,
                        );
                        if !h.is_null() {
                            let _ = K32EmptyWorkingSet(h);
                            CloseHandle(h);
                        }
                    }
                }
            }
        }
    }
}

#[cfg(not(windows))]
pub fn trim_app_memory() {}

/// Return default music download folder (~/Music/YandexMusicByMaryf).
pub fn default_download_dir() -> std::path::PathBuf {
    directories::UserDirs::new()
        .and_then(|u| u.audio_dir().map(|p| p.to_path_buf()))
        .or_else(|| directories::UserDirs::new().map(|u| u.home_dir().join("Music")))
        .unwrap_or_else(|| std::path::PathBuf::from("."))
        .join("YandexMusicByMaryf")
}

/// Suppress Win32 native right-click system menu (`WM_NCRBUTTONDOWN`, `WM_NCRBUTTONUP`,
/// `WM_CONTEXTMENU`) on frameless Tauri windows so NO right-click menu ever appears.
#[cfg(windows)]
pub fn disable_native_context_menu(window: &tauri::WebviewWindow) {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallWindowProcW, SetWindowLongPtrW, GWLP_WNDPROC, WM_CONTEXTMENU, WM_NCRBUTTONDOWN,
        WM_NCRBUTTONUP,
    };

    type WndProc = Option<unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT>;
    static ORIG_PROCS: OnceLock<Mutex<HashMap<isize, isize>>> = OnceLock::new();

    unsafe extern "system" fn subclass_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if msg == WM_NCRBUTTONDOWN || msg == WM_NCRBUTTONUP || msg == WM_CONTEXTMENU {
            return 0;
        }
        let orig_ptr = ORIG_PROCS
            .get()
            .and_then(|m| m.lock().ok())
            .and_then(|map| map.get(&(hwnd as isize)).copied())
            .unwrap_or(0);
        if orig_ptr != 0 {
            let orig: WndProc = std::mem::transmute(orig_ptr);
            CallWindowProcW(orig, hwnd, msg, wparam, lparam)
        } else {
            0
        }
    }

    if let Ok(raw_hwnd) = window.hwnd() {
        let hwnd = raw_hwnd.0 as HWND;
        let map = ORIG_PROCS.get_or_init(|| Mutex::new(HashMap::new()));
        if let Ok(mut guard) = map.lock() {
            if !guard.contains_key(&(hwnd as isize)) {
                let prev = unsafe {
                    SetWindowLongPtrW(hwnd, GWLP_WNDPROC, subclass_proc as *const () as isize)
                };
                if prev != 0 {
                    guard.insert(hwnd as isize, prev);
                }
            }
        }
    }
}

#[cfg(not(windows))]
pub fn disable_native_context_menu(_window: &tauri::WebviewWindow) {}
