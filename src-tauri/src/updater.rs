use semver::Version;
use serde::Serialize;
use serde_json::{json, Value};
use std::io::Write;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

use crate::store::{GITHUB_API_LATEST, GITHUB_REPO_URL, MOD_VERSION};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub available: bool,
    pub current_version: String,
    pub latest_version: String,
    pub release_name: String,
    pub body: String,
    pub html_url: String,
    pub download_url: String,
    pub asset_size: u64,
}

fn parse_version(raw: &str) -> Option<Version> {
    let cleaned = raw.trim().trim_start_matches(['v', 'V']);
    Version::parse(cleaned).ok().or_else(|| {
        let parts: Vec<&str> = cleaned.split('.').collect();
        if parts.len() == 2 {
            Version::parse(&format!("{}.{}.0", parts[0], parts[1])).ok()
        } else {
            None
        }
    })
}

/// Check GitHub Releases (non-blocking, returns release notes + direct `.exe` asset URL).
pub async fn check_for_updates() -> UpdateInfo {
    let fallback = UpdateInfo {
        available: false,
        current_version: MOD_VERSION.to_string(),
        latest_version: MOD_VERSION.to_string(),
        release_name: String::new(),
        body: String::new(),
        html_url: GITHUB_REPO_URL.to_string(),
        download_url: String::new(),
        asset_size: 0,
    };

    let client = crate::store::shared_http_client();

    let resp = match client
        .get(GITHUB_API_LATEST)
        .timeout(Duration::from_secs(8))
        .header("Accept", "application/vnd.github+json")
        .header("User-Agent", format!("YandexMusicByMaryf/{MOD_VERSION}"))
        .send()
        .await
    {
        Ok(r) if r.status().is_success() => r,
        _ => return fallback,
    };

    let json: Value = match resp.json().await {
        Ok(j) => j,
        Err(_) => return fallback,
    };

    let tag = json
        .get("tag_name")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let release_name = json
        .get("name")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(&tag)
        .to_string();
    let body = json
        .get("body")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .chars()
        .take(1500)
        .collect();
    let html_url = json
        .get("html_url")
        .and_then(|v| v.as_str())
        .unwrap_or(GITHUB_REPO_URL)
        .to_string();

    // Find standalone YMbyMar.exe asset (prefer exact name, fallback to any .exe asset)
    let mut download_url = String::new();
    let mut asset_size = 0u64;
    if let Some(assets) = json.get("assets").and_then(|a| a.as_array()) {
        for pass in 0..2 {
            for asset in assets {
                let name = asset.get("name").and_then(|n| n.as_str()).unwrap_or("");
                let matched = if pass == 0 {
                    name.eq_ignore_ascii_case("YMbyMar.exe")
                } else {
                    name.to_ascii_lowercase().ends_with(".exe")
                };
                if matched {
                    if let Some(u) = asset.get("browser_download_url").and_then(|v| v.as_str()) {
                        if u.starts_with("https://github.com/izumimiamuragod-dev/YMbyMar/releases/download/") {
                            download_url = u.to_string();
                            asset_size = asset.get("size").and_then(|s| s.as_u64()).unwrap_or(0);
                            break;
                        }
                    }
                }
            }
            if !download_url.is_empty() {
                break;
            }
        }
    }

    let current = parse_version(MOD_VERSION);
    let latest = parse_version(&tag);
    let is_newer = match (current, latest) {
        (Some(c), Some(l)) => l > c,
        _ => false,
    };

    UpdateInfo {
        available: is_newer,
        current_version: MOD_VERSION.to_string(),
        latest_version: tag.trim_start_matches(['v', 'V']).to_string(),
        release_name,
        body,
        html_url,
        download_url,
        asset_size,
    }
}

/// Download the verified GitHub Release `YMbyMar.exe`, replace the current binary after exit,
/// delete any old YMbyMar Desktop shortcut, create a fresh shortcut pointing to the updated exe
/// with its embedded orange icon, and relaunch!
pub async fn download_and_install_update(
    app: AppHandle,
    download_url: String,
) -> Result<(), String> {
    if !download_url.starts_with("https://github.com/izumimiamuragod-dev/YMbyMar/releases/download/")
    {
        return Err("Небезопасная ссылка на обновление".to_string());
    }

    let current_exe = std::env::current_exe().map_err(|e| format!("current_exe: {e}"))?;
    let temp_dir = std::env::temp_dir();
    let new_exe_path = temp_dir.join("YMbyMar-update.exe");
    let script_path = temp_dir.join("ym-maryf-apply-update.ps1");

    let _ = app.emit_to(
        "main",
        "maryf:update-progress",
        json!({ "stage": "downloading", "percent": 0, "downloaded": 0, "total": 0 }),
    );

    let client = crate::store::shared_http_client();
    let mut resp = client
        .get(&download_url)
        .timeout(Duration::from_secs(180))
        .header("User-Agent", format!("YandexMusicByMaryf/{MOD_VERSION}"))
        .send()
        .await
        .map_err(|e| format!("Ошибка загрузки: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("GitHub вернул HTTP {}", resp.status()));
    }

    let total = resp.content_length().unwrap_or(0);
    let mut file =
        std::fs::File::create(&new_exe_path).map_err(|e| format!("Не удалось создать temp: {e}"))?;
    let mut downloaded: u64 = 0;
    let mut last_emit = Instant::now() - Duration::from_secs(1);
    let mut first_two: [u8; 2] = [0, 0];
    let mut captured = 0usize;

    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| format!("Ошибка чтения потока: {e}"))?
    {
        if captured < 2 {
            for &b in chunk.iter().take(2 - captured) {
                first_two[captured] = b;
                captured += 1;
            }
        }
        file.write_all(&chunk)
            .map_err(|e| format!("Ошибка записи: {e}"))?;
        downloaded += chunk.len() as u64;

        if last_emit.elapsed() >= Duration::from_millis(150) {
            last_emit = Instant::now();
            let pct = if total > 0 {
                ((downloaded as f64 / total as f64) * 100.0).round().min(99.0) as u32
            } else {
                0
            };
            let _ = app.emit_to(
                "main",
                "maryf:update-progress",
                json!({
                    "stage": "downloading",
                    "percent": pct,
                    "downloaded": downloaded,
                    "total": total
                }),
            );
        }
    }
    file.flush().map_err(|e| format!("flush: {e}"))?;
    drop(file);

    // Sanity check: must be a valid Windows PE executable > 1 MB
    if downloaded < 1_000_000 || &first_two != b"MZ" {
        let _ = std::fs::remove_file(&new_exe_path);
        return Err("Скачанный файл повреждён или не является .exe".to_string());
    }

    let _ = app.emit_to(
        "main",
        "maryf:update-progress",
        json!({ "stage": "installing", "percent": 100, "downloaded": downloaded, "total": downloaded }),
    );

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;

        let pid = std::process::id();
        let target_esc = current_exe.to_string_lossy().replace('\'', "''");
        let new_esc = new_exe_path.to_string_lossy().replace('\'', "''");
        let workdir_esc = current_exe
            .parent()
            .map(|p| p.to_string_lossy().replace('\'', "''"))
            .unwrap_or_default();

        // Write UTF-8 with BOM so Windows PowerShell 5.1 parses Cyrillic shortcut names accurately!
        let ps_script = format!(
            "$ErrorActionPreference = 'SilentlyContinue'\r\n\
$oldPid = {pid}\r\n\
$target = '{target_esc}'\r\n\
$newFile = '{new_esc}'\r\n\
$workDir = '{workdir_esc}'\r\n\
for ($i = 0; $i -lt 60; $i++) {{\r\n\
  if (-not (Get-Process -Id $oldPid -ErrorAction SilentlyContinue)) {{ break }}\r\n\
  Start-Sleep -Milliseconds 350\r\n\
}}\r\n\
$copied = $false\r\n\
for ($i = 0; $i -lt 25; $i++) {{\r\n\
  try {{\r\n\
    Copy-Item -LiteralPath $newFile -Destination $target -Force -ErrorAction Stop\r\n\
    $copied = $true\r\n\
    break\r\n\
  }} catch {{\r\n\
    Start-Sleep -Milliseconds 400\r\n\
  }}\r\n\
}}\r\n\
if ($copied) {{\r\n\
  $desktop = [Environment]::GetFolderPath('Desktop')\r\n\
  $oldPatterns = @('Яндекс Музыка by Maryf*.lnk', 'Яндекс Музыка by:Maryf*.lnk', 'YMbyMar*.lnk')\r\n\
  foreach ($pat in $oldPatterns) {{\r\n\
    Get-ChildItem -LiteralPath $desktop -Filter $pat -ErrorAction SilentlyContinue | Remove-Item -Force -ErrorAction SilentlyContinue\r\n\
  }}\r\n\
  $wsh = New-Object -ComObject WScript.Shell\r\n\
  $lnkPath = Join-Path $desktop 'Яндекс Музыка by Maryf.lnk'\r\n\
  $sc = $wsh.CreateShortcut($lnkPath)\r\n\
  $sc.TargetPath = $target\r\n\
  if ($workDir) {{ $sc.WorkingDirectory = $workDir }}\r\n\
  $sc.IconLocation = \"$target,0\"\r\n\
  $sc.Description = 'Яндекс Музыка by:Maryf'\r\n\
  $sc.Save()\r\n\
  Start-Process -FilePath $target\r\n\
}}\r\n\
Remove-Item -LiteralPath $newFile -Force -ErrorAction SilentlyContinue\r\n\
Remove-Item -LiteralPath $PSCommandPath -Force -ErrorAction SilentlyContinue\r\n"
        );

        let mut bom_bytes = vec![0xEFu8, 0xBB, 0xBF];
        bom_bytes.extend_from_slice(ps_script.as_bytes());
        std::fs::write(&script_path, bom_bytes)
            .map_err(|e| format!("Не удалось записать скрипт обновления: {e}"))?;

        std::process::Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-WindowStyle",
                "Hidden",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
                &script_path.to_string_lossy(),
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| format!("Не удалось запустить установщик: {e}"))?;
    }

    // Flush config & clear Discord RPC cleanly before exiting for replacement
    if let Some(st) = app.try_state::<crate::commands::AppState>() {
        st.store.flush_if_dirty();
        st.rpc.clear();
    }
    tokio::time::sleep(Duration::from_millis(250)).await;
    app.exit(0);
    Ok(())
}
