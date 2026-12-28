use aes::cipher::{KeyIvInit, StreamCipher};
use id3::frame::{Picture, PictureType};
use id3::{Tag, TagLike, Version};
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;

use crate::win_sys::default_download_dir;

type Aes128Ctr = ctr::Ctr128BE<aes::Aes128>;

fn sanitize_filename(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    cleaned.trim().chars().take(180).collect()
}

/// Download a track, natively decrypt AES-128-CTR (`encraw`) if needed,
/// and embed ID3v2.3 metadata + cover art for MP3 files — zero Node.js/sharp needed!
pub async fn download_track(
    download_info: Value,
    track_meta: Value,
    custom_download_path: Option<String>,
    download_cover: bool,
) -> Value {
    let folder = custom_download_path
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(default_download_dir);

    if let Err(e) = fs::create_dir_all(&folder) {
        return json!({ "error": format!("Не удалось создать папку: {e}") });
    }

    let artists = track_meta
        .get("artists")
        .and_then(|a| a.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.get("name").and_then(|n| n.as_str()))
                .collect::<Vec<_>>()
                .join(", ")
        })
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Unknown Artist".to_string());

    let title = track_meta
        .get("title")
        .and_then(|t| t.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("Unknown Track")
        .to_string();

    let album = track_meta
        .get("albums")
        .and_then(|a| a.as_array())
        .and_then(|arr| arr.first())
        .and_then(|al| al.get("title"))
        .and_then(|t| t.as_str())
        .unwrap_or("")
        .to_string();

    let codec = download_info
        .get("codec")
        .and_then(|c| c.as_str())
        .unwrap_or("mp3");

    let ext = if codec.contains("flac") {
        "flac"
    } else if codec.contains("mp3") {
        "mp3"
    } else {
        "m4a"
    };

    let filename = sanitize_filename(&format!("{artists} - {title}"));
    let file_path = folder.join(format!("{filename}.{ext}"));

    if file_path.exists() {
        return json!({
            "success": true,
            "path": file_path.to_string_lossy(),
            "skipped": true
        });
    }

    let download_url = download_info
        .get("downloadURL")
        .or_else(|| download_info.get("url"))
        .and_then(|u| u.as_str());

    let Some(url) = download_url.filter(|u| u.starts_with("http://") || u.starts_with("https://")) else {
        return json!({ "error": "Некорректная или пустая ссылка для скачивания" });
    };

    let client = match reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(60))
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) YandexMusicByMaryf/1.0")
        .build()
    {
        Ok(c) => c,
        Err(e) => return json!({ "error": e.to_string() }),
    };

    let resp = match client.get(url).send().await {
        Ok(r) if r.status().is_success() => r,
        Ok(r) => return json!({ "error": format!("HTTP {}", r.status()) }),
        Err(e) => return json!({ "error": e.to_string() }),
    };

    let mut data = match resp.bytes().await {
        Ok(b) => b.to_vec(),
        Err(e) => return json!({ "error": e.to_string() }),
    };

    // Decrypt encraw with hardware-accelerated AES-128-CTR
    let transport = download_info
        .get("transport")
        .and_then(|t| t.as_str())
        .unwrap_or("");
    if transport == "encraw" {
        let Some(key_hex) = download_info
            .get("key")
            .and_then(|k| k.as_str())
            .filter(|k| !k.trim().is_empty())
        else {
            return json!({ "error": "Отсутствует ключ расшифровки AES-CTR" });
        };
        match hex::decode(key_hex) {
            Ok(key_bytes) if key_bytes.len() == 16 => {
                let iv = [0u8; 16];
                if let Ok(mut cipher) = Aes128Ctr::new_from_slices(&key_bytes, &iv) {
                    cipher.apply_keystream(&mut data);
                } else {
                    return json!({ "error": "Ошибка инициализации AES-CTR" });
                }
            }
            _ => {
                return json!({ "error": "Некорректный ключ расшифровки AES-CTR" });
            }
        }
    }

    if let Err(e) = fs::write(&file_path, &data) {
        return json!({ "error": format!("Ошибка записи файла: {e}") });
    }

    // Write ID3v2.3 tags & optional cover art for MP3 files
    if ext == "mp3" {
        let mut tag = Tag::new();
        tag.set_title(&title);
        tag.set_artist(&artists);
        if !album.is_empty() {
            tag.set_album(&album);
        }

        if download_cover {
            let cover_uri = track_meta
                .get("coverUri")
                .or_else(|| track_meta.get("ogImage"))
                .and_then(|c| c.as_str());
            if let Some(uri) = cover_uri {
                let cover_url = if uri.starts_with("http") {
                    uri.replace("%%", "600x600")
                } else {
                    format!("https://{}", uri.replace("%%", "600x600"))
                };
                if let Ok(img_resp) = client.get(&cover_url).send().await {
                    if img_resp.status().is_success() {
                        if let Ok(img_bytes) = img_resp.bytes().await {
                            tag.add_frame(Picture {
                                mime_type: "image/jpeg".to_string(),
                                picture_type: PictureType::CoverFront,
                                description: "Cover".to_string(),
                                data: img_bytes.to_vec(),
                            });
                        }
                    }
                }
            }
        }

        if let Err(e) = tag.write_to_path(&file_path, Version::Id3v23) {
            eprintln!("[downloader] ID3 write warning: {e}");
        }
    }

    json!({
        "success": true,
        "path": file_path.to_string_lossy(),
        "skipped": false
    })
}
