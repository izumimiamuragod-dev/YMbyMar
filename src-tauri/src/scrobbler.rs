use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::Arc;

use crate::store::AppStore;
use crate::win_sys::open_external_url;

const LASTFM_API_KEY: &str = "e6c5281b3221cb5d9b6684ec1a5f6f85";
const LASTFM_SHARED_SECRET: &str = "26d07c9512f9896cb37cdc868d1e27b9";
const LASTFM_BASE_URL: &str = "https://ws.audioscrobbler.com/2.0/";

fn sign_params(params: &BTreeMap<String, String>) -> String {
    let mut raw = String::new();
    for (k, v) in params {
        if k == "format" || k == "callback" {
            continue;
        }
        raw.push_str(k);
        raw.push_str(v);
    }
    raw.push_str(LASTFM_SHARED_SECRET);
    format!("{:x}", md5::compute(raw.as_bytes()))
}

pub struct LastFmScrobbler {
    store: Arc<AppStore>,
    last_now_playing_id: tokio::sync::Mutex<String>,
    last_scrobbled_id: tokio::sync::Mutex<String>,
}

impl LastFmScrobbler {
    pub fn new(store: Arc<AppStore>) -> Self {
        Self {
            store,
            last_now_playing_id: tokio::sync::Mutex::new(String::new()),
            last_scrobbled_id: tokio::sync::Mutex::new(String::new()),
        }
    }

    fn client(&self) -> &'static reqwest::Client {
        crate::store::shared_http_client()
    }

    /// Fast synchronous guard so `player_state_update` does NOT spawn an async Tokio task
    /// on every playback tick when Last.fm has nothing to send.
    pub fn needs_update(&self, state: &Value) -> bool {
        if !self.store.get_bool("modSettings.scrobblers.lastfm.enable", true) {
            return false;
        }
        if self
            .store
            .get_str("modSettings.scrobblers.lastfm.sessionKey")
            .is_none()
        {
            return false;
        }
        if !state
            .get("isPlaying")
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
        {
            return false;
        }
        let Some(track) = state.get("track") else {
            return false;
        };
        let title = track.get("title").and_then(|v| v.as_str()).unwrap_or("");
        let artist = track
            .get("artists")
            .and_then(|a| a.as_array())
            .and_then(|arr| arr.first())
            .and_then(|x| x.get("name"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        if title.is_empty() || artist.is_empty() {
            return false;
        }
        let track_id = track.get("id").and_then(|v| v.as_str()).unwrap_or("");
        let np_key = if !track_id.is_empty() {
            track_id.to_string()
        } else {
            format!("{artist}::{title}")
        };
        let np_changed = self
            .last_now_playing_id
            .try_lock()
            .map(|g| *g != np_key)
            .unwrap_or(false);
        if np_changed {
            return true;
        }
        if !track_id.is_empty() {
            let not_scrobbled = self
                .last_scrobbled_id
                .try_lock()
                .map(|g| *g != track_id)
                .unwrap_or(false);
            if not_scrobbled {
                let progress_sec = state
                    .get("progress")
                    .and_then(|p| p.get("position"))
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.0);
                let duration_sec = track
                    .get("durationMs")
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.0)
                    / 1000.0;
                if duration_sec >= 30.0
                    && (progress_sec >= duration_sec * 0.5 || progress_sec >= 240.0)
                {
                    return true;
                }
            }
        }
        false
    }

    pub async fn login(&self) -> Result<Value, String> {
        let mut params = BTreeMap::new();
        params.insert("method".to_string(), "auth.getToken".to_string());
        params.insert("api_key".to_string(), LASTFM_API_KEY.to_string());
        let sig = sign_params(&params);
        params.insert("api_sig".to_string(), sig);
        params.insert("format".to_string(), "json".to_string());

        let resp = self
            .client()
            .get(LASTFM_BASE_URL)
            .timeout(std::time::Duration::from_secs(12))
            .query(&params)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        let data: Value = resp.json().await.map_err(|e| e.to_string())?;
        let token = data
            .get("token")
            .and_then(|t| t.as_str())
            .ok_or_else(|| "Не удалось получить токен Last.fm".to_string())?
            .to_string();

        let auth_url = format!(
            "https://www.last.fm/api/auth/?api_key={LASTFM_API_KEY}&token={token}"
        );
        let _ = open_external_url(&auth_url);

        // Store pending token so get_session can complete after user clicks Allow
        self.store
            .set("modSettings.scrobblers.lastfm.pendingToken", json!(token));

        // Poll in background up to ~90s for authorization
        let store = self.store.clone();
        let tok = token.clone();
        tauri::async_runtime::spawn(async move {
            let client = crate::store::shared_http_client();
            for _ in 0..30 {
                tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                let mut sp = BTreeMap::new();
                sp.insert("method".to_string(), "auth.getSession".to_string());
                sp.insert("api_key".to_string(), LASTFM_API_KEY.to_string());
                sp.insert("token".to_string(), tok.clone());
                let sig = sign_params(&sp);
                sp.insert("api_sig".to_string(), sig);
                sp.insert("format".to_string(), "json".to_string());

                if let Ok(r) = client
                    .get(LASTFM_BASE_URL)
                    .timeout(std::time::Duration::from_secs(12))
                    .query(&sp)
                    .send()
                    .await
                {
                    if let Ok(j) = r.json::<Value>().await {
                        if let Some(session) = j.get("session") {
                            let sk = session.get("key").and_then(|k| k.as_str());
                            let name = session.get("name").and_then(|n| n.as_str());
                            if let (Some(sk), Some(name)) = (sk, name) {
                                store.set(
                                    "modSettings.scrobblers.lastfm.sessionKey",
                                    json!(sk),
                                );
                                store.set(
                                    "modSettings.scrobblers.lastfm.username",
                                    json!(name),
                                );
                                store.set(
                                    "modSettings.scrobblers.lastfm.pendingToken",
                                    Value::Null,
                                );
                                break;
                            }
                        }
                    }
                }
            }
        });

        Ok(json!({ "ok": true, "token": token }))
    }

    pub fn logout(&self) {
        self.store
            .set("modSettings.scrobblers.lastfm.sessionKey", Value::Null);
        self.store
            .set("modSettings.scrobblers.lastfm.username", Value::Null);
        if let Ok(mut g) = self.last_now_playing_id.try_lock() {
            g.clear();
        }
        if let Ok(mut g) = self.last_scrobbled_id.try_lock() {
            g.clear();
        }
    }

    pub async fn get_user(&self) -> Value {
        let username = self.store.get_str("modSettings.scrobblers.lastfm.username");
        let Some(user) = username else {
            return Value::Null;
        };
        let mut params = BTreeMap::new();
        params.insert("method".to_string(), "user.getInfo".to_string());
        params.insert("user".to_string(), user.clone());
        params.insert("api_key".to_string(), LASTFM_API_KEY.to_string());
        params.insert("format".to_string(), "json".to_string());
        if let Ok(r) = self
            .client()
            .get(LASTFM_BASE_URL)
            .timeout(std::time::Duration::from_secs(12))
            .query(&params)
            .send()
            .await
        {
            if let Ok(j) = r.json::<Value>().await {
                if let Some(u) = j.get("user") {
                    return u.clone();
                }
            }
        }
        json!({ "name": user })
    }

    pub async fn get_recent_track(&self, _limit: Option<u32>) -> Value {
        let username = self.store.get_str("modSettings.scrobblers.lastfm.username");
        let Some(user) = username else {
            return Value::Null;
        };
        let mut params = BTreeMap::new();
        params.insert("method".to_string(), "user.getRecentTracks".to_string());
        params.insert("user".to_string(), user);
        params.insert("api_key".to_string(), LASTFM_API_KEY.to_string());
        params.insert("limit".to_string(), "1".to_string());
        params.insert("format".to_string(), "json".to_string());
        if let Ok(r) = self
            .client()
            .get(LASTFM_BASE_URL)
            .timeout(std::time::Duration::from_secs(12))
            .query(&params)
            .send()
            .await
        {
            if let Ok(j) = r.json::<Value>().await {
                return j;
            }
        }
        Value::Null
    }

    pub async fn update_from_player_state(&self, state: &Value) {
        if !self.store.get_bool("modSettings.scrobblers.lastfm.enable", true) {
            return;
        }
        let Some(sk) = self
            .store
            .get_str("modSettings.scrobblers.lastfm.sessionKey")
        else {
            return;
        };
        if !state
            .get("isPlaying")
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
        {
            return;
        }
        let Some(track) = state.get("track") else {
            return;
        };
        let track_id = track
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let title = track.get("title").and_then(|v| v.as_str()).unwrap_or("");
        let artist = track
            .get("artists")
            .and_then(|a| a.as_array())
            .and_then(|arr| arr.first())
            .and_then(|x| x.get("name"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        if title.is_empty() || artist.is_empty() {
            return;
        }
        let album = track
            .get("albums")
            .and_then(|a| a.as_array())
            .and_then(|arr| arr.first())
            .and_then(|al| al.get("title"))
            .and_then(|v| v.as_str())
            .unwrap_or("");

        // Send Now Playing ONCE per track (avoids spamming Last.fm on every progress tick!)
        let np_key = if !track_id.is_empty() {
            track_id.clone()
        } else {
            format!("{artist}::{title}")
        };
        let should_send_np = {
            let mut last_np = self.last_now_playing_id.lock().await;
            if *last_np != np_key {
                *last_np = np_key;
                true
            } else {
                false
            }
        };
        if should_send_np {
            let mut np = BTreeMap::new();
            np.insert("method".to_string(), "track.updateNowPlaying".to_string());
            np.insert("api_key".to_string(), LASTFM_API_KEY.to_string());
            np.insert("sk".to_string(), sk.clone());
            np.insert("artist".to_string(), artist.to_string());
            np.insert("track".to_string(), title.to_string());
            if !album.is_empty() {
                np.insert("album".to_string(), album.to_string());
            }
            let sig = sign_params(&np);
            np.insert("api_sig".to_string(), sig);
            np.insert("format".to_string(), "json".to_string());
            let _ = self
                .client()
                .post(LASTFM_BASE_URL)
                .timeout(std::time::Duration::from_secs(12))
                .form(&np)
                .send()
                .await;
        }

        // Scrobble once per track
        let mut last_id = self.last_scrobbled_id.lock().await;
        if !track_id.is_empty() && *last_id != track_id {
            let progress_sec = state
                .get("progress")
                .and_then(|p| p.get("position"))
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
            let duration_sec = track
                .get("durationMs")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0)
                / 1000.0;
            if duration_sec >= 30.0 && (progress_sec >= duration_sec * 0.5 || progress_sec >= 240.0)
            {
                *last_id = track_id;
                drop(last_id);
                let ts = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                let mut sc = BTreeMap::new();
                sc.insert("method".to_string(), "track.scrobble".to_string());
                sc.insert("api_key".to_string(), LASTFM_API_KEY.to_string());
                sc.insert("sk".to_string(), sk);
                sc.insert("artist".to_string(), artist.to_string());
                sc.insert("track".to_string(), title.to_string());
                sc.insert("timestamp".to_string(), ts.to_string());
                if !album.is_empty() {
                    sc.insert("album".to_string(), album.to_string());
                }
                let sig = sign_params(&sc);
                sc.insert("api_sig".to_string(), sig);
                sc.insert("format".to_string(), "json".to_string());
                let _ = self
                    .client()
                    .post(LASTFM_BASE_URL)
                    .timeout(std::time::Duration::from_secs(12))
                    .form(&sc)
                    .send()
                    .await;
            }
        }
    }
}
