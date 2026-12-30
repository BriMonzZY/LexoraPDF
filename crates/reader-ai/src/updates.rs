//! Manual stable-release checks. This client never receives translation credentials.
use reqwest::{Client, StatusCode, header::ACCEPT};
use semver::Version;
use serde::Deserialize;
use std::time::Duration;

const LATEST: &str = "https://api.github.com/repos/BriMonzZY/LexoraPDF/releases/latest";
pub const RELEASE_PAGE: &str = "https://github.com/BriMonzZY/LexoraPDF/releases/latest";
const INVALID: &str = "无法识别 GitHub 返回的版本信息。";
const NETWORK: &str = "无法连接 GitHub，请检查网络后重试。";

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
}

fn newer_version(bytes: &[u8], current: &str) -> Result<Option<String>, &'static str> {
    let release: Release = serde_json::from_slice(bytes).map_err(|_| INVALID)?;
    let tag = release.tag_name.trim();
    let version =
        Version::parse(tag.strip_prefix(['v', 'V']).unwrap_or(tag)).map_err(|_| INVALID)?;
    if release.draft || release.prerelease || !version.pre.is_empty() {
        return Err(INVALID);
    }
    let current = Version::parse(current).map_err(|_| "无法识别当前版本。")?;
    Ok(version
        .cmp_precedence(&current)
        .is_gt()
        .then(|| version.to_string()))
}

fn network(error: reqwest::Error) -> &'static str {
    if error.is_timeout() {
        "检查更新超时，请稍后重试。"
    } else {
        NETWORK
    }
}

/// Returns the newer version, or None when the local version is already at least as new.
pub async fn check(current: &'static str) -> Result<Option<String>, &'static str> {
    let client = tokio::task::spawn_blocking(move || {
        Client::builder()
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(format!("LexoraPDF/{current}"))
            .connect_timeout(Duration::from_secs(8))
            .timeout(Duration::from_secs(15))
            .build()
    })
    .await
    .map_err(|_| NETWORK)?
    .map_err(network)?;
    let url = LATEST;
    #[cfg(feature = "ui-test")]
    let url = std::env::var("LEXORA_TEST_UPDATE_PORT")
        .ok()
        .and_then(|port| port.parse::<u16>().ok())
        .map(|port| format!("https://127.0.0.1:{port}/releases/latest"))
        .unwrap_or_else(|| url.to_owned());
    let mut response = client
        .get(url)
        .header(ACCEPT, "application/vnd.github+json")
        .send()
        .await
        .map_err(network)?;
    match response.status() {
        StatusCode::OK => {}
        StatusCode::FORBIDDEN | StatusCode::TOO_MANY_REQUESTS => {
            return Err("GitHub 限制了请求，请稍后重试。");
        }
        StatusCode::NOT_FOUND => return Err("未找到公开的正式版本。"),
        _ => return Err("暂时无法获取版本信息，请稍后重试。"),
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(network)? {
        if bytes.len() + chunk.len() > 1024 * 1024 {
            return Err(INVALID);
        }
        bytes.extend_from_slice(&chunk);
    }
    newer_version(&bytes, current)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str) -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({
            "tag_name": tag, "draft": false, "prerelease": false
        }))
        .unwrap()
    }

    #[test]
    fn compares_stable_releases_by_precedence() {
        assert_eq!(
            newer_version(&release("v0.10.0"), "0.9.9"),
            Ok(Some("0.10.0".into()))
        );
        assert_eq!(
            newer_version(&release("1.0.0"), "1.0.0-beta.1"),
            Ok(Some("1.0.0".into()))
        );
        for tag in ["v0.2.1", "0.2.1+build.8", "V0.1.9"] {
            assert_eq!(newer_version(&release(tag), "0.2.1"), Ok(None));
        }
    }

    #[test]
    fn rejects_invalid_or_unpublished_versions() {
        for bytes in [
            release("v1.2.3-rc.1"),
            release("not-a-tag"),
            br#"{"tag_name":"v1.0.0","draft":true,"prerelease":false}"#.to_vec(),
            br#"{"tag_name":"v1.0.0","draft":false,"prerelease":true}"#.to_vec(),
            br#"{"message":"error"}"#.to_vec(),
        ] {
            assert_eq!(newer_version(&bytes, "0.2.1"), Err(INVALID));
        }
    }
}
