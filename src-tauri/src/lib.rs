mod commands;
mod discord_rpc;
mod downloader;
mod scrobbler;
mod store;
mod updater;
mod win_sys;

use std::sync::Arc;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Emitter, Manager, WebviewUrl, WebviewWindowBuilder};

use commands::AppState;
use discord_rpc::DiscordRpc;
use scrobbler::LastFmScrobbler;
use store::{AppStore, APP_NAME};

// Aggressive WebView2 optimization flags + desktop CORS compatibility (like Electron's corsHandler)
// - zero local TCP ports used (uses in-memory http://tauri.localhost), so it NEVER conflicts with user proxies
// - keeps system proxy intact (no --no-proxy-server)
// - disables background telemetry, metrics, crash reporting, sync, component updater
// Aggressive WebView2 optimization flags:
// - NEVER uses --disable-web-security (that breaks Tauri IPC Origin checks with HTTP 500!)
// - Cross-origin API calls go through Rust `http_fetch` (zero CORS, zero TCP ports, respects system proxy!)
// - Disables background telemetry, metrics, crash reporting, sync, Edge tracking prevention, component updater
#[cfg(not(debug_assertions))]
pub(crate) const WEBVIEW2_OPT_ARGS: &str = concat!(
    "--disable-background-networking ",
    "--disable-component-update ",
    "--disable-sync ",
    "--disable-default-apps ",
    "--disable-extensions ",
    "--disable-plugins-discovery ",
    "--disable-breakpad ",
    "--disable-crash-reporter ",
    "--disable-metrics ",
    "--disable-metrics-reporting ",
    "--disable-domain-reliability ",
    "--disable-notifications ",
    "--disable-speech-api ",
    "--disable-logging ",
    "--disable-features=msEdgeSidebarV2,msHubApps,msTrackingPrevention,AutofillServerCommunication,OptimizationGuideModelDownloading,OptimizationHints,InterestFeedContentSuggestions,PasswordLeakDetection,Translate,MediaRouter,SpareRendererForSitePerProcess,BackForwardCache,Prerender2,CalculateNativeWinOcclusion,BrowsingTopics,PrivacySandboxSettings4,InterestGroupStorage,Fledge,WebGPUService,msPdfOOPIF ",
    "--js-flags=--optimize-for-size ",
    "--renderer-process-limit=2 ",
    "--no-default-browser-check ",
    "--no-first-run ",
    "--disk-cache-size=33554432 ",
    "--media-cache-size=33554432 ",
    "--autoplay-policy=no-user-gesture-required"
);

#[cfg(debug_assertions)]
pub(crate) const WEBVIEW2_OPT_ARGS: &str = concat!(
    "--remote-debugging-port=9229 ",
    "--disable-features=msTrackingPrevention,SpareRendererForSitePerProcess,BackForwardCache,Prerender2,BrowsingTopics,PrivacySandboxSettings4,InterestGroupStorage,Fledge,WebGPUService,msPdfOOPIF ",
    "--js-flags=--optimize-for-size ",
    "--autoplay-policy=no-user-gesture-required"
);

fn is_internal_url(url: &str) -> bool {
    url.starts_with("http://tauri.localhost")
        || url.starts_with("https://tauri.localhost")
        || url.starts_with("tauri://localhost")
        || url.starts_with("about:")
        || url.starts_with("blob:")
        || url.starts_with("data:")
        || url.contains("passport.yandex.")
        || url.contains("oauth.yandex.")
        || url.contains("sso.passport.yandex.")
        || url.contains("sso.ya.")
        || url.contains("id.yandex.")
        || url.contains("music.yandex.")
        || url.contains("yandex.ru/auth")
        || url.contains("yandex.ru/showcaptcha")
}

/// Flat mod data directory (`%LOCALAPPDATA%\MarLanLan\YMbyMar`).
pub fn data_dir() -> std::path::PathBuf {
    store::app_data_dir()
}

pub fn run() {
    let store = Arc::new(AppStore::new());
    let rpc = Arc::new(DiscordRpc::new(store.clone()));
    let scrobbler = Arc::new(LastFmScrobbler::new(store.clone()));

    let anim_active_flag = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let low_mem_flag = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let app_state = AppState {
        store: store.clone(),
        rpc: rpc.clone(),
        scrobbler,
        last_player_state: std::sync::Mutex::new(None),
        anim_active: anim_active_flag.clone(),
    };

    let start_minimized = std::env::args().any(|a| a == "--minimized")
        || store.get_bool("modSettings.window.minimizedStart", false);

    let anim_flag_si = anim_active_flag.clone();
    tauri::Builder::default()
        .manage(app_state)
        .plugin(tauri_plugin_single_instance::init(move |app, _args, _cwd| {
            // Do NOT launch a second app! Show system dialog "Yandex Music уже запущена"
            // and raise the already running window if it was hidden/minimized.
            win_sys::show_already_running_dialog();
            if let Some(win) = app.get_webview_window("main") {
                let _ = win.show();
                let _ = win.unminimize();
                let _ = win.set_focus();
                anim_flag_si.store(true, std::sync::atomic::Ordering::Release);
                let _ = app.emit("window-visibility-changed", true);
                let _ = app.emit_to("main", "window-animation-active", true);
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, shortcut, event| {
                    use tauri_plugin_global_shortcut::{Code, ShortcutState};
                    if event.state() != ShortcutState::Pressed {
                        return;
                    }
                    let action = match shortcut.key {
                        Code::MediaPlayPause => Some("TOGGLE_PLAY"),
                        Code::MediaTrackNext => Some("MOVE_FORWARD"),
                        Code::MediaTrackPrevious => Some("MOVE_BACKWARD"),
                        _ => None,
                    };
                    if let Some(act) = action {
                        let _ = app.emit_to("main", "tray-player-action", act);
                    }
                })
                .build(),
        )
        .invoke_handler(tauri::generate_handler![
            commands::get_config_snapshot,
            commands::store_get,
            commands::store_set,
            commands::mod_storage_get,
            commands::mod_storage_set,
            commands::window_action,
            commands::set_zoom,
            commands::get_zoom,
            commands::player_state_update,
            commands::download_track,
            commands::open_download_directory,
            commands::open_folder,
            commands::open_config_file,
            commands::open_external,
            commands::set_autostart,
            commands::get_autostart_status,
            commands::check_updates,
            commands::download_and_install_update,
            commands::lastfm_login,
            commands::lastfm_logout,
            commands::lastfm_get_user,
            commands::lastfm_get_recent,
            commands::open_miniplayer,
            commands::toggle_miniplayer,
            commands::miniplayer_ready,
            commands::toggle_miniplayer_pin,
            commands::update_miniplayer,
            commands::close_miniplayer,
            commands::set_miniplayer_always_on_top,
            commands::miniplayer_action,
            commands::miniplayer_volume,
            commands::miniplayer_seek,
            commands::get_allowed_urls,
            commands::get_yandex_cookie,
            commands::clear_auth_session,
            commands::trim_memory,
            commands::log_js_error,
            commands::get_worker_source,
            commands::http_fetch,
        ])
        .setup(move |app| {
            // --- System Tray ---
            let show_i = MenuItem::with_id(app, "show", "Открыть Яндекс Музыку", true, None::<&str>)?;
            let toggle_i = MenuItem::with_id(app, "toggle_play", "Воспроизведение / Пауза", true, None::<&str>)?;
            let next_i = MenuItem::with_id(app, "next", "Следующий трек", true, None::<&str>)?;
            let prev_i = MenuItem::with_id(app, "prev", "Предыдущий трек", true, None::<&str>)?;
            let check_upd_i = MenuItem::with_id(app, "check_update", "Проверить обновления", true, None::<&str>)?;
            let sep1 = PredefinedMenuItem::separator(app)?;
            let sep2 = PredefinedMenuItem::separator(app)?;
            let quit_i = MenuItem::with_id(app, "quit", "Выход", true, None::<&str>)?;

            let menu = Menu::with_items(
                app,
                &[
                    &show_i,
                    &sep1,
                    &toggle_i,
                    &next_i,
                    &prev_i,
                    &sep2,
                    &check_upd_i,
                    &quit_i,
                ],
            )?;

            if let Some(icon) = app.default_window_icon().cloned() {
                let _tray = TrayIconBuilder::new()
                    .icon(icon)
                    .tooltip(APP_NAME)
                    .menu(&menu)
                    .show_menu_on_left_click(false)
                    .on_menu_event(|app, ev| match ev.id.as_ref() {
                        "show" => {
                            if let Some(win) = app.get_webview_window("main") {
                                let _ = win.show();
                                let _ = win.unminimize();
                                let _ = win.set_focus();
                                let _ = app.emit("window-visibility-changed", true);
                            }
                        }
                        "toggle_play" => {
                            let _ = app.emit_to("main", "tray-player-action", "TOGGLE_PLAY");
                        }
                        "next" => {
                            let _ = app.emit_to("main", "tray-player-action", "MOVE_FORWARD");
                        }
                        "prev" => {
                            let _ = app.emit_to("main", "tray-player-action", "MOVE_BACKWARD");
                        }
                        "check_update" => {
                            let app_c = app.clone();
                            tauri::async_runtime::spawn(async move {
                                let info = updater::check_for_updates().await;
                                let _ = app_c.emit_to("main", "maryf:update-check-result", info);
                                if let Some(win) = app_c.get_webview_window("main") {
                                    let _ = win.show();
                                    let _ = win.set_focus();
                                }
                            });
                        }
                        "quit" => {
                            if let Some(st) = app.try_state::<AppState>() {
                                st.store.flush_if_dirty();
                                st.rpc.clear();
                            }
                            app.exit(0);
                        }
                        _ => {}
                    })
                    .on_tray_icon_event(|tray, event| {
                        if let TrayIconEvent::Click {
                            button: MouseButton::Left,
                            button_state: MouseButtonState::Up,
                            ..
                        } = event
                        {
                            let app = tray.app_handle();
                            if let Some(win) = app.get_webview_window("main") {
                                if win.is_visible().unwrap_or(false) {
                                    let _ = win.hide();
                                    if let Some(st) = app.try_state::<AppState>() {
                                        st.anim_active.store(false, std::sync::atomic::Ordering::Release);
                                    }
                                    let _ = app.emit("window-visibility-changed", false);
                                    let _ = app.emit_to("main", "window-animation-active", false);
                                } else {
                                    let _ = win.show();
                                    let _ = win.unminimize();
                                    let _ = win.set_focus();
                                    if let Some(st) = app.try_state::<AppState>() {
                                        st.anim_active.store(true, std::sync::atomic::Ordering::Release);
                                    }
                                    let _ = app.emit("window-visibility-changed", true);
                                    let _ = app.emit_to("main", "window-animation-active", true);
                                }
                            }
                        }
                    })
                    .build(app)?;
            }

            // --- Main Window ---
            let width = store
                .get("windowDimensions.width")
                .as_f64()
                .unwrap_or(1280.0)
                .max(800.0);
            let height = store
                .get("windowDimensions.height")
                .as_f64()
                .unwrap_or(800.0)
                .max(600.0);
            let zoom = store.get("zoomLevel").as_f64().unwrap_or(1.0);

            let app_for_nav = app.handle().clone();
            let data_dir = store::app_data_dir();
            let _ = std::fs::create_dir_all(&data_dir);
            let win = WebviewWindowBuilder::new(
                app,
                "main",
                WebviewUrl::App("index.html".into()),
            )
            .title(APP_NAME)
            .inner_size(width, height)
            .min_inner_size(760.0, 540.0)
            .decorations(false)
            .center()
            .visible(!start_minimized)
            .background_color(tauri::window::Color(0, 0, 0, 255))
            .data_directory(data_dir)
            .initialization_script(include_str!("shim.js"))
            .additional_browser_args(WEBVIEW2_OPT_ARGS)
            .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 YandexMusic/5.97.3 Safari/537.36")
            .on_page_load(|window, payload| {
                // On oauth.yandex.ru confirmation page, instantly extract the
                // music-application://desktop/oauth?...#access_token=... URL from <meta http-equiv="refresh">
                // (or fallback <a>) and navigate directly to http://tauri.localhost/oauth?...#access_token=...
                let u = payload.url().as_str();
                if matches!(payload.event(), tauri::webview::PageLoadEvent::Finished)
                    && u.contains("oauth.yandex.")
                {
                    let _ = window.eval(
                        r#"(() => {
                          const extract = () => {
                            const meta = document.querySelector('meta[http-equiv="refresh"]');
                            if (meta && meta.content) {
                              const m = meta.content.match(/URL=["']?(music-application:\/\/desktop[^"'\s]+)/i);
                              if (m && m[1]) return m[1];
                            }
                            const link = document.querySelector('a[href^="music-application://desktop"]');
                            if (link && link.href) return link.href;
                            return null;
                          };
                          const go = () => {
                            const raw = extract();
                            if (!raw) return false;
                            const clean = raw.replace(/&amp;/g, '&').replace(/^["']+|["']+$/g, '');
                            const target = clean.replace(/^music-application:\/\/desktop/i, 'http://tauri.localhost');
                            window.location.replace(target);
                            return true;
                          };
                          if (!go()) {
                            let tries = 0;
                            const iv = setInterval(() => {
                              if (go() || ++tries > 20) clearInterval(iv);
                            }, 100);
                          }
                        })();"#,
                    );
                }
            })
            .on_navigation(move |url| {
                let s = url.as_str();

                // 1) Catch OAuth callback redirected to official desktop scheme `music-application://desktop/...`
                //    and hand it back to our local `http://tauri.localhost/...` origin with full query & #access_token!
                if s.starts_with("music-application://desktop") {
                    let rest = s.trim_start_matches("music-application://desktop");
                    let target = format!("http://tauri.localhost{rest}");
                    if let Some(w) = app_for_nav.get_webview_window("main") {
                        let js = format!(
                            "window.location.replace({});",
                            serde_json::to_string(&target).unwrap_or_else(|_| "\"http://tauri.localhost/\"".into())
                        );
                        let _ = w.eval(&js);
                    }
                    return false;
                }

                // 2) Rewrite `redirect_uri=http://tauri.localhost/oauth` -> `music-application://desktop/oauth`
                //    so Yandex OAuth accepts the exact registered desktop Callback URL (fixes HTTP 400).
                if (s.contains("oauth.yandex.") || s.contains("passport.yandex."))
                    && (s.contains("tauri.localhost") || s.contains("tauri%2Elocalhost"))
                {
                    let fixed = s
                        .replace("http%253A%252F%252Ftauri.localhost", "music-application%253A%252F%252Fdesktop")
                        .replace("https%253A%252F%252Ftauri.localhost", "music-application%253A%252F%252Fdesktop")
                        .replace("http%3A%2F%2Ftauri.localhost", "music-application%3A%2F%2Fdesktop")
                        .replace("https%3A%2F%2Ftauri.localhost", "music-application%3A%2F%2Fdesktop")
                        .replace("http://tauri.localhost", "music-application://desktop")
                        .replace("https://tauri.localhost", "music-application://desktop");
                    if fixed != s {
                        if let Some(w) = app_for_nav.get_webview_window("main") {
                            let js = format!(
                                "window.location.replace({});",
                                serde_json::to_string(&fixed).unwrap_or_else(|_| "\"\"".into())
                            );
                            let _ = w.eval(&js);
                        }
                        return false;
                    }
                }

                if is_internal_url(s) {
                    true
                } else {
                    let _ = win_sys::open_external_url(s);
                    false
                }
            })
            .on_new_window(|url, _features| {
                let s = url.as_str();
                if !s.starts_with("music-application://") && !is_internal_url(s) {
                    let _ = win_sys::open_external_url(s);
                }
                tauri::webview::NewWindowResponse::Deny
            })
            .build()?;

            // Always open main window dead-center on screen & disable native right-click system menu
            let _ = win.center();
            win_sys::disable_native_context_menu(&win);

            if (zoom - 1.0).abs() > 0.01 {
                let _ = win.set_zoom(zoom);
            }

            // Intercept close button to minimize to tray (when enabled) + save size
            let store_for_ev = store.clone();
            let app_for_ev = app.handle().clone();
            let win_for_ev = win.clone();
            let anim_flag_ev = anim_active_flag.clone();
            let low_mem_ev = low_mem_flag.clone();
            win.on_window_event(move |event| match event {
                tauri::WindowEvent::CloseRequested { api, .. } => {
                    store_for_ev.flush_if_dirty();
                    if store_for_ev.get_bool("modSettings.window.toTray", true) {
                        api.prevent_close();
                        let _ = win_for_ev.hide();
                        anim_flag_ev.store(false, std::sync::atomic::Ordering::Release);
                        let _ = app_for_ev.emit("window-visibility-changed", false);
                        let _ = app_for_ev.emit_to("main", "window-animation-active", false);
                        if !low_mem_ev.swap(true, std::sync::atomic::Ordering::AcqRel) {
                            win_sys::set_webview_low_memory(&win_for_ev, true);
                        }
                        win_sys::trim_app_memory();
                    }
                }
                tauri::WindowEvent::Resized(size) => {
                    let is_max = win_for_ev.is_maximized().unwrap_or(false);
                    let is_min = win_for_ev.is_minimized().unwrap_or(false);
                    if !is_max && !is_min && size.width >= 760 && size.height >= 540 {
                        let scale = win_for_ev.scale_factor().unwrap_or(1.0).max(0.5);
                        let logical_w = (size.width as f64 / scale).round().max(760.0) as u32;
                        let logical_h = (size.height as f64 / scale).round().max(540.0) as u32;
                        store_for_ev.set_debounced(
                            "windowDimensions",
                            serde_json::json!({
                                "width": logical_w,
                                "height": logical_h,
                                "maximized": false
                            }),
                        );
                    }
                }
                tauri::WindowEvent::Focused(focused) => {
                    let _ = app_for_ev.emit("window-focus-changed", *focused);
                    // Resume wave & normal memory target INSTANTLY (0ms cooldown!) when user focuses the window
                    if *focused {
                        if low_mem_ev.swap(false, std::sync::atomic::Ordering::AcqRel) {
                            win_sys::set_webview_low_memory(&win_for_ev, false);
                        }
                        if !anim_flag_ev.swap(true, std::sync::atomic::Ordering::AcqRel) {
                            let _ = app_for_ev.emit_to("main", "window-animation-active", true);
                            let _ = app_for_ev.emit("window-visibility-changed", true);
                        }
                    }
                }
                _ => {}
            });

            // --- Global Media Keys (MediaPlayPause / Next / Previous ONLY — never steals Ctrl+Arrows!) ---
            {
                use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Shortcut};
                let gs = app.global_shortcut();
                for code in [
                    Code::MediaPlayPause,
                    Code::MediaTrackNext,
                    Code::MediaTrackPrevious,
                ] {
                    let _ = gs.register(Shortcut::new(None, code));
                }
            }

            // --- Smart WebGL Wave Animation Pause Monitor (fast 180ms poll, instant startup!) ---
            // Pauses wave animation ONLY when main window is:
            //   hidden in tray, minimized, under a fullscreen app, OR completely occluded by other windows.
            // Emits `window-animation-active` ONLY on transitions (zero IPC spam!).
            let app_for_anim = app.handle().clone();
            let anim_flag_poll = anim_active_flag.clone();
            let low_mem_poll = low_mem_flag.clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_millis(150)).await;
                loop {
                    let (should_pause, is_hidden_or_min) = app_for_anim
                        .get_webview_window("main")
                        .map(|w| {
                            let hidden = !w.is_visible().unwrap_or(true) || w.is_minimized().unwrap_or(false);
                            (win_sys::should_pause_animation(&w), hidden)
                        })
                        .unwrap_or((true, true));
                    let active = !should_pause;
                    let prev = anim_flag_poll.swap(active, std::sync::atomic::Ordering::AcqRel);
                    if active != prev {
                        let _ = app_for_anim.emit_to("main", "window-animation-active", active);
                        let _ = app_for_anim.emit("window-visibility-changed", active);
                    }
                    let prev_low = low_mem_poll.swap(is_hidden_or_min, std::sync::atomic::Ordering::AcqRel);
                    if is_hidden_or_min != prev_low {
                        if let Some(w) = app_for_anim.get_webview_window("main") {
                            win_sys::set_webview_low_memory(&w, is_hidden_or_min);
                        }
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(180)).await;
                }
            });

            // --- Startup GitHub update check (runs fully in background, NEVER blocks app launch!) ---
            let app_for_upd = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_secs(6)).await;
                let info = updater::check_for_updates().await;
                if info.available {
                    let _ = app_for_upd.emit_to("main", "maryf:update-available", info);
                }
            });

            // --- Automatic memory trimming (when hidden in tray OR minimized; NEVER touches gpu-process!) ---
            let app_for_mem = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    tokio::time::sleep(std::time::Duration::from_secs(30)).await;
                    let idle = app_for_mem
                        .get_webview_window("main")
                        .map(|w| !w.is_visible().unwrap_or(true) || w.is_minimized().unwrap_or(false))
                        .unwrap_or(false);
                    if idle {
                        win_sys::trim_app_memory();
                    }
                }
            });

            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("Failed to start Яндекс Музыка by:Maryf");
}
