use serde_json::{json, Value};
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use uuid::Uuid;

use crate::store::{
    AppStore, DISCORD_APP_ID, DISCORD_AUTHOR_URL, DISCORD_BUTTON_AUTHOR_LABEL,
    DISCORD_BUTTON_GITHUB_LABEL, GITHUB_REPO_URL,
};

const RPC_SMALL_ICON_PAUSE: &str =
    "https://raw.githubusercontent.com/izumimiamuragod-dev/YMbyMar/main/assets/rpc/pause.png";
/// Uploaded Discord Developer Portal Art Asset key (`1587249275585298706`) — instant, zero-proxy fallback!
const RPC_FALLBACK_LOGO_ASSET: &str = "ym_logo";

fn rpc_log(msg: &str) {
    let dir = crate::store::app_data_dir();
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("rpc.log");
    let truncate = std::fs::metadata(&path)
        .map(|m| m.len() > 32 * 1024)
        .unwrap_or(false);
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(truncate)
        .append(!truncate)
        .open(path)
    {
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let _ = writeln!(f, "[{ts}] {msg}");
    }
}

const OP_HANDSHAKE: u32 = 0;
const OP_FRAME: u32 = 1;
const OP_CLOSE: u32 = 2;
const OP_PING: u32 = 3;
const OP_PONG: u32 = 4;

enum RpcCommand {
    Update(Value),
    Clear,
}

struct PipeHandle {
    idx: u32,
    tx: Sender<Option<Value>>,
    alive: Arc<AtomicBool>,
    last_sent_ok: Arc<AtomicBool>,
}

pub struct DiscordRpc {
    tx: Sender<RpcCommand>,
}

impl DiscordRpc {
    pub fn new(store: Arc<AppStore>) -> Self {
        let (tx, rx) = mpsc::channel();
        thread::Builder::new()
            .name("discord-rpc".into())
            .spawn(move || run_rpc_coordinator(rx, store))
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
    for _ in 0..3 {
        match read_packet(pipe) {
            Ok((OP_FRAME, val)) => {
                if val.get("evt").and_then(|e| e.as_str()) == Some("READY") {
                    return true;
                }
            }
            Ok((OP_PING, val)) => {
                let _ = write_packet(pipe, OP_PONG, &val);
            }
            _ => return false,
        }
    }
    false
}

/// Send SET_ACTIVITY and drain Discord's reply (prevents named-pipe buffer stalls!)
/// Returns the `data.assets` object from Discord's ACK so we know if external images resolved.
fn send_and_ack(pipe: &mut File, activity: Option<&Value>) -> std::io::Result<(bool, Option<Value>)> {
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
    write_packet(pipe, OP_FRAME, &frame)?;

    // Read frames until we see our nonce reply (handle PING frames transparently)
    for _ in 0..4 {
        let (op, val) = read_packet(pipe)?;
        match op {
            OP_PING => {
                let _ = write_packet(pipe, OP_PONG, &val);
            }
            OP_CLOSE => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::ConnectionReset,
                    "Discord closed IPC",
                ));
            }
            OP_FRAME => {
                if val.get("nonce").and_then(|n| n.as_str()) == Some(nonce.as_str()) {
                    let is_err = val.get("evt").and_then(|e| e.as_str()) == Some("ERROR");
                    if is_err {
                        let msg = val
                            .get("data")
                            .and_then(|d| d.get("message"))
                            .and_then(|m| m.as_str())
                            .unwrap_or("unknown");
                        rpc_log(&format!("SET_ACTIVITY ERROR: {msg}"));
                        return Ok((false, None));
                    }
                    let assets = val
                        .get("data")
                        .and_then(|d| d.get("assets"))
                        .cloned();
                    return Ok((true, assets));
                }
            }
            _ => {}
        }
    }
    Ok((true, None))
}

/// Dedicated isolated worker thread for ONE Discord IPC pipe (`discord-ipc-{idx}`).
/// If this pipe hangs, stalls, or disconnects, NO other Discord pipe or coordinator thread is affected!
fn spawn_pipe_worker(
    idx: u32,
    client_id: String,
    initial_activity: Option<Value>,
) -> PipeHandle {
    let (tx, rx): (Sender<Option<Value>>, Receiver<Option<Value>>) = mpsc::channel();
    let alive = Arc::new(AtomicBool::new(true));
    let last_sent_ok = Arc::new(AtomicBool::new(false));
    let alive_c = alive.clone();
    let ok_c = last_sent_ok.clone();

    thread::Builder::new()
        .name(format!("discord-pipe-{idx}"))
        .spawn(move || {
            #[cfg(windows)]
            let pipe_opt = {
                let path = format!(r"\\?\pipe\discord-ipc-{idx}");
                OpenOptions::new().read(true).write(true).open(&path).ok()
            };
            #[cfg(not(windows))]
            let pipe_opt: Option<File> = None;

            let Some(mut pipe) = pipe_opt else {
                alive_c.store(false, Ordering::Release);
                return;
            };
            if !handshake(&mut pipe, &client_id) {
                rpc_log(&format!("pipe-{idx}: handshake failed"));
                alive_c.store(false, Ordering::Release);
                return;
            }
            rpc_log(&format!("pipe-{idx}: READY"));

            // NEVER echo `mp:external/...` back to Discord IPC (Discord strips it on re-send!).
            // Always send the raw HTTPS cover URL (or Developer Portal asset key `ym_logo`).
            let mut current_activity: Option<Value> = initial_activity;
            let mut retry_count: u8 = 0;
            let mut next_retry_at: Option<Instant> = None;
            let mut use_logo_fallback_once = false;
            let mut first_tick = current_activity.is_some();

            loop {
                if first_tick {
                    first_tick = false;
                } else {
                    let wait_dur = match next_retry_at {
                        Some(at) => at.saturating_duration_since(Instant::now()),
                        None => Duration::from_secs(30),
                    };

                    match rx.recv_timeout(wait_dur) {
                        Ok(act) => {
                            let mut latest = act;
                            while let Ok(next) = rx.try_recv() {
                                latest = next;
                            }
                            current_activity = latest;
                            retry_count = 0;
                            next_retry_at = None;
                            use_logo_fallback_once = false;
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) => {
                            if next_retry_at.is_some() {
                                next_retry_at = None;
                            } else {
                                continue;
                            }
                        }
                        Err(mpsc::RecvTimeoutError::Disconnected) => {
                            let _ = write_packet(&mut pipe, OP_CLOSE, &json!({}));
                            break;
                        }
                    }
                }

                // Always send raw HTTPS URL (or `ym_logo` fallback only if Discord's proxy failed it)
                let mut payload = current_activity.clone();
                let mut sent_large_raw: Option<String> = None;
                let mut sent_small_raw: Option<String> = None;
                if let Some(ref mut act) = payload {
                    if let Some(assets) = act.get_mut("assets").and_then(|a| a.as_object_mut()) {
                        if let Some(li) = assets
                            .get("large_image")
                            .and_then(|v| v.as_str())
                            .map(|s| s.to_string())
                        {
                            if li.starts_with("http") {
                                if use_logo_fallback_once {
                                    assets.insert("large_image".to_string(), json!(RPC_FALLBACK_LOGO_ASSET));
                                } else {
                                    sent_large_raw = Some(li);
                                }
                            }
                        }
                        if let Some(si) = assets
                            .get("small_image")
                            .and_then(|v| v.as_str())
                            .map(|s| s.to_string())
                        {
                            if si.starts_with("http") {
                                sent_small_raw = Some(si);
                            }
                        }
                    }
                }

                match send_and_ack(&mut pipe, payload.as_ref()) {
                    Ok((ack_ok, ack_assets)) => {
                        ok_c.store(ack_ok, Ordering::Release);
                        if !ack_ok {
                            continue;
                        }
                        let mut missing_large = false;
                        let mut missing_small = false;

                        if sent_large_raw.is_some() {
                            let has_mp = ack_assets
                                .as_ref()
                                .and_then(|a| a.get("large_image"))
                                .and_then(|v| v.as_str())
                                .map(|s| !s.is_empty())
                                .unwrap_or(false);
                            if !has_mp {
                                missing_large = true;
                            }
                        }
                        if sent_small_raw.is_some() {
                            let has_mp = ack_assets
                                .as_ref()
                                .and_then(|a| a.get("small_image"))
                                .and_then(|v| v.as_str())
                                .map(|s| !s.is_empty())
                                .unwrap_or(false);
                            if !has_mp {
                                missing_small = true;
                            }
                        }

                        if missing_large || missing_small {
                            rpc_log(&format!(
                                "pipe-{idx}: missing_large={missing_large} missing_small={missing_small} retry={retry_count}"
                            ));
                            if retry_count < 3 {
                                use_logo_fallback_once = missing_large && retry_count == 1;
                                let delay_ms = match retry_count {
                                    0 => 1400,
                                    1 => 1000,
                                    _ => 3000,
                                };
                                retry_count += 1;
                                next_retry_at = Some(Instant::now() + Duration::from_millis(delay_ms));
                            }
                        } else {
                            use_logo_fallback_once = false;
                            let det = payload
                                .as_ref()
                                .and_then(|p| p.get("details"))
                                .and_then(|d| d.as_str())
                                .unwrap_or("CLEAR");
                            let has_l = ack_assets
                                .as_ref()
                                .and_then(|a| a.get("large_image"))
                                .is_some();
                            let has_s = ack_assets
                                .as_ref()
                                .and_then(|a| a.get("small_image"))
                                .is_some();
                            rpc_log(&format!("pipe-{idx}: OK '{det}' large={has_l} small={has_s}"));
                        }
                    }
                    Err(e) => {
                        rpc_log(&format!("pipe-{idx}: IO ERR {e}"));
                        ok_c.store(false, Ordering::Release);
                        break;
                    }
                }
            }

            alive_c.store(false, Ordering::Release);
        })
        .ok();

    PipeHandle {
        idx,
        tx,
        alive,
        last_sent_ok,
    }
}

fn discover_pipe_indices() -> Vec<u32> {
    #[cfg(windows)]
    {
        let mut out = Vec::new();
        for i in 0..10u32 {
            let path = format!(r"\\?\pipe\discord-ipc-{i}");
            if std::path::Path::new(&path).exists() {
                out.push(i);
            }
        }
        out
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

fn extract_cover_uri(track: &Value) -> &str {
    track
        .get("coverUri")
        .or_else(|| track.get("ogImage"))
        .or_else(|| track.get("imageUrl"))
        .or_else(|| {
            track
                .get("albums")
                .and_then(|a| a.as_array())
                .and_then(|arr| arr.first())
                .and_then(|al| al.get("coverUri").or_else(|| al.get("ogImage")))
        })
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
        .unwrap_or("")
}

fn extract_track_key_and_cover(state: &Value) -> (String, String) {
    let Some(track) = state.get("track") else {
        return (String::new(), String::new());
    };
    let id = track
        .get("id")
        .and_then(|v| v.as_str())
        .or_else(|| track.get("realId").and_then(|v| v.as_str()))
        .unwrap_or("");
    let title = track.get("title").and_then(|v| v.as_str()).unwrap_or("");
    let cover = extract_cover_uri(track);
    (format!("{id}::{title}"), cover.to_string())
}

fn build_activity(
    state: &Value,
    store: &AppStore,
    fallback_cover: Option<&str>,
) -> Option<Value> {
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

    let raw_from_track = Some(extract_cover_uri(track)).filter(|s| !s.is_empty());

    let cover_raw = raw_from_track.or(fallback_cover).unwrap_or("");
    let large_image = if !cover_raw.is_empty() {
        let mut replaced = cover_raw.replace("%%", "400x400");
        // Normalize music-avatars host to canonical avatars.yandex.net so Discord shares one proxy cache
        replaced = replaced.replace("music-avatars.music.yandex.net", "avatars.yandex.net");
        if replaced.starts_with("http") {
            replaced
        } else {
            format!("https://{replaced}")
        }
    } else {
        // Instant Developer Portal asset fallback (`ym_logo`) — cover is NEVER blank!
        RPC_FALLBACK_LOGO_ASSET.to_string()
    };

    let status_display_type = store
        .get("modSettings.discordRPC.statusDisplayType")
        .as_u64()
        .unwrap_or(0);

    let mut activity = json!({
        "type": 2, // Listening to
        "status_display_type": status_display_type,
        "details": clamp_discord_str(&title),
        "state": if artists.is_empty() { Value::Null } else { json!(clamp_discord_str(&artists)) },
        "instance": false
    });

    if let Some(obj) = activity.as_object_mut() {
        let mut assets = serde_json::Map::new();
        assets.insert("large_image".to_string(), json!(large_image));
        let large_text = if show_album && !album_title.is_empty() && album_title != title {
            album_title
        } else {
            "Яндекс Музыка by:Maryf"
        };
        assets.insert("large_text".to_string(), json!(clamp_discord_str(large_text)));

        if show_small_icon {
            // Instant uploaded Developer Portal asset (`ym_logo`) when playing — ZERO cold-proxy drops!
            // Uses `play.png` / `pause.png` only as tooltip differentiation if needed, or `ym_logo` directly.
            let (icon_key, text) = if is_playing {
                (RPC_FALLBACK_LOGO_ASSET, "Играет • by:Maryf")
            } else {
                (RPC_SMALL_ICON_PAUSE, "Пауза • by:Maryf")
            };
            assets.insert("small_image".to_string(), json!(icon_key));
            assets.insert("small_text".to_string(), json!(text));
        }
        obj.insert("assets".to_string(), Value::Object(assets));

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

/// Compare two activities ignoring tiny timestamp drift (< 5s).
/// Prevents re-sending SET_ACTIVITY every 4 seconds during steady playback (which made Discord blink/drop covers)!
fn should_resend(prev: &Option<Value>, next: &Option<Value>) -> bool {
    match (prev, next) {
        (None, None) => false,
        (Some(_), None) | (None, Some(_)) => true,
        (Some(a), Some(b)) => {
            if a.get("details") != b.get("details")
                || a.get("state") != b.get("state")
                || a.get("type") != b.get("type")
                || a.get("status_display_type") != b.get("status_display_type")
                || a.get("assets") != b.get("assets")
                || a.get("buttons") != b.get("buttons")
            {
                return true;
            }
            let ts_a = a.get("timestamps");
            let ts_b = b.get("timestamps");
            match (ts_a, ts_b) {
                (None, None) => false,
                (Some(_), None) | (None, Some(_)) => true,
                (Some(ta), Some(tb)) => {
                    let sa = ta.get("start").and_then(|v| v.as_i64()).unwrap_or(0);
                    let sb = tb.get("start").and_then(|v| v.as_i64()).unwrap_or(0);
                    let ea = ta.get("end").and_then(|v| v.as_i64()).unwrap_or(0);
                    let eb = tb.get("end").and_then(|v| v.as_i64()).unwrap_or(0);
                    (sa - sb).abs() > 15 || (ea - eb).abs() > 15
                }
            }
        }
    }
}

fn run_rpc_coordinator(rx: Receiver<RpcCommand>, store: Arc<AppStore>) {
    let mut workers: Vec<PipeHandle> = Vec::new();
    let mut last_state: Option<Value> = None;
    let mut last_activity: Option<Value> = None;
    let mut last_good_cover: Option<(String, String)> = None;
    let mut last_sent_track_key = String::new();
    let mut last_sent_cover = String::new();
    let mut pending_track_key = String::new();
    let mut pending_track_since: Option<Instant> = None;
    let mut paused_since: Option<Instant> = None;
    let mut last_scan = Instant::now() - Duration::from_secs(60);

    loop {
        match rx.recv_timeout(Duration::from_millis(300)) {
            Ok(RpcCommand::Update(st)) => {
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
                    pending_track_since = None;
                    pending_track_key.clear();
                    last_activity = None;
                    for w in &workers {
                        let _ = w.tx.send(None);
                    }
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

                let (tk, cover) = extract_track_key_and_cover(&latest);
                if !tk.is_empty() && !cover.is_empty() {
                    last_good_cover = Some((tk.clone(), cover));
                }
                if !tk.is_empty() && tk != last_sent_track_key && tk != pending_track_key {
                    pending_track_key = tk;
                    pending_track_since = Some(Instant::now());
                }
                last_state = Some(latest);
            }
            Ok(RpcCommand::Clear) => {
                last_state = None;
                paused_since = None;
                pending_track_since = None;
                pending_track_key.clear();
                last_activity = None;
                for w in &workers {
                    let _ = w.tx.send(None);
                }
                continue;
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                workers.clear();
                return;
            }
        }

        // Prune any dead pipe workers (never blocks!)
        workers.retain(|w| w.alive.load(Ordering::Acquire));

        let enabled = store.get_bool("modSettings.discordRPC.enable", true);
        if !enabled {
            for w in workers.drain(..) {
                let _ = w.tx.send(None);
            }
            last_activity = None;
            continue;
        }

        let afk_min = store
            .get("modSettings.discordRPC.afkTimeout")
            .as_u64()
            .unwrap_or(1);
        let afk_expired = paused_since
            .map(|t| afk_min == 0 || t.elapsed() >= Duration::from_secs(afk_min * 60))
            .unwrap_or(false);

        // Hold rapid track switches briefly so stale coverUri from the previous track settles
        if let (Some(st), Some(since)) = (&last_state, pending_track_since) {
            if !afk_expired {
                let (tk, cover) = extract_track_key_and_cover(st);
                if tk != last_sent_track_key && !last_sent_track_key.is_empty() {
                    let cover_still_stale =
                        !cover.is_empty() && !last_sent_cover.is_empty() && cover == last_sent_cover;
                    let wait_ms = if cover_still_stale { 1100 } else { 400 };
                    if since.elapsed() < Duration::from_millis(wait_ms) {
                        continue;
                    }
                }
            }
        }

        let fallback_cover = last_state.as_ref().and_then(|st| {
            let (tk, _) = extract_track_key_and_cover(st);
            last_good_cover
                .as_ref()
                .filter(|(gtk, _)| !tk.is_empty() && gtk == &tk)
                .map(|(_, c)| c.as_str())
        });

        let activity = if afk_expired {
            None
        } else {
            last_state
                .as_ref()
                .and_then(|s| build_activity(s, &store, fallback_cover))
        };

        // Auto-discover & reconnect ALL open Discord IPC pipes (3s when empty, 5s otherwise!)
        let scan_interval = if workers.is_empty() { 3 } else { 5 };
        if last_state.is_some() && !afk_expired && last_scan.elapsed() >= Duration::from_secs(scan_interval) {
            last_scan = Instant::now();
            let client_id = store
                .get_str("modSettings.discordRPC.applicationIDForRPC")
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| DISCORD_APP_ID.to_string());
            for idx in discover_pipe_indices() {
                if workers.iter().any(|w| w.idx == idx) {
                    continue;
                }
                workers.push(spawn_pipe_worker(idx, client_id.clone(), activity.clone()));
            }
        }

        if should_resend(&last_activity, &activity) {
            for w in &workers {
                let _ = w.tx.send(activity.clone());
            }
            last_activity = activity;
            pending_track_since = None;
            if let Some(ref st) = last_state {
                let (tk, cover) = extract_track_key_and_cover(st);
                last_sent_track_key = tk;
                if !cover.is_empty() {
                    last_sent_cover = cover;
                }
            } else {
                last_sent_track_key.clear();
                last_sent_cover.clear();
            }
        }
        // Keep field read so compiler knows we track health cleanly
        let _any_ok = workers.iter().any(|w| w.last_sent_ok.load(Ordering::Acquire));
    }
}
