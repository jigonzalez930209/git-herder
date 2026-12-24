//! Where updates are published: the GitHub releases, or their Atom feed when the API has
//! no more requests for this address.
use std::time::Duration;

use serde::Deserialize;

use super::{Manifest, is_newer, is_prerelease, safety};
use crate::i18n::{t, tf};

pub const DEFAULT_MANIFEST_URL: &str =
    "https://api.github.com/repos/jigonzalez930209/git-herder/releases?per_page=20";

const MANIFEST: &str = "latest.json";

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<ReleaseAsset>,
}

#[derive(Deserialize)]
struct ReleaseAsset {
    name: String,
    browser_download_url: String,
}

/// Reads the manifest for this build. The address of a GitHub release list means the
/// newest release that has one; any other address is the manifest itself.
pub fn fetch_manifest_for(url: &str, current: &str) -> Result<Manifest, String> {
    let Some(repository) = repository_of(url) else {
        return fetch_manifest(url);
    };
    let text = match fetch_text(url, 4 * 1024 * 1024) {
        Ok(text) => text,
        Err(e) => {
            tracing::info!("update: the GitHub API failed ({e}); trying the release feed");
            return from_feed(repository, current);
        }
    };
    let releases: Vec<Release> = serde_json::from_str(&text).map_err(|e| tf("update.bad_manifest", &[&e]))?;
    let manifest = pick(&releases, current).ok_or_else(|| t("update.no_manifest").to_owned())?;
    fetch_manifest(&manifest)
}

/// Reads a manifest, and its signature once releases are signed.
fn fetch_manifest(url: &str) -> Result<Manifest, String> {
    let text = fetch_text(url, 1024 * 1024)?;
    if let Some(key) = safety::release_key() {
        let signature = fetch_text(&format!("{url}.sig"), 4096)?;
        safety::verify_signature(&text, &signature, &key)?;
    }
    serde_json::from_str(&text).map_err(|e| tf("update.bad_manifest", &[&e]))
}

fn from_feed(repository: &str, current: &str) -> Result<Manifest, String> {
    let base = format!("https://github.com/{repository}");
    let feed = fetch_text(&format!("{base}/releases.atom"), 4 * 1024 * 1024)?;
    let mut last = t("update.no_manifest").to_owned();
    // The newest ones: a release may still be waiting for its packages.
    for tag in feed_tags(&feed, current).iter().take(3) {
        match fetch_manifest(&format!("{base}/releases/download/{tag}/{MANIFEST}")) {
            Ok(m) => return Ok(m),
            Err(e) => last = e,
        }
    }
    Err(last)
}

/// `owner/name` of a GitHub release list.
fn repository_of(url: &str) -> Option<&str> {
    url.split('?')
        .next()?
        .strip_prefix("https://api.github.com/repos/")?
        .strip_suffix("/releases")
}

fn newest_first(a: &str, b: &str) -> std::cmp::Ordering {
    is_newer(b, a).cmp(&is_newer(a, b))
}

fn feed_tags(feed: &str, current: &str) -> Vec<String> {
    let mut tags: Vec<String> = feed
        .split("/releases/tag/")
        .skip(1)
        .filter_map(|rest| rest.split(['"', '<', '\'', ' ']).next())
        .filter(|tag| super::parse_version(tag).is_some())
        .filter(|tag| is_prerelease(current) || !is_prerelease(tag))
        .map(str::to_owned)
        .collect();
    tags.sort_by(|a, b| newest_first(a, b));
    tags.dedup();
    tags
}

fn pick(releases: &[Release], current: &str) -> Option<String> {
    releases
        .iter()
        .filter(|r| !r.draft && (is_prerelease(current) || !r.prerelease))
        .filter_map(|r| Some((r, r.assets.iter().find(|a| a.name == MANIFEST)?)))
        .min_by(|a, b| newest_first(&a.0.tag_name, &b.0.tag_name))
        .map(|(_, asset)| asset.browser_download_url.clone())
}

/// HTTPS only; plain HTTP to this computer is for tests.
pub(super) fn validate_url(url: &str) -> Result<(), String> {
    let local = ["http://127.0.0.1", "http://localhost"].iter().any(|h| {
        url.strip_prefix(h)
            .is_some_and(|rest| rest.starts_with([':', '/']) && !rest.contains('@'))
    });
    if url.starts_with("https://") || local {
        Ok(())
    } else {
        Err(t("update.https").to_owned())
    }
}

pub(super) const USER_AGENT: &str = concat!("GitHerder/", env!("CARGO_PKG_VERSION"));

fn fetch_text(url: &str, limit: u64) -> Result<String, String> {
    validate_url(url)?;
    let agent = ureq::config::Config::builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .http_status_as_error(false)
        .build()
        .new_agent();
    let mut response = agent
        .get(url)
        .header("User-Agent", USER_AGENT)
        .call()
        .map_err(|e| http_error(&e))?;
    http_status(response.status().as_u16())?;
    response
        .body_mut()
        .with_config()
        .limit(limit)
        .read_to_string()
        .map_err(|e| http_error(&e))
}

pub(super) fn http_error(e: &ureq::Error) -> String {
    match e {
        ureq::Error::Timeout(_) => t("update.timeout").to_owned(),
        ureq::Error::HostNotFound | ureq::Error::ConnectionFailed | ureq::Error::Io(_) => {
            t("update.offline").to_owned()
        }
        other => tf("update.network", &[other]),
    }
}

pub(super) fn http_status(code: u16) -> Result<(), String> {
    match code {
        200..=299 => Ok(()),
        403 | 429 => Err(t("update.rate_limit").to_owned()),
        _ => Err(tf("update.http", &[&code])),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str, prerelease: bool, with_manifest: bool) -> Release {
        Release {
            tag_name: tag.into(),
            draft: false,
            prerelease,
            assets: with_manifest
                .then(|| ReleaseAsset {
                    name: MANIFEST.into(),
                    browser_download_url: format!("https://example.test/{tag}"),
                })
                .into_iter()
                .collect(),
        }
    }

    #[test]
    fn the_newest_release_with_a_manifest_is_used() {
        let releases = [
            release("v1.1.0-rc.1", true, true),
            release("v1.0.0", false, true),
            release("v1.0.0-rc.13", true, true),
            // Its packages are still being made.
            release("v1.2.0", false, false),
        ];
        let got = |current| pick(&releases, current);
        assert_eq!(
            got("1.0.0-rc.13").as_deref(),
            Some("https://example.test/v1.1.0-rc.1")
        );
        assert_eq!(got("0.9.0").as_deref(), Some("https://example.test/v1.0.0"));
        assert_eq!(
            repository_of(DEFAULT_MANIFEST_URL),
            crate::REPOSITORY_URL.strip_prefix("https://github.com/")
        );
        assert_eq!(repository_of("https://example.test/latest.json"), None);
    }

    #[test]
    fn the_feed_lists_the_newest_first() {
        let feed = r#"<link href="https://github.com/o/r/releases"/>
<link href="https://github.com/o/r/releases/tag/v1.0.0-rc.13"/>
<link href="https://github.com/o/r/releases/tag/v1.0.0"/>
<link href="https://github.com/o/r/releases/tag/nightly"/>
<link href="https://github.com/o/r/releases/tag/v1.0.0-rc.14"/>"#;
        assert_eq!(
            feed_tags(feed, "1.0.0-rc.13"),
            ["v1.0.0", "v1.0.0-rc.14", "v1.0.0-rc.13"]
        );
        assert_eq!(feed_tags(feed, "0.9.0"), ["v1.0.0"]);
    }

    #[test]
    fn only_https_or_this_computer() {
        assert!(validate_url("https://github.com/x").is_ok());
        assert!(validate_url("http://127.0.0.1:8080/latest.json").is_ok());
        for bad in [
            "http://example.com/x",
            "http://127.0.0.1.example.com/x",
            "http://localhost:1@example.com/x",
            "file:///etc/passwd",
        ] {
            assert!(validate_url(bad).is_err(), "{bad}");
        }
    }
}
