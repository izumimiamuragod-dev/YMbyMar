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

/// Trim working-set RAM of ym-maryf.exe and descendant msedgewebview2.exe processes,
/// EXCLUDING `--type=gpu-process` (emptying GPU working set while hidden in tray can trigger
/// WebGL context loss / frozen "Моя волна" animation after long inactivity!).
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

    // Build set of GPU process PIDs once via PowerShell-free check? Better: skip PIDs whose
    // command line is unavailable or matches gpu-process by querying NT/WMI? Wait: fast native
    // approach with zero subprocess spawns is checking `IsGpu` isn't trivial without NtQuery,
    // so we safely trim only our own host process + browser/utility/renderer processes that are
    // safe to page out, OR check `--type=gpu-process` via fast PEB? Actually checking via
    // `NtQueryInformationProcess` adds deps, whereas querying `ProcessCommandLineInformation`
    // is Windows 8.1+ with zero extra crates!
    fn is_gpu_process(h: *mut core::ffi::c_void) -> bool {
        #[cfg(windows)]
        {
            #[repr(C)]
            struct UnicodeString {
                length: u16,
                maximum_length: u16,
                buffer: *mut u16,
            }
            extern "system" {
                fn NtQueryInformationProcess(
                    process_handle: *mut core::ffi::c_void,
                    info_class: u32,
                    info: *mut core::ffi::c_void,
                    info_len: u32,
                    return_len: *mut u32,
                ) -> i32;
            }
            // ProcessCommandLineInformation = 60
            let mut buf = vec![0u8; 4096];
            let mut ret_len: u32 = 0;
            let status = unsafe {
                NtQueryInformationProcess(h, 60, buf.as_mut_ptr() as *mut _, buf.len() as u32, &mut ret_len)
            };
            if status != 0 {
                // If we cannot inspect command line, stay safe and skip trimming it
                return true;
            }
            let us = unsafe { &*(buf.as_ptr() as *const UnicodeString) };
            if us.buffer.is_null() || us.length == 0 {
                return false;
            }
            let chars = (us.length / 2) as usize;
            let slice = unsafe { std::slice::from_raw_parts(us.buffer, chars) };
            let cmd = String::from_utf16_lossy(slice);
            cmd.contains("--type=gpu-process")
        }
    }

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

        // BFS all descendant processes (skipping gpu-process so WebGL never loses context!)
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
                            if !is_gpu_process(h) {
                                let _ = K32EmptyWorkingSet(h);
                            }
                            CloseHandle(h);
                        }
                    }
                }
            }
        }
    }
}

/// Show native Windows dialog `"Yandex Music уже запущена"` when user starts a second instance.
/// Non-blocking (spawns a short-lived thread) and deduplicated so rapid double-clicks don't stack popups.
#[cfg(windows)]
pub fn show_already_running_dialog() {
    use std::sync::atomic::{AtomicBool, Ordering};
    static DIALOG_OPEN: AtomicBool = AtomicBool::new(false);
    if DIALOG_OPEN.swap(true, Ordering::AcqRel) {
        return;
    }
    std::thread::Builder::new()
        .name("already-running-dialog".into())
        .spawn(|| {
            use windows_sys::Win32::UI::WindowsAndMessaging::{
                MessageBoxW, MB_ICONINFORMATION, MB_OK, MB_SETFOREGROUND, MB_TOPMOST,
            };
            let title: Vec<u16> = "Яндекс Музыка by:Maryf\0".encode_utf16().collect();
            let text: Vec<u16> = "Yandex Music уже запущена\0".encode_utf16().collect();
            unsafe {
                MessageBoxW(
                    core::ptr::null_mut(),
                    text.as_ptr(),
                    title.as_ptr(),
                    MB_OK | MB_ICONINFORMATION | MB_SETFOREGROUND | MB_TOPMOST,
                );
            }
            DIALOG_OPEN.store(false, Ordering::Release);
        })
        .ok();
}

#[cfg(not(windows))]
pub fn show_already_running_dialog() {}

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

/// Smart visibility/occlusion/fullscreen detector for pausing heavy WebGL wave animation:
/// Returns `true` (pause animation) ONLY when the main window is:
///   1) hidden in tray (`!IsWindowVisible`),
///   2) minimized (`IsIconic`),
///   3) under a fullscreen app (`SHQueryUserNotificationState` OR foreground window covering monitor), OR
///   4) completely covered/occluded by other windows (3x3 sample grid via `WindowFromPoint`).
#[cfg(windows)]
pub fn should_pause_animation(window: &tauri::WebviewWindow) -> bool {
    use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    use windows_sys::Win32::UI::Shell::{
        SHQueryUserNotificationState, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetAncestor, GetForegroundWindow, GetWindowRect, GetWindowThreadProcessId, IsIconic,
        IsWindowVisible, WindowFromPoint, GA_ROOT,
    };

    let Ok(raw_hwnd) = window.hwnd() else {
        return false;
    };
    let hwnd = raw_hwnd.0 as HWND;
    if hwnd.is_null() {
        return false;
    }

    unsafe {
        // 1) Hidden in tray
        if IsWindowVisible(hwnd) == 0 {
            return true;
        }
        // 2) Minimized
        if IsIconic(hwnd) != 0 {
            return true;
        }

        // 3a) OS fullscreen/presentation mode (games, exclusive video, presentation)
        let mut quns = 0i32;
        if SHQueryUserNotificationState(&mut quns) == 0
            && (quns == QUNS_RUNNING_D3D_FULL_SCREEN || quns == QUNS_PRESENTATION_MODE)
        {
            // Only pause if WE are not the foreground fullscreen app
            let fg = GetForegroundWindow();
            if !fg.is_null() && GetAncestor(fg, GA_ROOT) != hwnd {
                return true;
            }
        }

        let mut our_rect: RECT = std::mem::zeroed();
        if GetWindowRect(hwnd, &mut our_rect) == 0 {
            return false;
        }
        let w = our_rect.right - our_rect.left;
        let h = our_rect.bottom - our_rect.top;
        if w <= 10 || h <= 10 {
            return true;
        }

        // 3b) Borderless fullscreen window from another process covering our monitor
        let fg = GetForegroundWindow();
        if !fg.is_null() {
            let fg_root = GetAncestor(fg, GA_ROOT);
            if !fg_root.is_null() && fg_root != hwnd {
                let mut fg_pid = 0u32;
                GetWindowThreadProcessId(fg_root, &mut fg_pid);
                if fg_pid != std::process::id() {
                    let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
                    let fg_mon = MonitorFromWindow(fg_root, MONITOR_DEFAULTTONEAREST);
                    if !mon.is_null() && mon == fg_mon {
                        let mut mi: MONITORINFO = std::mem::zeroed();
                        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
                        let mut fg_rect: RECT = std::mem::zeroed();
                        if GetMonitorInfoW(mon, &mut mi) != 0
                            && GetWindowRect(fg_root, &mut fg_rect) != 0
                        {
                            let mr = mi.rcMonitor;
                            if fg_rect.left <= mr.left + 2
                                && fg_rect.top <= mr.top + 2
                                && fg_rect.right >= mr.right - 2
                                && fg_rect.bottom >= mr.bottom - 2
                            {
                                return true;
                            }
                        }
                    }
                }
            }
        }

        // 4) Occlusion check: sample a 3x3 grid inside our window.
        // If even ONE sample point shows our window (or any window owned by our PID), keep animation active!
        let my_pid = std::process::id();
        let fracs = [0.18f32, 0.50f32, 0.82f32];
        for &fx in &fracs {
            for &fy in &fracs {
                let pt = POINT {
                    x: our_rect.left + ((w as f32) * fx) as i32,
                    y: our_rect.top + ((h as f32) * fy) as i32,
                };
                let hit = WindowFromPoint(pt);
                if !hit.is_null() {
                    let root = GetAncestor(hit, GA_ROOT);
                    if root == hwnd {
                        return false;
                    }
                    let mut hit_pid = 0u32;
                    GetWindowThreadProcessId(root, &mut hit_pid);
                    if hit_pid == my_pid {
                        return false;
                    }
                }
            }
        }
        true
    }
}

#[cfg(not(windows))]
pub fn should_pause_animation(_window: &tauri::WebviewWindow) -> bool {
    false
}

/// Switch Edge WebView2's official `MemoryUsageTargetLevel` between NORMAL (0) and LOW (1).
/// LOW aggressively frees unused Blink/V8/Skia caches while hidden in tray or minimized,
/// WITHOUT losing the WebGL context or changing a single visible pixel.
#[cfg(windows)]
pub fn set_webview_low_memory(window: &tauri::WebviewWindow, low: bool) {
    let _ = window.with_webview(move |webview| unsafe {
        use webview2_com_sys::Microsoft::Web::WebView2::Win32::{
            ICoreWebView2_19, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW,
            COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
        };
        use windows_core::Interface;
        let Ok(core) = webview.controller().CoreWebView2() else {
            return;
        };
        let Ok(wv19) = core.cast::<ICoreWebView2_19>() else {
            return;
        };
        let level = if low {
            COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
        } else {
            COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
        };
        let _ = wv19.SetMemoryUsageTargetLevel(level);
    });
}

#[cfg(not(windows))]
pub fn set_webview_low_memory(_window: &tauri::WebviewWindow, _low: bool) {}
