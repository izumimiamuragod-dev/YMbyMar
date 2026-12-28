use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{OnceLock, RwLock};
use uuid::Uuid;

/// Shared TLS/HTTP client (`OnceLock`) reused across `http_fetch`, `downloader`, `updater`, and `scrobbler`
/// so we only initialize ONE rustls root-cert store and connection pool in RAM.
pub fn shared_http_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(20))
            .redirect(reqwest::redirect::Policy::limited(6))
            .pool_max_idle_per_host(6)
            .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) YandexMusicByMaryf/1.0")
            .build()
            .unwrap_or_default()
    })
}

pub const DISCORD_APP_ID: &str = "1586406871038693419";
pub const DISCORD_AUTHOR_URL: &str = "https://discord.com/users/889800164036980776";
pub const DISCORD_BUTTON_AUTHOR_LABEL: &str = "Автор мода Яндекс Музыки:";
pub const DISCORD_BUTTON_GITHUB_LABEL: &str = "Яндекс музыка на Rust?";
pub const GITHUB_REPO_URL: &str = "https://github.com/izumimiamuragod-dev/YMbyMar";
pub const GITHUB_API_LATEST: &str =
    "https://api.github.com/repos/izumimiamuragod-dev/YMbyMar/releases/latest";

pub const APP_NAME: &str = "Яндекс Музыка by:Maryf";
pub const YM_VERSION: &str = "5.97.3";
pub const MOD_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Single flat directory for all files created/stored by the mod:
/// `%LOCALAPPDATA%\MarLanLan\YMbyMar` (no nested subfolders created by our mod).
pub fn app_data_dir() -> PathBuf {
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        PathBuf::from(local).join("MarLanLan").join("YMbyMar")
    } else if let Some(appdata) = std::env::var_os("APPDATA") {
        PathBuf::from(appdata).join("MarLanLan").join("YMbyMar")
    } else {
        PathBuf::from(".").join("MarLanLan").join("YMbyMar")
    }
}

fn migrate_legacy_mod_files(new_dir: &PathBuf) {
    let Some(appdata) = std::env::var_os("APPDATA") else {
        return;
    };
    let old_dir = PathBuf::from(appdata)
        .join("maryf")
        .join("YandexMusicByMaryf")
        .join("config");
    if !old_dir.exists() {
        return;
    }
    for name in ["config.json", "mod-storage.json"] {
        let src = old_dir.join(name);
        let dst = new_dir.join(name);
        if src.exists() && !dst.exists() {
            let _ = fs::copy(&src, &dst);
        }
    }
}

pub struct AppStore {
    config_path: PathBuf,
    mod_storage_path: PathBuf,
    config: RwLock<Value>,
    mod_storage: RwLock<Value>,
    config_dirty: AtomicBool,
    flush_scheduled: AtomicBool,
}

impl AppStore {
    pub fn new() -> Self {
        let dir = app_data_dir();
        let _ = fs::create_dir_all(&dir);
        migrate_legacy_mod_files(&dir);

        let config_path = dir.join("config.json");
        let mod_storage_path = dir.join("mod-storage.json");

        let mut cfg = load_json(&config_path).unwrap_or_else(default_config);
        ensure_defaults(&mut cfg);
        let _ = save_json(&config_path, &cfg);

        let mod_st = load_json(&mod_storage_path).unwrap_or_else(|| json!({}));

        Self {
            config_path,
            mod_storage_path,
            config: RwLock::new(cfg),
            mod_storage: RwLock::new(mod_st),
            config_dirty: AtomicBool::new(false),
            flush_scheduled: AtomicBool::new(false),
        }
    }

    pub fn config_path(&self) -> PathBuf {
        self.config_path.clone()
    }

    pub fn get(&self, key: &str) -> Value {
        let guard = self.config.read().unwrap_or_else(|e| e.into_inner());
        get_by_dot_path(&guard, key)
    }

    pub fn set(&self, key: &str, value: Value) {
        let mut guard = self.config.write().unwrap_or_else(|e| e.into_inner());
        set_by_dot_path(&mut guard, key, value);
        let snapshot = guard.clone();
        self.config_dirty.store(false, Ordering::Release);
        drop(guard);
        let _ = save_json(&self.config_path, &snapshot);
    }

    /// Update in-memory config immediately and flush to disk once after ~450ms of quiet time.
    /// Eliminates synchronous disk I/O micro-freezes during WindowEvent::Resized drags!
    pub fn set_debounced(self: &std::sync::Arc<Self>, key: &str, value: Value) {
        {
            let mut guard = self.config.write().unwrap_or_else(|e| e.into_inner());
            set_by_dot_path(&mut guard, key, value);
        }
        self.config_dirty.store(true, Ordering::Release);
        if !self.flush_scheduled.swap(true, Ordering::AcqRel) {
            let me = self.clone();
            std::thread::Builder::new()
                .name("config-flush".into())
                .spawn(move || {
                    loop {
                        std::thread::sleep(std::time::Duration::from_millis(450));
                        if me.config_dirty.swap(false, Ordering::AcqRel) {
                            let snapshot = me.snapshot();
                            let _ = save_json(&me.config_path, &snapshot);
                        } else {
                            me.flush_scheduled.store(false, Ordering::Release);
                            // Re-check once to avoid losing a concurrent write between swap & store
                            if me.config_dirty.load(Ordering::Acquire) {
                                if !me.flush_scheduled.swap(true, Ordering::AcqRel) {
                                    continue;
                                }
                            }
                            break;
                        }
                    }
                })
                .ok();
        }
    }

    /// Flush any pending debounced config changes synchronously (call on close/quit).
    pub fn flush_if_dirty(&self) {
        if self.config_dirty.swap(false, Ordering::AcqRel) {
            let snapshot = self.snapshot();
            let _ = save_json(&self.config_path, &snapshot);
        }
    }

    pub fn snapshot(&self) -> Value {
        self.config.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn get_mod_storage(&self, key: &str) -> Value {
        let guard = self.mod_storage.read().unwrap_or_else(|e| e.into_inner());
        guard.get(key).cloned().unwrap_or(Value::Null)
    }

    pub fn set_mod_storage(&self, key: &str, value: Value) {
        let mut guard = self.mod_storage.write().unwrap_or_else(|e| e.into_inner());
        if let Value::Object(ref mut map) = *guard {
            map.insert(key.to_string(), value);
        } else {
            let mut map = serde_json::Map::new();
            map.insert(key.to_string(), value);
            *guard = Value::Object(map);
        }
        let snapshot = guard.clone();
        drop(guard);
        let _ = save_json(&self.mod_storage_path, &snapshot);
    }

    pub fn all_mod_storage(&self) -> Value {
        self.mod_storage
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn get_bool(&self, key: &str, default: bool) -> bool {
        self.get(key).as_bool().unwrap_or(default)
    }

    pub fn get_str(&self, key: &str) -> Option<String> {
        self.get(key).as_str().map(|s| s.to_string())
    }
}

fn load_json(path: &PathBuf) -> Option<Value> {
    let raw = fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

fn save_json(path: &PathBuf, val: &Value) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let tmp = path.with_extension("json.tmp");
    let data = serde_json::to_vec_pretty(val).unwrap_or_default();
    if fs::write(&tmp, &data).is_ok() && fs::rename(&tmp, path).is_ok() {
        return Ok(());
    }
    let _ = fs::remove_file(&tmp);
    fs::write(path, &data)
}

fn get_by_dot_path(root: &Value, path: &str) -> Value {
    if path.is_empty() {
        return root.clone();
    }
    let mut cur = root;
    for part in path.split('.') {
        match cur.get(part) {
            Some(v) => cur = v,
            None => return Value::Null,
        }
    }
    cur.clone()
}

fn set_by_dot_path(root: &mut Value, path: &str, value: Value) {
    if !root.is_object() {
        *root = json!({});
    }
    let parts: Vec<&str> = path.split('.').collect();
    if parts.is_empty() {
        return;
    }
    let mut cur = root;
    for part in &parts[..parts.len() - 1] {
        let Some(map) = cur.as_object_mut() else {
            return;
        };
        let entry = map
            .entry((*part).to_string())
            .or_insert_with(|| json!({}));
        if !entry.is_object() {
            *entry = json!({});
        }
        cur = entry;
    }
    if let (Some(last), Some(map)) = (parts.last(), cur.as_object_mut()) {
        map.insert((*last).to_string(), value);
    }
}

fn default_config() -> Value {
    let device_id = Uuid::new_v4().to_string();
    json!({
        "uuid": device_id,
        "deviceId": Uuid::new_v4().to_string(),
        "version": MOD_VERSION,
        "hasRecentlyLaunched": false,
        "isDevtoolsEnabled": false,
        "sendAnonymizedMetrics": false,
        "enableAutoUpdates": false,
        "enableYnisonRemoteControl": true,
        "ynisonInterceptPlayback": false,
        "displayMaxFps": 60,
        "zoomLevel": 1.0,
        "windowDimensions": {
            "width": 1280,
            "height": 800,
            "maximized": false
        },
        "windowPosition": null,
        "defaultMusicExperimentOverrides": {
            "WebNextPromoVeryBestRecommendations": "off",
            "WebNextYnisonActivityInterception": "on",
            "WebNextEnableVibeRepeatControl": "on",
            "WebNextUseWaveQueue": "on",
            "WebNextInsertAlbumPlaylistIntoContext": "on",
            "WebNextCustomThumb": "on",
            "WebNextWaveScreenWordsInWave": "on",
            "WebNextNewWaveTabFeedbackForm": "on",
            "WebNextNewWaveTabRedesign": "on"
        },
        "modSettings": {
            "discordRPC": {
                "enable": true,
                "fromYnison": false,
                "applicationIDForRPC": DISCORD_APP_ID,
                "statusDisplayType": 0,
                "showButtons": true,
                "showAuthorButton": true,
                "showSmallIcon": true,
                "showAlbum": true,
                "showVersion": true,
                "overrideDeepLinksExperiment": false,
                "showGitHubButton": true,
                "afkTimeout": 1,
                "reconnectInterval": 15,
                "hideBranding": false
            },
            "taskBarExtensions": {
                "enable": true,
                "coverAsThumbnail": true
            },
            "window": {
                "toTray": true,
                "autoStartup": false,
                "minimizedStart": false,
                "preventDisplaySleep": false,
                "startupPage": "/",
                "saveWindowDimensionsOnRestart": true,
                "saveWindowPositionOnRestart": false,
                "hidePulseSyncVersionInTitleBar": true
            },
            "globalShortcuts": {
                "enable": true,
                "TOGGLE_PLAY": "Ctrl+Shift+Space",
                "MOVE_FORWARD": "Ctrl+Right",
                "MOVE_BACKWARD": "Ctrl+Left",
                "TOGGLE_REPEAT": "",
                "TOGGLE_SHUFFLE": ""
            },
            "playerBarEnhancement": {
                "showCodecInsteadOfQualityMark": true,
                "alwaysShowTimestamps": false,
                "changeDislikeButtonPos": true,
                "disablePerTrackColors": false,
                "alwaysWideBar": false,
                "playButtonType": "yellow"
            },
            "playlist": {
                "addTracksToEndFromContextMenu": false
            },
            "vibeAnimationEnhancement": {
                "maxFPS": 45,
                "vibeIntensityCoefficient": 1.0,
                "useDynamicEnergy": true,
                "smoothDynamicEnergy": false,
                "smoothDynamicEnergyCoefficient": 0.2,
                "playVibeOnAnyEntity": true,
                "useVibeWidgetColors": false,
                "disableRendering": false,
                "classicWaveLayout": false,
                "autoLaunchOnAppStartup": false,
                "enableEndlessMusic": true
            },
            "appAutoUpdates": {
                "enableAppAutoUpdate": false,
                "enableAppAutoUpdateByProbability": false,
                "enableModAutoUpdate": false
            },
            "scrobblers": {
                "lastfm": {
                    "enable": true,
                    "fromYnison": false,
                    "autoLike": false,
                    "separatorType": 1,
                    "sessionKey": null,
                    "username": null
                }
            },
            "downloader": {
                "useDefaultPath": false,
                "defaultPath": "",
                "useMP3": false,
                "useSyncLyrics": true
            },
            "miniplayer": {
                "skipTaskbar": false,
                "savePosition": false,
                "saveDimensions": false,
                "alwaysShowPlayerTimestamps": false,
                "window": {
                    "alwaysOnTop": false,
                    "width": 380,
                    "height": 590,
                    "x": 0,
                    "y": 0
                }
            },
            "r128Normalization": false,
            "enableSurroundAudioCompatibility": false,
            "showNonMusicPage": true,
            "showConcertsTab": true,
            "enableHardwareAcceleration": true
        }
    })
}

fn ensure_defaults(cfg: &mut Value) {
    let def = default_config();
    merge_missing(cfg, &def);
    // Always enforce telemetry off & no auto-updates & Maryf's Discord App ID by default
    set_by_dot_path(cfg, "sendAnonymizedMetrics", json!(false));
    set_by_dot_path(cfg, "enableAutoUpdates", json!(false));
    set_by_dot_path(cfg, "modSettings.appAutoUpdates.enableAppAutoUpdate", json!(false));
    set_by_dot_path(cfg, "modSettings.appAutoUpdates.enableModAutoUpdate", json!(false));
    // Keep WebNextNewWaveTabRedesign synced with user's classicWaveLayout toggle
    let classic_wave = get_by_dot_path(cfg, "modSettings.vibeAnimationEnhancement.classicWaveLayout")
        .as_bool()
        .unwrap_or(false);
    set_by_dot_path(
        cfg,
        "defaultMusicExperimentOverrides.WebNextNewWaveTabRedesign",
        json!(if classic_wave { "off" } else { "on" }),
    );
    // Force migrate old PulseSync RPC ID to Maryf's app ID
    let cur_id = get_by_dot_path(cfg, "modSettings.discordRPC.applicationIDForRPC");
    if cur_id.as_str() == Some("1124055337234858005")
        || cur_id.as_str() == Some("1270726237605855395")
        || cur_id.is_null()
    {
        set_by_dot_path(
            cfg,
            "modSettings.discordRPC.applicationIDForRPC",
            json!(DISCORD_APP_ID),
        );
    }
}

fn merge_missing(target: &mut Value, defaults: &Value) {
    if let (Value::Object(t_map), Value::Object(d_map)) = (target, defaults) {
        for (k, dv) in d_map {
            match t_map.get_mut(k) {
                Some(tv) => {
                    if dv.is_object() && tv.is_object() {
                        merge_missing(tv, dv);
                    }
                }
                None => {
                    t_map.insert(k.clone(), dv.clone());
                }
            }
        }
    }
}
