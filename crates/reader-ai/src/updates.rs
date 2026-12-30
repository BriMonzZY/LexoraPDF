//! Manual stable-release updates. This client never receives translation credentials.
use reqwest::{
    Client, StatusCode, Url,
    header::{ACCEPT, LOCATION},
};
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::time::Duration;

const RELEASES: &str = "https://api.github.com/repos/BriMonzZY/LexoraPDF/releases";
pub const RELEASE_PAGE: &str = "https://github.com/BriMonzZY/LexoraPDF/releases/latest";
const INVALID: &str = "无法识别 GitHub 返回的版本信息。";
const NETWORK: &str = "无法连接 GitHub，请检查网络后重试。";
const MISSING: &str = "新版缺少可验证的 x64 更新包。";
const DOWNLOAD: &str = "更新包下载失败，请稍后重试。";
const CORRUPT: &str = "更新包校验失败，请重试。";
const MAX_PACKAGE: u64 = 96 * 1024 * 1024;

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    id: u64,
    name: String,
    size: u64,
    digest: Option<String>,
}

pub struct Package {
    pub version: String,
    pub bytes: Vec<u8>,
}

struct Download {
    id: u64,
    size: u64,
    sha256: [u8; 32],
}

fn newer_version(release: &Release, current: &str) -> Result<Option<String>, &'static str> {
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

fn select_asset(assets: &[Asset], version: &str) -> Result<Download, &'static str> {
    let versioned = format!("LexoraPDF_{version}_x64.zip");
    let mut candidates = assets
        .iter()
        .filter(|asset| asset.name == versioned || asset.name == "LexoraPDF-x64.zip");
    let asset = candidates.next().ok_or(MISSING)?;
    if candidates.next().is_some() || asset.id == 0 || !(1..=MAX_PACKAGE).contains(&asset.size) {
        return Err(MISSING);
    }
    let hex = asset
        .digest
        .as_deref()
        .and_then(|s| s.strip_prefix("sha256:"))
        .filter(|s| s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit()))
        .ok_or(MISSING)?;
    let mut sha256 = [0; 32];
    for (i, byte) in sha256.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).map_err(|_| MISSING)?;
    }
    Ok(Download {
        id: asset.id,
        size: asset.size,
        sha256,
    })
}

fn network(error: reqwest::Error) -> &'static str {
    if error.is_timeout() {
        "更新请求超时，请稍后重试。"
    } else {
        NETWORK
    }
}

fn asset_redirect(url: &Url) -> bool {
    url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && matches!(
            url.host_str(),
            Some("release-assets.githubusercontent.com" | "objects.githubusercontent.com")
        )
}

fn verify(asset: &Download, bytes: &[u8]) -> Result<(), &'static str> {
    if bytes.len() as u64 == asset.size && Sha256::digest(bytes).as_slice() == asset.sha256 {
        Ok(())
    } else {
        Err(CORRUPT)
    }
}

async fn download(
    client: &Client,
    base: &str,
    asset: Download,
    mut progress: impl FnMut(u8),
) -> Result<Vec<u8>, &'static str> {
    // Use the repository's asset endpoint, never a URL supplied by a release.
    let mut response = client
        .get(format!("{base}/assets/{}", asset.id))
        .header(ACCEPT, "application/octet-stream")
        .send()
        .await
        .map_err(network)?;
    if response.status() == StatusCode::FOUND {
        let url = response
            .headers()
            .get(LOCATION)
            .and_then(|header| header.to_str().ok())
            .and_then(|location| Url::parse(location).ok())
            .filter(asset_redirect)
            .ok_or(DOWNLOAD)?;
        response = client.get(url).send().await.map_err(network)?;
    }
    if response.status() != StatusCode::OK {
        return Err(DOWNLOAD);
    }
    if response
        .content_length()
        .is_some_and(|size| size != asset.size)
    {
        return Err(CORRUPT);
    }
    let mut bytes = Vec::with_capacity(asset.size as usize);
    let mut last = 0;
    while let Some(chunk) = response.chunk().await.map_err(network)? {
        if (bytes.len() + chunk.len()) as u64 > asset.size {
            return Err(CORRUPT);
        }
        bytes.extend_from_slice(&chunk);
        let percent = (bytes.len() as u64 * 100 / asset.size) as u8;
        if percent != last {
            progress(percent);
            last = percent;
        }
    }
    tokio::task::spawn_blocking(move || {
        verify(&asset, &bytes)?;
        Ok(bytes)
    })
    .await
    .map_err(|_| CORRUPT)?
}

/// Return only a newer, verified release. Progress includes the target version.
pub async fn check_and_download(
    current: &'static str,
    mut progress: impl FnMut(&str, u8),
) -> Result<Option<Package>, &'static str> {
    let client = tokio::task::spawn_blocking(move || {
        Client::builder()
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(format!("LexoraPDF/{current}"))
            .connect_timeout(Duration::from_secs(8))
            .read_timeout(Duration::from_secs(30))
            .timeout(Duration::from_secs(300))
            .build()
    })
    .await
    .map_err(|_| NETWORK)?
    .map_err(network)?;
    let base = RELEASES.to_owned();
    #[cfg(feature = "ui-test")]
    let base = std::env::var("LEXORA_TEST_UPDATE_PORT")
        .ok()
        .and_then(|port| port.parse::<u16>().ok())
        .map(|port| format!("https://127.0.0.1:{port}/releases"))
        .unwrap_or(base);
    let mut response = client
        .get(format!("{base}/latest"))
        .timeout(Duration::from_secs(15))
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
    let release: Release = serde_json::from_slice(&bytes).map_err(|_| INVALID)?;
    let Some(version) = newer_version(&release, current)? else {
        return Ok(None);
    };
    let asset = select_asset(&release.assets, &version)?;
    progress(&version, 0);
    let bytes = download(&client, &base, asset, |pct| progress(&version, pct)).await?;
    Ok(Some(Package { version, bytes }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str) -> Release {
        Release {
            tag_name: tag.into(),
            draft: false,
            prerelease: false,
            assets: vec![],
        }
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
        for item in [
            release("v1.2.3-rc.1"),
            release("not-a-tag"),
            Release {
                draft: true,
                ..release("v1.0.0")
            },
            Release {
                prerelease: true,
                ..release("v1.0.0")
            },
        ] {
            assert_eq!(newer_version(&item, "0.2.1"), Err(INVALID));
        }
        assert!(serde_json::from_slice::<Release>(br#"{"message":"error"}"#).is_err());
    }

    fn asset(name: &str) -> Asset {
        Asset {
            id: 9,
            name: name.into(),
            size: 3,
            digest: Some(
                "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".into(),
            ),
        }
    }

    #[test]
    fn selects_only_one_matching_x64_zip_with_bounded_size_and_hash() {
        for name in ["LexoraPDF_1.0.0_x64.zip", "LexoraPDF-x64.zip"] {
            let mut assets = [asset("LexoraPDF_1.0.0_x64_Setup.exe"), asset(name)];
            assets[0].id = 8;
            assert_eq!(select_asset(&assets, "1.0.0").unwrap().id, 9);
            assets[1].size = MAX_PACKAGE + 1;
            assert!(select_asset(&assets, "1.0.0").is_err());
            assets[1].size = 3;
            assets[1].digest = None;
            assert!(select_asset(&assets, "1.0.0").is_err());
            assets[1].digest = Some(format!("sha256:{}", "+a".repeat(32)));
            assert!(select_asset(&assets, "1.0.0").is_err());
        }
        assert!(select_asset(&[asset("LexoraPDF_1.1.0_x64.zip")], "1.0.0").is_err());
        assert!(
            select_asset(
                &[asset("LexoraPDF-x64.zip"), asset("LexoraPDF-x64.zip")],
                "1.0.0"
            )
            .is_err()
        );
    }

    #[test]
    fn rejects_changed_or_truncated_downloads_and_offsite_redirects() {
        let package = select_asset(&[asset("LexoraPDF-x64.zip")], "1.0.0").unwrap();
        assert_eq!(verify(&package, b"abc"), Ok(()));
        assert_eq!(verify(&package, b"ab"), Err(CORRUPT));
        assert_eq!(verify(&package, b"abd"), Err(CORRUPT));
        assert!(asset_redirect(
            &Url::parse("https://release-assets.githubusercontent.com/a?b=c").unwrap()
        ));
        for url in [
            "http://objects.githubusercontent.com/a",
            "https://objects.githubusercontent.com.evil.test/a",
            "https://example.org/",
            "https://objects.githubusercontent.com:8000/",
        ] {
            assert!(!asset_redirect(&Url::parse(url).unwrap()));
        }
    }
}
