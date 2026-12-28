use semver::Version;
use serde::Serialize;
use serde_json::Value;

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
}

fn parse_version(raw: &str) -> Option<Version> {
    let cleaned = raw.trim().trim_start_matches(['v', 'V']);
    Version::parse(cleaned).ok().or_else(|| {
        // Fallback for two-part versions like "1.2" -> "1.2.0"
        let parts: Vec<&str> = cleaned.split('.').collect();
        if parts.len() == 2 {
            Version::parse(&format!("{}.{}.0", parts[0], parts[1])).ok()
        } else {
            None
        }
    })
}

/// Check GitHub Releases (NO auto-download, NO auto-install!).
/// Silently returns `available: false` if the repo isn't published yet or user is offline.
pub async fn check_for_updates() -> UpdateInfo {
    let fallback = UpdateInfo {
        available: false,
        current_version: MOD_VERSION.to_string(),
        latest_version: MOD_VERSION.to_string(),
        release_name: String::new(),
        body: String::new(),
        html_url: GITHUB_REPO_URL.to_string(),
    };

    let client = match reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(8))
        .user_agent(format!("YandexMusicByMaryf/{MOD_VERSION}"))
        .build()
    {
        Ok(c) => c,
        Err(_) => return fallback,
    };

    let resp = match client
        .get(GITHUB_API_LATEST)
        .header("Accept", "application/vnd.github+json")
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
        .take(500)
        .collect();
    let html_url = json
        .get("html_url")
        .and_then(|v| v.as_str())
        .unwrap_or(GITHUB_REPO_URL)
        .to_string();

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
    }
}
