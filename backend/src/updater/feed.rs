//! Which version is the newest, and where its setup is.
use std::time::Duration;
use semver::Version;
use serde::Deserialize;
use super::{ASSET_NAME, GITHUB_REPO, USER_AGENT, log};
use crate::download::{self, parse_sha256_digest};

/// Update feed on the R2 bucket behind downloads.thomast.uk. It is a file of
/// its own: the old Electron app reads `latest.yml` from the same bucket, and
/// that is left alone.
pub const UPDATE_FEED: &str = "https://downloads.thomast.uk/latest.json";
/// Setups are only ever downloaded from these two places: the update bucket
/// and this repository's own releases (not any GitHub repository).
const DOWNLOAD_PREFIXES: [&str; 2] = [
    "https://downloads.thomast.uk/",
    "https://github.com/thomasthanos/MYLE/releases/download/",
];
const CHECK_TIMEOUT: Duration = Duration::from_secs(8);

/// A version newer than the running one, with a setup that may be installed.
/// It never leaves Rust: a page can only say "install it", so nothing it says
/// points the updater at another file.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Found {
    pub version: Version,
    pub url: String,
    pub size: u64,
    /// Lowercase hex.
    pub sha256: String,
}
/// `latest.json` on R2, written by `release.yml`.
#[derive(Debug, Deserialize)]
struct Feed {
    version: String,
    installer: FeedInstaller,
}
#[derive(Debug, Deserialize)]
struct FeedInstaller {
    url: String,
    size: u64,
    /// Lowercase hex.
    sha256: String,
}
#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    assets: Vec<GhAsset>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
}
#[derive(Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
    size: u64,
    #[serde(default)]
    digest: Option<String>,
}

/// The newest version, when it is newer than `current`.
pub(super) async fn newest(current: &Version) -> Result<Option<Found>, String> {
    #[cfg(debug_assertions)]
    if let Some(mode) = super::demo::mode() {
        return super::demo::newest(&mode).await;
    }
    let client = download::http_client(USER_AGENT)?;
    // R2 first: no rate limit, unlike GitHub's 60 anonymous calls an hour per address. GitHub is the fallback while the feed is unreachable or broken.
    match from_feed(&client, current).await {
        Ok(found) => Ok(found),
        Err(error) => {
            log(&format!("update feed unavailable, asking GitHub: {error}"));
            from_github(&client, current).await
        }
    }
}
async fn from_feed(client: &reqwest::Client, current: &Version) -> Result<Option<Found>, String> {
    let request = client.get(UPDATE_FEED).header("Cache-Control", "no-cache");
    evaluate_feed(current, answer(request).await?)
}
async fn from_github(client: &reqwest::Client, current: &Version) -> Result<Option<Found>, String> {
    let request = client
        .get(format!("https://api.github.com/repos/{GITHUB_REPO}/releases?per_page=30"))
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28");
    windows_release(answer(request).await?).map_or(Ok(None), |release| evaluate(current, release))
}
async fn answer<T: serde::de::DeserializeOwned>(request: reqwest::RequestBuilder) -> Result<T, String> {
    let response = request.timeout(CHECK_TIMEOUT).send().await.map_err(plain)?;
    response.error_for_status().map_err(plain)?.json().await.map_err(plain)
}
/// What went wrong on the network, for a person.
pub(super) fn plain(error: reqwest::Error) -> String {
    if let Some(status) = error.status() {
        return format!("The update server answered with an error ({}). Try again later.", status.as_u16());
    }
    if error.is_decode() {
        return "The update server's answer could not be read. Try again later.".into();
    }
    "MYLE could not reach the update server. Check your internet connection.".into()
}

/// The newest release of the Windows app (`v1.2.3`): the repository also
/// holds MYLE Passwords' (`mobile-v1.2.3`), which may be the newest of all.
fn windows_release(releases: Vec<GhRelease>) -> Option<GhRelease> {
    releases.into_iter().find(|release| {
        let tag = release.tag_name.trim();
        !release.draft
            && !release.prerelease
            && tag.strip_prefix(['v', 'V']).is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
    })
}
fn allowed_download(url: &str) -> bool {
    DOWNLOAD_PREFIXES.iter().any(|prefix| url.starts_with(prefix))
}
fn evaluate_feed(current: &Version, feed: Feed) -> Result<Option<Found>, String> {
    let version = parse_tag(&feed.version)?;
    offer(current, version, feed.installer.url, feed.installer.size, Some(&format!("sha256:{}", feed.installer.sha256.trim())))
}
fn evaluate(current: &Version, release: GhRelease) -> Result<Option<Found>, String> {
    let version = parse_tag(&release.tag_name)?;
    if version <= *current {
        return Ok(None);
    }
    let asset = release
        .assets
        .into_iter()
        .find(|a| a.name.eq_ignore_ascii_case(ASSET_NAME))
        .ok_or_else(|| format!("The release {} has no {ASSET_NAME}.", release.tag_name))?;
    offer(current, version, asset.browser_download_url, asset.size, asset.digest.as_deref())
}
fn offer(current: &Version, version: Version, url: String, size: u64, digest: Option<&str>) -> Result<Option<Found>, String> {
    if version <= *current {
        return Ok(None);
    }
    if !allowed_download(&url) {
        return Err(format!("The update points to a place MYLE does not download from: {url}"));
    }
    let sha256 = digest.and_then(parse_sha256_digest).ok_or("The update has no SHA-256 to check it with, so it is not installed.")?;
    Ok(Some(Found { version, url, size, sha256 }))
}
fn parse_tag(tag: &str) -> Result<Version, String> {
    let raw = tag.trim().trim_start_matches(['v', 'V']);
    Version::parse(raw).map_err(|e| format!("The release {tag:?} is not a version: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    const SHA: &str = "0d4767f0bb3520ee6060bbc444c3c9851ba58888c2cb6f23c711e67910b89824";

    fn release(tag: &str, assets: serde_json::Value) -> GhRelease {
        serde_json::from_value(serde_json::json!({ "tag_name": tag, "body": "notes", "assets": assets })).unwrap()
    }
    fn setup_asset() -> serde_json::Value {
        serde_json::json!([
            { "name": "latest.json", "browser_download_url": "https://github.com/thomasthanos/MYLE/releases/download/v1.2.0/latest.json", "size": 1, "digest": null },
            {
                "name": "MYLE.exe",
                "browser_download_url": "https://github.com/thomasthanos/MYLE/releases/download/v1.2.0/MYLE.exe",
                "size": 4200000,
                "digest": format!("sha256:{}", SHA.to_uppercase())
            }
        ])
    }
    fn feed(version: &str, url: &str, sha256: &str) -> Feed {
        serde_json::from_value(serde_json::json!({
            "version": version,
            "notes": "https://github.com/thomasthanos/MYLE/releases/tag/v7.1.0",
            "pubDate": "2026-09-27T00:00:00Z",
            "installer": { "name": "MYLE.exe", "url": url, "size": 13_606_875, "sha256": sha256 }
        }))
        .unwrap()
    }
    #[test]
    fn a_newer_release_is_found_with_its_setup() {
        let found = evaluate(&Version::new(1, 1, 0), release("v1.2.0", setup_asset())).unwrap().unwrap();
        assert_eq!((found.version, found.size), (Version::new(1, 2, 0), 4_200_000));
        assert_eq!(found.sha256, SHA, "as it is compared: in lower case");
        assert!(found.url.ends_with("/MYLE.exe"));
    }
    #[test]
    fn the_phone_apps_releases_are_passed_over() {
        let list: Vec<GhRelease> = serde_json::from_value(serde_json::json!([
            { "tag_name": "mobile-v9.2.4", "assets": [] },
            { "tag_name": "v9.3.0-beta.1", "prerelease": true, "assets": [] },
            { "tag_name": "v9.2.2", "body": "notes", "assets": setup_asset() },
            { "tag_name": "v9.2.1", "assets": [] }
        ]))
        .unwrap();
        assert_eq!(windows_release(list).unwrap().tag_name, "v9.2.2");
        let only_phones: Vec<GhRelease> =
            serde_json::from_value(serde_json::json!([{ "tag_name": "mobile-v1.0.0" }])).unwrap();
        assert!(windows_release(only_phones).is_none());
    }
    #[test]
    fn the_same_or_an_older_release_is_nothing_new() {
        let current = Version::new(1, 2, 0);
        for tag in ["v1.2.0", "1.1.9"] {
            assert_eq!(evaluate(&current, release(tag, setup_asset())), Ok(None), "{tag}");
        }
        assert!(evaluate(&Version::parse("1.2.0-beta.1").unwrap(), release("v1.2.0", setup_asset())).unwrap().is_some());
    }
    #[test]
    fn the_old_electron_releases_never_look_like_an_update() {
        // The repository's latest release until v7 ships: v4.8.1, with electron-builder assets and no MYLE.exe at all.
        let old = release(
            "v4.8.1",
            serde_json::json!([
                { "name": "latest.yml", "browser_download_url": "https://github.com/o/r/latest.yml", "size": 564 },
                { "name": "MakeYourLifeEasier-Setup.exe", "browser_download_url": "https://github.com/o/r/s.exe", "size": 87022576 }
            ]),
        );
        let current = Version::parse(env!("CARGO_PKG_VERSION")).unwrap();
        assert!(current.major >= 7);
        assert_eq!(evaluate(&current, old), Ok(None));
    }
    #[test]
    fn the_feed_offers_the_r2_setup_with_its_hash() {
        let url = "https://downloads.thomast.uk/MYLE.exe";
        let found = evaluate_feed(&Version::new(7, 0, 0), feed("7.1.0", url, SHA)).unwrap().unwrap();
        assert_eq!(found, Found { version: Version::new(7, 1, 0), url: url.into(), size: 13_606_875, sha256: SHA.into() });
    }
    #[test]
    fn the_feed_is_not_trusted_blindly() {
        let current = Version::new(7, 0, 0);
        let good = "https://downloads.thomast.uk/MYLE.exe";
        assert_eq!(evaluate_feed(&current, feed("7.0.0", good, SHA)), Ok(None));
        assert!(evaluate_feed(&current, feed("7.1.0", "https://evil.example/x.exe", SHA)).is_err());
        assert!(evaluate_feed(&current, feed("7.1.0", good, "not-a-hash")).is_err());
        assert!(evaluate_feed(&current, feed("latest", good, SHA)).is_err());
    }
    #[test]
    fn a_release_that_cannot_be_checked_is_an_error() {
        let current = Version::new(1, 0, 0);
        assert!(evaluate(&current, release("v2.0.0", serde_json::json!([]))).is_err(), "no setup");
        let mut assets = setup_asset();
        assets[1]["digest"] = serde_json::Value::Null;
        assert!(evaluate(&current, release("v2.0.0", assets.clone())).is_err(), "no hash");
        assets[1]["digest"] = format!("sha256:{SHA}").into();
        assets[1]["browser_download_url"] = "https://github.com/someone/else/releases/download/v2/MYLE.exe".into();
        assert!(evaluate(&current, release("v2.0.0", assets)).is_err(), "from somewhere else");
    }
    #[test]
    fn only_this_repository_and_the_update_bucket_are_download_places() {
        assert_eq!(DOWNLOAD_PREFIXES[1], format!("https://github.com/{GITHUB_REPO}/releases/download/"));
        assert!(allowed_download("https://downloads.thomast.uk/MYLE-11.0.2.exe"));
        assert!(allowed_download("https://github.com/thomasthanos/MYLE/releases/download/v11.0.2/MYLE.exe"));
        assert!(!allowed_download("https://github.com/someone/else/releases/download/v1/MYLE.exe"));
        assert!(!allowed_download("https://github.com/thomasthanos/MYLE.evil/releases/download/v1/MYLE.exe"));
    }
    #[test]
    fn a_tag_that_is_no_version_is_an_error() {
        assert!(parse_tag("nightly").is_err());
        assert_eq!(parse_tag(" V3.4.5 ").unwrap(), Version::new(3, 4, 5));
    }
}
