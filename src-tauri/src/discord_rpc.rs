use serde_json::{json, Value};
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use uuid::Uuid;

use crate::store::{
    AppStore, DISCORD_APP_ID, DISCORD_AUTHOR_URL, DISCORD_BUTTON_AUTHOR_LABEL,
    DISCORD_BUTTON_GITHUB_LABEL, GITHUB_REPO_URL,
};

const RPC_SMALL_ICON_PLAY: &str =
    "https://raw.githubusercontent.com/izumimiamuragod-dev/YMbyMar/main/assets/rpc/play.png";
const RPC_SMALL_ICON_PAUSE: &str =
    "https://raw.githubusercontent.com/izumimiamuragod-dev/YMbyMar/main/assets/rpc/pause.png";

const OP_HANDSHAKE: u32 = 0;
const OP_FRAME: u32 = 1;
const OP_CLOSE: u32 = 2;
const OP_PING: u32 = 3;
const OP_PONG: u32 = 4;

enum RpcCommand {
    Update(Value),
    Clear,
}

pub struct DiscordRpc {
    tx: Sender<RpcCommand>,
}

impl DiscordRpc {
    pub fn new(store: Arc<AppStore>) -> Self {
        let (tx, rx) = mpsc::channel();
        thread::Builder::new()
            .name("discord-rpc".into())
            .spawn(move || run_rpc_loop(rx, store))
            .ok();
        Self { tx }
    }

    pub fn update_player_state(&self, state: Value) {
        let _ = self.tx.send(RpcCommand::Update(state));
    }

    pub fn clear(&self) {
        let _ = self.tx.send(RpcCommand::Clear);
    }
}

fn clamp_discord_str(s: &str) -> String {
    let trimmed = s.trim();
    let count = trimmed.chars().count();
    if count == 0 {
        return String::new();
    }
    if count == 1 {
        return format!("{trimmed}\u{3164}");
    }
    if count > 128 {
        let mut out: String = trimmed.chars().take(127).collect();
        out.push('…');
        return out;
    }
    trimmed.to_string()
}

fn open_discord_pipe() -> Option<File> {
    #[cfg(windows)]
    {
        for i in 0..10 {
            let path = format!(r"\\?\pipe\discord-ipc-{i}");
            if let Ok(file) = OpenOptions::new().read(true).write(true).open(&path) {
                return Some(file);
            }
        }
        None
    }
    #[cfg(not(windows))]
    {
        None
    }
}

fn write_packet(pipe: &mut File, opcode: u32, payload: &Value) -> std::io::Result<()> {
    let body = serde_json::to_vec(payload)?;
    let len = body.len() as u32;
    let mut buf = Vec::with_capacity(8 + body.len());
    buf.extend_from_slice(&opcode.to_le_bytes());
    buf.extend_from_slice(&len.to_le_bytes());
    buf.extend_from_slice(&body);
    pipe.write_all(&buf)?;
    pipe.flush()
}

fn read_packet(pipe: &mut File) -> std::io::Result<(u32, Value)> {
    let mut header = [0u8; 8];
    pipe.read_exact(&mut header)?;
    let opcode = u32::from_le_bytes(header[0..4].try_into().unwrap());
    let len = u32::from_le_bytes(header[4..8].try_into().unwrap()) as usize;
    if len > 1024 * 1024 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "Discord IPC packet too large",
        ));
    }
    let mut body = vec![0u8; len];
    pipe.read_exact(&mut body)?;
    let val = serde_json::from_slice(&body).unwrap_or(Value::Null);
    Ok((opcode, val))
}

fn handshake(pipe: &mut File, client_id: &str) -> bool {
    let payload = json!({
        "v": 1,
        "client_id": client_id
    });
    if write_packet(pipe, OP_HANDSHAKE, &payload).is_err() {
        return false;
    }
    match read_packet(pipe) {
        Ok((OP_FRAME, val)) => val.get("evt").and_then(|e| e.as_str()) == Some("READY"),
        Ok((OP_PING, val)) => {
            let _ = write_packet(pipe, OP_PONG, &val);
            true
        }
        _ => false,
    }
}

fn send_set_activity(pipe: &mut File, activity: Option<Value>) -> std::io::Result<()> {
    let pid = std::process::id();
    let nonce = Uuid::new_v4().to_string();
    let args = match activity {
        Some(act) => json!({ "pid": pid, "activity": act }),
        None => json!({ "pid": pid }),
    };
    let frame = json!({
        "cmd": "SET_ACTIVITY",
        "args": args,
        "nonce": nonce
    });
    write_packet(pipe, OP_FRAME, &frame)
}

fn build_activity(state: &Value, store: &AppStore) -> Option<Value> {
    if !store.get_bool("modSettings.discordRPC.enable", true) {
        return None;
    }
    let track = state.get("track")?;
    let status = state
        .get("status")
        .and_then(|s| s.as_str())
        .unwrap_or_else(|| {
            if state
                .get("isPlaying")
                .and_then(|b| b.as_bool())
                .unwrap_or(false)
            {
                "playing"
            } else {
                "paused"
            }
        });

    if status.starts_with("loading") {
        return None;
    }

    let is_playing = status == "playing"
        || state
            .get("isPlaying")
            .and_then(|b| b.as_bool())
            .unwrap_or(false);

    let show_version = store.get_bool("modSettings.discordRPC.showVersion", true);
    let show_album = store.get_bool("modSettings.discordRPC.showAlbum", true);
    let show_small_icon = store.get_bool("modSettings.discordRPC.showSmallIcon", true);
    let show_buttons = store.get_bool("modSettings.discordRPC.showButtons", true);
    let show_author_btn = store.get_bool("modSettings.discordRPC.showAuthorButton", true);
    let show_github_btn = store.get_bool("modSettings.discordRPC.showGitHubButton", true);

    let mut title = track
        .get("title")
        .and_then(|t| t.as_str())
        .unwrap_or("")
        .to_string();
    if title.is_empty() {
        return None;
    }
    if show_version {
        if let Some(ver) = track.get("version").and_then(|v| v.as_str()) {
            if !ver.is_empty() {
                title = format!("{title} ({ver})");
            }
        }
    }

    let artists = track
        .get("artists")
        .and_then(|a| a.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.get("name").and_then(|n| n.as_str()))
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default();

    let album_title = track
        .get("albums")
        .and_then(|a| a.as_array())
        .and_then(|arr| arr.first())
        .and_then(|al| al.get("title"))
        .and_then(|t| t.as_str())
        .unwrap_or("");

    let cover_raw = track
        .get("coverUri")
        .or_else(|| track.get("imageUrl"))
        .and_then(|c| c.as_str())
        .unwrap_or("");
    let large_image = if !cover_raw.is_empty() {
        let replaced = cover_raw.replace("%%", "400x400");
        if replaced.starts_with("http") {
            Some(replaced)
        } else {
            Some(format!("https://{replaced}"))
        }
    } else {
        None
    };

    let mut activity = json!({
        "type": 2, // Listening to
        "details": clamp_discord_str(&title),
        "state": if artists.is_empty() { Value::Null } else { json!(clamp_discord_str(&artists)) },
        "instance": false
    });

    if let Some(obj) = activity.as_object_mut() {
        let mut assets = serde_json::Map::new();
        if let Some(img) = large_image {
            assets.insert("large_image".to_string(), json!(img));
        }
        if show_album && !album_title.is_empty() && album_title != title {
            assets.insert("large_text".to_string(), json!(clamp_discord_str(album_title)));
        }
        if show_small_icon {
            let (icon_url, text) = if is_playing {
                (RPC_SMALL_ICON_PLAY, "Играет • by:Maryf")
            } else {
                (RPC_SMALL_ICON_PAUSE, "Пауза • by:Maryf")
            };
            assets.insert("small_image".to_string(), json!(icon_url));
            assets.insert("small_text".to_string(), json!(text));
        }
        if !assets.is_empty() {
            obj.insert("assets".to_string(), Value::Object(assets));
        }

        // Progress timestamps when playing
        if is_playing {
            let is_generative = track
                .get("id")
                .and_then(|i| i.as_str())
                .map(|s| s.starts_with("generative"))
                .unwrap_or(false);
            let pos_sec = state
                .get("progress")
                .and_then(|p| p.get("position"))
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
            let dur_ms = track
                .get("durationMs")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
            let now_ms = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_millis() as i64)
                .unwrap_or(0);
            let start_ms = now_ms - (pos_sec * 1000.0) as i64;
            let mut ts = serde_json::Map::new();
            ts.insert("start".to_string(), json!(start_ms / 1000));
            if !is_generative && dur_ms > 0.0 {
                ts.insert("end".to_string(), json!((start_ms + dur_ms as i64) / 1000));
            }
            obj.insert("timestamps".to_string(), Value::Object(ts));
        }

        // Maryf custom Discord buttons (max 2 allowed by Discord)
        if show_buttons {
            let mut buttons = Vec::with_capacity(2);
            if show_author_btn {
                buttons.push(json!({
                    "label": DISCORD_BUTTON_AUTHOR_LABEL,
                    "url": DISCORD_AUTHOR_URL
                }));
            }
            if show_github_btn {
                buttons.push(json!({
                    "label": DISCORD_BUTTON_GITHUB_LABEL,
                    "url": GITHUB_REPO_URL
                }));
            }
            if !buttons.is_empty() {
                obj.insert("buttons".to_string(), Value::Array(buttons));
            }
        }
    }

    Some(activity)
}

fn activity_signature(act: &Option<Value>) -> String {
    match act {
        None => "NONE".to_string(),
        Some(v) => {
            let mut clone = v.clone();
            if let Some(obj) = clone.as_object_mut() {
                if let Some(ts) = obj.get_mut("timestamps").and_then(|t| t.as_object_mut()) {
                    // Bucket timestamps to 4s windows to avoid spamming Discord RPC
                    if let Some(s) = ts.get("start").and_then(|x| x.as_i64()) {
                        ts.insert("start".to_string(), json!(s / 4));
                    }
                    if let Some(e) = ts.get("end").and_then(|x| x.as_i64()) {
                        ts.insert("end".to_string(), json!(e / 4));
                    }
                }
            }
            serde_json::to_string(&clone).unwrap_or_default()
        }
    }
}

fn run_rpc_loop(rx: Receiver<RpcCommand>, store: Arc<AppStore>) {
    let mut pipe: Option<File> = None;
    let mut last_state: Option<Value> = None;
    let mut last_sig = String::new();
    let mut last_send = Instant::now() - Duration::from_secs(10);
    let mut last_reconnect_try = Instant::now() - Duration::from_secs(60);
    let mut paused_since: Option<Instant> = None;

    loop {
        match rx.recv_timeout(Duration::from_millis(1200)) {
            Ok(RpcCommand::Update(st)) => {
                // Drain queued updates to keep only the freshest state
                let mut latest = st;
                let mut cleared = false;
                while let Ok(next) = rx.try_recv() {
                    match next {
                        RpcCommand::Update(s) => latest = s,
                        RpcCommand::Clear => cleared = true,
                    }
                }
                if cleared {
                    last_state = None;
                    paused_since = None;
                    if let Some(ref mut p) = pipe {
                        if send_set_activity(p, None).is_err() {
                            pipe = None;
                        }
                    }
                    last_sig.clear();
                    continue;
                }
                let is_playing = latest
                    .get("isPlaying")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false)
                    || latest.get("status").and_then(|v| v.as_str()) == Some("playing");
                if is_playing {
                    paused_since = None;
                } else if paused_since.is_none() {
                    paused_since = Some(Instant::now());
                }
                last_state = Some(latest);
            }
            Ok(RpcCommand::Clear) => {
                last_state = None;
                paused_since = None;
                if let Some(ref mut p) = pipe {
                    let _ = send_set_activity(p, None);
                }
                last_sig.clear();
                continue;
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                if let Some(ref mut p) = pipe {
                    let _ = write_packet(p, OP_CLOSE, &json!({}));
                }
                return;
            }
        }

        // Check AFK pause timeout
        let afk_min = store
            .get("modSettings.discordRPC.afkTimeout")
            .as_u64()
            .unwrap_or(1);
        let afk_expired = paused_since
            .map(|t| afk_min == 0 || t.elapsed() >= Duration::from_secs(afk_min * 60))
            .unwrap_or(false);

        if !store.get_bool("modSettings.discordRPC.enable", true) {
            if let Some(ref mut p) = pipe {
                let _ = send_set_activity(p, None);
                let _ = write_packet(p, OP_CLOSE, &json!({}));
            }
            pipe = None;
            last_sig.clear();
            continue;
        }

        // Reconnect lazily if we have a track and pipe is down
        let reconnect_sec = store
            .get("modSettings.discordRPC.reconnectInterval")
            .as_u64()
            .unwrap_or(15)
            .max(5);
        if pipe.is_none()
            && last_state.is_some()
            && !afk_expired
            && last_reconnect_try.elapsed() >= Duration::from_secs(reconnect_sec)
        {
            last_reconnect_try = Instant::now();
            if let Some(mut new_pipe) = open_discord_pipe() {
                let client_id = store
                    .get_str("modSettings.discordRPC.applicationIDForRPC")
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| DISCORD_APP_ID.to_string());
                if handshake(&mut new_pipe, &client_id) {
                    pipe = Some(new_pipe);
                    last_sig.clear();
                }
            }
        }

        let Some(ref mut active_pipe) = pipe else {
            continue;
        };

        let activity = if afk_expired {
            None
        } else {
            last_state.as_ref().and_then(|s| build_activity(s, &store))
        };

        let sig = activity_signature(&activity);
        if sig != last_sig && last_send.elapsed() >= Duration::from_millis(1800) {
            if send_set_activity(active_pipe, activity).is_ok() {
                last_sig = sig;
                last_send = Instant::now();
            } else {
                pipe = None;
                last_sig.clear();
            }
        }
    }
}
