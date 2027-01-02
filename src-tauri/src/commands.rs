use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};

use crate::discord_rpc::DiscordRpc;
use crate::downloader;
use crate::scrobbler::LastFmScrobbler;
use crate::store::{AppStore, APP_NAME, DISCORD_APP_ID, MOD_VERSION, YM_VERSION};
use crate::updater::{self, UpdateInfo};
use crate::win_sys;

pub struct AppState {
    pub store: Arc<AppStore>,
    pub rpc: Arc<DiscordRpc>,
    pub scrobbler: Arc<LastFmScrobbler>,
    pub last_player_state: std::sync::Mutex<Option<Value>>,
    pub anim_active: Arc<std::sync::atomic::AtomicBool>,
}

#[tauri::command]
pub fn get_config_snapshot(state: tauri::State<'_, AppState>) -> Value {
    json!({
        "config": state.store.snapshot(),
        "modStorage": state.store.all_mod_storage(),
        "version": YM_VERSION,
        "modVersion": MOD_VERSION,
        "appName": APP_NAME,
        "discordAppId": DISCORD_APP_ID,
        "autostart": win_sys::get_autostart_status()
    })
}

#[tauri::command]
pub fn store_get(state: tauri::State<'_, AppState>, key: String) -> Value {
    state.store.get(&key)
}

#[tauri::command]
pub fn store_set(
    app: AppHandle,
    state: tauri::State<'_, AppState>,
    key: String,
    value: Value,
) {
    state.store.set(&key, value.clone());
    // Sync autostart if changed
    if key == "modSettings.window.autoStartup" || key == "modSettings.window.minimizedStart" {
        let enabled = state.store.get_bool("modSettings.window.autoStartup", false);
        let minimized = state
            .store
            .get_bool("modSettings.window.minimizedStart", false);
        let _ = win_sys::set_autostart(enabled, minimized);
    }
    if key == "modSettings.discordRPC.enable" && value.as_bool() == Some(false) {
        state.rpc.clear();
    }
    if key == "modSettings.miniplayer.window.alwaysOnTop" {
        let on_top = value.as_bool().unwrap_or(false);
        if let Some(win) = app.get_webview_window("miniplayer") {
            let win_c = win.clone();
            let _ = app.run_on_main_thread(move || {
                let _ = win_c.set_always_on_top(on_top);
            });
        }
        let settings_snapshot = state.store.get("modSettings");
        let _ = app.emit_to("miniplayer", "miniplayer-settings", settings_snapshot);
    }
    if key == "modSettings.vibeAnimationEnhancement.classicWaveLayout" {
        let classic = value.as_bool().unwrap_or(false);
        let mode = json!(if classic { "off" } else { "on" });
        state
            .store
            .set("defaultMusicExperimentOverrides.WebNextNewWaveTabRedesign", mode.clone());
        let _ = app.emit(
            "native-store-update",
            json!({
                "key": "defaultMusicExperimentOverrides.WebNextNewWaveTabRedesign",
                "value": mode
            }),
        );
    }
    let _ = app.emit(
        "native-store-update",
        json!({ "key": key, "value": value }),
    );
}

#[tauri::command]
pub fn mod_storage_get(state: tauri::State<'_, AppState>, key: String) -> Value {
    state.store.get_mod_storage(&key)
}

#[tauri::command]
pub fn mod_storage_set(
    app: AppHandle,
    state: tauri::State<'_, AppState>,
    key: String,
    value: Value,
) {
    state.store.set_mod_storage(&key, value.clone());
    // Mirror Mod UI Discord toggles into native config so discord_rpc.rs reacts immediately
    let mapped_native_key = match key.as_str() {
        "discordRPC/enabled" => Some("modSettings.discordRPC.enable"),
        "discordRPC/showAuthorButton" => Some("modSettings.discordRPC.showAuthorButton"),
        "discordRPC/showGitHubButton" => Some("modSettings.discordRPC.showGitHubButton"),
        "discordRPC/showModButton" => Some("modSettings.discordRPC.showButtons"),
        _ => None,
    };
    if let Some(nk) = mapped_native_key {
        state.store.set(nk, value.clone());
        if nk == "modSettings.discordRPC.enable" && value.as_bool() == Some(false) {
            state.rpc.clear();
        }
        let _ = app.emit(
            "native-store-update",
            json!({ "key": nk, "value": value }),
        );
    }
    let _ = app.emit(
        "mod-storage-update",
        json!({ "key": key, "value": value }),
    );
}

#[tauri::command]
pub fn window_action(app: AppHandle, state: tauri::State<'_, AppState>, action: String) {
    let Some(win) = app.get_webview_window("main") else {
        return;
    };
    match action.as_str() {
        "minimize" => {
            let _ = win.minimize();
        }
        "maximize" => {
            if win.is_maximized().unwrap_or(false) {
                let _ = win.unmaximize();
            } else {
                let _ = win.maximize();
            }
        }
        "close" => {
            state.store.flush_if_dirty();
            if state.store.get_bool("modSettings.window.toTray", true) {
                let _ = win.hide();
                state.anim_active.store(false, std::sync::atomic::Ordering::Release);
                let _ = app.emit("window-visibility-changed", false);
                let _ = app.emit_to("main", "window-animation-active", false);
                win_sys::trim_app_memory();
            } else {
                app.exit(0);
            }
        }
        "show" => {
            let _ = win.show();
            let _ = win.unminimize();
            let _ = win.set_focus();
            state.anim_active.store(true, std::sync::atomic::Ordering::Release);
            let _ = app.emit("window-visibility-changed", true);
            let _ = app.emit_to("main", "window-animation-active", true);
        }
        "quit" => {
            state.store.flush_if_dirty();
            state.rpc.clear();
            app.exit(0);
        }
        "restart" => {
            app.restart();
        }
        _ => {}
    }
}

#[tauri::command]
pub fn set_zoom(app: AppHandle, state: tauri::State<'_, AppState>, zoom: f64) -> f64 {
    let clamped = zoom.clamp(0.5, 2.0);
    state.store.set("zoomLevel", json!(clamped));
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.set_zoom(clamped);
    }
    clamped
}

#[tauri::command]
pub fn get_zoom(state: tauri::State<'_, AppState>) -> f64 {
    state.store.get("zoomLevel").as_f64().unwrap_or(1.0)
}

/// Merge partial PLAYER_STATE updates into cached state so `track`, `coverUri`, `title`,
/// `artists`, `derivedColors` are NEVER wiped out by partial `{ isPlaying }` / `{ progress }` updates!
fn merge_player_state(dst: &mut Value, src: &Value) {
    if let (Value::Object(d_map), Value::Object(s_map)) = (&mut *dst, src) {
        for (k, sv) in s_map {
            if sv.is_null() {
                continue;
            }
            // Never overwrite a valid track with an empty/incomplete track object
            if k == "track" {
                let has_title = sv
                    .get("title")
                    .and_then(|t| t.as_str())
                    .map(|t| !t.trim().is_empty())
                    .unwrap_or(false);
                let existing_has_title = d_map
                    .get("track")
                    .and_then(|t| t.get("title"))
                    .and_then(|t| t.as_str())
                    .map(|t| !t.trim().is_empty())
                    .unwrap_or(false);
                if !has_title && existing_has_title {
                    continue;
                }
            }
            if let Some(dv) = d_map.get_mut(k) {
                if dv.is_object() && sv.is_object() && k != "track" && k != "nextTrack" && k != "previousTrack" {
                    merge_player_state(dv, sv);
                } else {
                    *dv = sv.clone();
                }
            } else {
                d_map.insert(k.clone(), sv.clone());
            }
        }
    } else if !src.is_null() {
        *dst = src.clone();
    }
}

#[tauri::command]
pub fn player_state_update(
    app: AppHandle,
    state: tauri::State<'_, AppState>,
    payload: Value,
) {
    let merged = {
        let mut guard = state
            .last_player_state
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        match guard.as_mut() {
            Some(existing) => {
                merge_player_state(existing, &payload);
                existing.clone()
            }
            None => {
                let cloned = payload.clone();
                *guard = Some(payload);
                cloned
            }
        }
    };

    let is_playing = merged
        .get("isPlaying")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let prevent_sleep = state
        .store
        .get_bool("modSettings.window.preventDisplaySleep", false);
    let visible = app
        .get_webview_window("main")
        .and_then(|w| w.is_visible().ok())
        .unwrap_or(true);
    win_sys::set_app_suspension(is_playing && prevent_sleep, prevent_sleep && visible);

    // Update Discord RPC with full merged state (track info never lost!)
    state.rpc.update_player_state(merged.clone());

    // Mirror full merged state to miniplayer if open
    if app.get_webview_window("miniplayer").is_some() {
        let _ = app.emit_to("miniplayer", "miniplayer-state", &merged);
    }

    // Update Last.fm scrobbler in background ONLY when there's real work to send
    if state.scrobbler.needs_update(&merged) {
        let scrobbler = state.scrobbler.clone();
        tauri::async_runtime::spawn(async move {
            scrobbler.update_from_player_state(&merged).await;
        });
    }
}

#[tauri::command]
pub async fn download_track(
    download_info: Value,
    track_meta: Value,
    custom_download_path: Option<String>,
    download_cover: Option<bool>,
) -> Value {
    downloader::download_track(
        download_info,
        track_meta,
        custom_download_path,
        download_cover.unwrap_or(true),
    )
    .await
}

#[tauri::command]
pub fn open_download_directory(state: tauri::State<'_, AppState>) {
    let custom = state
        .store
        .get_str("modSettings.downloader.defaultPath")
        .filter(|s| !s.trim().is_empty());
    let dir = custom
        .map(PathBuf::from)
        .unwrap_or_else(win_sys::default_download_dir);
    let _ = std::fs::create_dir_all(&dir);
    let _ = win_sys::open_path(&dir);
}

#[tauri::command]
pub fn open_folder(path: String) -> Result<(), String> {
    win_sys::open_path(&PathBuf::from(path))
}

#[tauri::command]
pub fn open_config_file(state: tauri::State<'_, AppState>) -> Result<(), String> {
    win_sys::open_path(&state.store.config_path())
}

#[tauri::command]
pub fn open_external(url: String) -> Result<(), String> {
    win_sys::open_external_url(&url)
}

#[tauri::command]
pub fn set_autostart(
    state: tauri::State<'_, AppState>,
    enabled: bool,
    minimized: bool,
) -> Result<bool, String> {
    win_sys::set_autostart(enabled, minimized)?;
    state.store.set("modSettings.window.autoStartup", json!(enabled));
    state
        .store
        .set("modSettings.window.minimizedStart", json!(minimized));
    Ok(enabled)
}

#[tauri::command]
pub fn get_autostart_status() -> bool {
    win_sys::get_autostart_status()
}

#[tauri::command]
pub async fn check_updates() -> UpdateInfo {
    updater::check_for_updates().await
}

#[tauri::command]
pub async fn download_and_install_update(
    app: AppHandle,
    download_url: String,
) -> Result<(), String> {
    updater::download_and_install_update(app, download_url).await
}

#[tauri::command]
pub async fn lastfm_login(state: tauri::State<'_, AppState>) -> Result<Value, String> {
    state.scrobbler.login().await
}

#[tauri::command]
pub fn lastfm_logout(state: tauri::State<'_, AppState>) {
    state.scrobbler.logout();
}

#[tauri::command]
pub async fn lastfm_get_user(state: tauri::State<'_, AppState>) -> Result<Value, String> {
    Ok(state.scrobbler.get_user().await)
}

#[tauri::command]
pub async fn lastfm_get_recent(
    state: tauri::State<'_, AppState>,
    limit: Option<u32>,
) -> Result<Value, String> {
    Ok(state.scrobbler.get_recent_track(limit).await)
}

#[tauri::command]
pub async fn open_miniplayer(
    app: AppHandle,
    state: tauri::State<'_, AppState>,
    track_info: Option<Value>,
) -> Result<(), String> {
    if let Some(win) = app.get_webview_window("miniplayer") {
        let _ = win.show();
        let _ = win.unminimize();
        let _ = win.set_focus();
        if let Some(info) = track_info {
            let _ = app.emit_to("miniplayer", "miniplayer-state", info);
        } else if let Some(cached) = state.last_player_state.lock().ok().and_then(|g| g.clone()) {
            let _ = app.emit_to("miniplayer", "miniplayer-state", cached);
        }
        return Ok(());
    }

    let always_on_top = state
        .store
        .get_bool("modSettings.miniplayer.window.alwaysOnTop", false);
    let width = state
        .store
        .get("modSettings.miniplayer.window.width")
        .as_f64()
        .unwrap_or(380.0)
        .max(275.0);
    let height = state
        .store
        .get("modSettings.miniplayer.window.height")
        .as_f64()
        .unwrap_or(590.0)
        .max(200.0);

    // IMPORTANT: Must be `async` (runs off UI thread) AND use the exact same WEBVIEW2_OPT_ARGS
    // and data_directory as the main window — otherwise WebView2 deadlocks on about:blank on Windows!
    let data_dir = crate::store::app_data_dir();
    let _ = std::fs::create_dir_all(&data_dir);
    let win = WebviewWindowBuilder::new(
        &app,
        "miniplayer",
        WebviewUrl::App("miniplayer-ui/index.html".into()),
    )
    .title("Мини-плеер — Яндекс Музыка by:Maryf")
    .inner_size(width, height)
    .min_inner_size(275.0, 200.0)
    .decorations(false)
    .background_color(tauri::window::Color(20, 20, 20, 255))
    .always_on_top(always_on_top)
    .data_directory(data_dir)
    .initialization_script(include_str!("miniplayer_shim.js"))
    .additional_browser_args(crate::WEBVIEW2_OPT_ARGS)
    .build()
    .map_err(|e| e.to_string())?;
    win_sys::disable_native_context_menu(&win);

    // Ignore legacy flat mod payloads ({ title, artist, cover }) so they never wipe real `track` state
    let initial_state = if let Some(info) = track_info.filter(|v| v.get("track").map(|t| t.is_object()).unwrap_or(false)) {
        let mut guard = state
            .last_player_state
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        match guard.as_mut() {
            Some(existing) => {
                merge_player_state(existing, &info);
                existing.clone()
            }
            None => {
                *guard = Some(info.clone());
                info
            }
        }
    } else {
        state
            .last_player_state
            .lock()
            .ok()
            .and_then(|g| g.clone())
            .unwrap_or_else(empty_player_state)
    };
    let settings_snapshot = state.store.get("modSettings");
    let app_clone = app.clone();
    let state_for_push = initial_state.clone();
    let settings_for_push = settings_snapshot.clone();
    tauri::async_runtime::spawn(async move {
        for delay_ms in [250u64, 750, 1500] {
            tokio::time::sleep(std::time::Duration::from_millis(delay_ms)).await;
            if app_clone.get_webview_window("miniplayer").is_none() {
                break;
            }
            let _ = app_clone.emit_to("miniplayer", "miniplayer-state", &state_for_push);
            let _ = app_clone.emit_to("miniplayer", "miniplayer-settings", &settings_for_push);
        }
    });

    let app_for_close = app.clone();
    let store_for_mp = state.store.clone();
    let win_for_mp = win.clone();
    win.on_window_event(move |ev| match ev {
        tauri::WindowEvent::Destroyed => {
            let _ = app_for_close.emit_to("main", "miniplayer-closed", ());
        }
        tauri::WindowEvent::Resized(size) => {
            if store_for_mp.get_bool("modSettings.miniplayer.saveDimensions", false)
                && size.width >= 275
                && size.height >= 200
            {
                let scale = win_for_mp.scale_factor().unwrap_or(1.0).max(0.5);
                let lw = (size.width as f64 / scale).round().max(275.0) as u32;
                let lh = (size.height as f64 / scale).round().max(200.0) as u32;
                store_for_mp.set_debounced("modSettings.miniplayer.window.width", json!(lw));
                store_for_mp.set_debounced("modSettings.miniplayer.window.height", json!(lh));
            }
        }
        _ => {}
    });

    Ok(())
}

#[tauri::command]
pub async fn toggle_miniplayer(
    app: AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<(), String> {
    if let Some(win) = app.get_webview_window("miniplayer") {
        let _ = win.close();
        Ok(())
    } else {
        open_miniplayer(app, state, None).await
    }
}

fn empty_player_state() -> Value {
    json!({
        "status": "paused",
        "isPlaying": false,
        "track": null,
        "progress": { "position": 0, "duration": 0, "loaded": 0 },
        "timestamp": 0,
        "volume": 1.0,
        "actionsStore": {
            "isLiked": false,
            "isDisliked": false,
            "shuffle": false,
            "repeat": "none"
        },
        "availableActions": {
            "moveBackward": false,
            "moveForward": false,
            "repeat": false,
            "shuffle": false,
            "speed": false
        }
    })
}

#[tauri::command]
pub fn miniplayer_ready(app: AppHandle, state: tauri::State<'_, AppState>) -> Value {
    let payload = state
        .last_player_state
        .lock()
        .ok()
        .and_then(|g| g.clone())
        .unwrap_or_else(empty_player_state);
    let settings_snapshot = state.store.get("modSettings");
    let _ = app.emit_to("miniplayer", "miniplayer-state", &payload);
    let _ = app.emit_to("miniplayer", "miniplayer-settings", &settings_snapshot);
    json!({
        "state": payload,
        "settings": settings_snapshot
    })
}

#[tauri::command]
pub fn toggle_miniplayer_pin(app: AppHandle, state: tauri::State<'_, AppState>) -> bool {
    let next = !state
        .store
        .get_bool("modSettings.miniplayer.window.alwaysOnTop", false);
    state
        .store
        .set("modSettings.miniplayer.window.alwaysOnTop", json!(next));
    if let Some(win) = app.get_webview_window("miniplayer") {
        let win_c = win.clone();
        let _ = app.run_on_main_thread(move || {
            let _ = win_c.set_always_on_top(next);
            if next {
                let _ = win_c.set_focus();
            }
        });
    }
    let settings_snapshot = state.store.get("modSettings");
    let _ = app.emit_to("miniplayer", "miniplayer-settings", settings_snapshot);
    next
}

#[tauri::command]
pub fn update_miniplayer(app: AppHandle, state: tauri::State<'_, AppState>, track_info: Value) {
    // Ignore legacy flat mod payloads ({ title, artist, cover }) that lack YM's `track` schema —
    // otherwise they wipe out coverUri / artists / availableActions inside miniplayer-ui!
    let is_full_state = track_info.get("track").map(|t| t.is_object()).unwrap_or(false)
        || track_info.get("actionsStore").is_some()
        || track_info.get("availableActions").is_some();
    if !is_full_state {
        return;
    }
    let merged = {
        let mut guard = state
            .last_player_state
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        match guard.as_mut() {
            Some(existing) => {
                merge_player_state(existing, &track_info);
                existing.clone()
            }
            None => {
                *guard = Some(track_info.clone());
                track_info
            }
        }
    };
    if app.get_webview_window("miniplayer").is_some() {
        let _ = app.emit_to("miniplayer", "miniplayer-state", &merged);
    }
}

#[tauri::command]
pub fn close_miniplayer(app: AppHandle) {
    if let Some(win) = app.get_webview_window("miniplayer") {
        let _ = win.close();
    }
}

#[tauri::command]
pub fn set_miniplayer_always_on_top(
    app: AppHandle,
    state: tauri::State<'_, AppState>,
    enabled: bool,
) {
    state
        .store
        .set("modSettings.miniplayer.window.alwaysOnTop", json!(enabled));
    if let Some(win) = app.get_webview_window("miniplayer") {
        let win_c = win.clone();
        let _ = app.run_on_main_thread(move || {
            let _ = win_c.set_always_on_top(enabled);
        });
    }
    let settings_snapshot = state.store.get("modSettings");
    let _ = app.emit_to("miniplayer", "miniplayer-settings", settings_snapshot);
}

#[tauri::command]
pub fn miniplayer_action(app: AppHandle, action: Value, value: Option<Value>) {
    let _ = app.emit_to(
        "main",
        "miniplayer-action",
        json!({ "action": action, "value": value }),
    );
}

#[tauri::command]
pub fn miniplayer_volume(app: AppHandle, volume: f64) {
    let _ = app.emit_to("main", "miniplayer-volume", volume);
}

#[tauri::command]
pub fn miniplayer_seek(app: AppHandle, position: f64) {
    let _ = app.emit_to("main", "miniplayer-seek", position);
}

/// Read a real Yandex auth cookie (`yandex_login` / `yandexuid`) from WebView2's cookie jar.
/// MUST be `async` so it runs on a worker thread — calling `cookies_for_url` on the UI thread deadlocks WebView2!
#[tauri::command]
pub async fn get_yandex_cookie(app: AppHandle, name: String) -> Result<Option<String>, String> {
    let Some(win) = app.get_webview_window("main") else {
        return Ok(None);
    };
    let domains = [
        "https://yandex.ru/",
        "https://passport.yandex.ru/",
        "https://music.yandex.ru/",
        "https://oauth.yandex.ru/",
        "https://ya.ru/",
    ];
    for d in domains {
        if let Ok(url) = d.parse::<tauri::Url>() {
            if let Ok(cookies) = win.cookies_for_url(url) {
                if let Some(c) = cookies.into_iter().find(|c| c.name() == name) {
                    let val = c.value().to_string();
                    if !val.is_empty() {
                        return Ok(Some(val));
                    }
                }
            }
        }
    }
    Ok(None)
}

/// Clear Yandex auth cookies inside WebView2 so the user can cleanly log out / switch account.
#[tauri::command]
pub async fn clear_auth_session(app: AppHandle) -> Result<(), String> {
    let Some(win) = app.get_webview_window("main") else {
        return Ok(());
    };
    let domains = [
        "https://yandex.ru/",
        "https://passport.yandex.ru/",
        "https://music.yandex.ru/",
        "https://oauth.yandex.ru/",
        "https://ya.ru/",
    ];
    for d in domains {
        if let Ok(url) = d.parse::<tauri::Url>() {
            if let Ok(cookies) = win.cookies_for_url(url) {
                for c in cookies {
                    let _ = win.delete_cookie(c);
                }
            }
        }
    }
    Ok(())
}

#[tauri::command]
pub fn trim_memory() {
    win_sys::trim_app_memory();
}

#[tauri::command]
pub fn get_allowed_urls() -> Vec<String> {
    vec![
        "https://api.music.yandex.net".to_string(),
        "https://music.yandex.ru".to_string(),
        "https://music.yandex.by".to_string(),
        "https://music.yandex.kz".to_string(),
        "https://music.yandex.com".to_string(),
        "https://avatars.yandex.net".to_string(),
        "https://avatars.mds.yandex.net".to_string(),
        "https://avatars.mdst.yandex.net".to_string(),
        "https://storage.mds.yandex.net".to_string(),
        "https://s3.mds.yandex.net".to_string(),
        "https://get-music.yandex.net".to_string(),
        "https://strm.yandex.ru".to_string(),
        "https://music-custom-wave-media.music.yandex.net".to_string(),
        "https://frontend.vh.yandex.ru".to_string(),
        "https://widget.afisha.yandex.ru".to_string(),
        "https://passport.yandex.ru".to_string(),
        "https://oauth.yandex.ru".to_string(),
        "https://ws.audioscrobbler.com".to_string(),
        "https://worker.pulsesync.dev".to_string(),
        "https://lrclib.net".to_string(),
        "https://api.github.com".to_string(),
        "http://localhost:2007".to_string(),
    ]
}

#[tauri::command]
pub fn log_js_error(message: String) {
    use std::io::Write;
    if message.contains("ResizeObserver loop") || message.contains("AbortError") {
        return;
    }
    let dir = crate::store::app_data_dir();
    let _ = std::fs::create_dir_all(&dir);
    let log_path = dir.join("js-errors.log");
    eprintln!("[JS] {message}");
    // Keep log bounded (<= 256 KB) so disk usage never grows endlessly
    let truncate = std::fs::metadata(&log_path)
        .map(|m| m.len() > 256 * 1024)
        .unwrap_or(false);
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(truncate)
        .append(!truncate)
        .open(log_path)
    {
        let _ = writeln!(f, "{message}");
    }
}

#[tauri::command]
pub fn get_worker_source(name: String) -> String {
    // Only allow safe identifier names (no path traversal)
    let safe: String = name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    if safe == "vibeAnimation" {
        include_str!("../../frontend/workers/vibeAnimation.js").to_string()
    } else {
        String::new()
    }
}

/// CORS-free HTTP proxy via Rust reqwest (NO local TCP port, respects system proxy automatically).
/// Returns raw binary `tauri::ipc::Response`: `[u32_le header_len][UTF-8 JSON meta][raw body bytes]`.
/// Eliminates base64 (+33% IPC bloat) and JS `atob()` decoding completely!
#[tauri::command]
pub async fn http_fetch(
    url: String,
    method: Option<String>,
    headers: Option<std::collections::HashMap<String, String>>,
    body_bytes: Option<Vec<u8>>,
) -> Result<tauri::ipc::Response, String> {
    let parsed = reqwest::Url::parse(&url).map_err(|e| format!("Bad URL: {e}"))?;
    match parsed.scheme() {
        "http" | "https" => {}
        _ => return Err("Blocked URL scheme".to_string()),
    }

    let method_str = method.unwrap_or_else(|| "GET".to_string()).to_uppercase();
    let req_method = reqwest::Method::from_bytes(method_str.as_bytes())
        .map_err(|e| format!("Bad method: {e}"))?;

    let client = crate::store::shared_http_client();

    let mut req = client
        .request(req_method, parsed.clone())
        .timeout(std::time::Duration::from_secs(20));
    let host = parsed.host_str().unwrap_or("");
    let is_yandex = host.ends_with(".yandex.net")
        || host.ends_with(".yandex.ru")
        || host.ends_with(".yandex.by")
        || host.ends_with(".yandex.kz")
        || host.ends_with(".yandex.com");

    if let Some(hdrs) = headers {
        for (k, v) in hdrs {
            let kl = k.to_ascii_lowercase();
            // Skip browser-managed forbidden/proxy headers
            if matches!(
                kl.as_str(),
                "host" | "content-length" | "accept-encoding" | "origin" | "referer" | "connection"
            ) || kl.starts_with("sec-")
            {
                continue;
            }
            req = req.header(&k, &v);
        }
    }

    if is_yandex {
        req = req
            .header("Origin", "https://music.yandex.ru")
            .header("Referer", "https://music.yandex.ru/");
    }

    if let Some(bytes) = body_bytes {
        if !bytes.is_empty() {
            req = req.body(bytes);
        }
    }

    let resp = req.send().await.map_err(|e| e.to_string())?;
    let status = resp.status().as_u16();
    let status_text = resp.status().canonical_reason().unwrap_or("").to_string();

    let mut out_headers = serde_json::Map::new();
    for (k, v) in resp.headers() {
        let kl = k.as_str().to_ascii_lowercase();
        if matches!(kl.as_str(), "content-encoding" | "transfer-encoding" | "content-length") {
            continue;
        }
        if let Ok(vs) = v.to_str() {
            out_headers.insert(kl, json!(vs));
        }
    }

    let bytes = resp.bytes().await.map_err(|e| e.to_string())?;
    let meta = serde_json::to_vec(&json!({
        "status": status,
        "statusText": status_text,
        "headers": Value::Object(out_headers),
        "url": url
    }))
    .unwrap_or_default();

    let mut packet = Vec::with_capacity(4 + meta.len() + bytes.len());
    packet.extend_from_slice(&(meta.len() as u32).to_le_bytes());
    packet.extend_from_slice(&meta);
    packet.extend_from_slice(&bytes);

    Ok(tauri::ipc::Response::new(packet))
}
