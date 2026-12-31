//! Update check against the project's GitHub releases.
//!
//! LocalDock never downloads or installs anything itself: it compares the running
//! version with the latest published release and links to the release page, so the
//! installer flow stays exactly the one the release workflow publishes.

use std::cmp::Ordering;
use std::time::Duration;

use serde::Deserialize;

use crate::models::UpdateInfo;
use crate::util::now_rfc3339;

const CHECK_TIMEOUT: Duration = Duration::from_secs(8);
const RELEASES_API: &str = "https://api.github.com/repos";

/// Repository whose releases are checked. A build can point at a fork with
/// `LOCALDOC_RELEASES_REPO=owner/repo`, otherwise the crate repository is used.
pub fn releases_repo() -> Option<String> {
    let configured = option_env!("LOCALDOC_RELEASES_REPO").unwrap_or(env!("CARGO_PKG_REPOSITORY"));
    parse_repo(configured)
}

/// Accept `owner/repo` or a GitHub URL and return `owner/repo`. Anything else
/// (another host, an unexpected path shape) disables the check instead of
/// producing a wrong API request.
pub fn parse_repo(input: &str) -> Option<String> {
    let trimmed = input.trim().trim_end_matches('/');
    let slug = if let Some(rest) = trimmed.strip_prefix("https://github.com/") {
        rest
    } else if let Some(rest) = trimmed.strip_prefix("http://github.com/") {
        rest
    } else if !trimmed.contains("://") {
        trimmed
    } else {
        return None;
    };
    let slug = slug.strip_suffix(".git").unwrap_or(slug);
    let mut parts = slug.split('/');
    let owner = parts.next()?;
    let repo = parts.next()?;
    if parts.next().is_some() || owner.is_empty() || repo.is_empty() {
        return None;
    }
    let valid_owner = owner
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    let valid_repo = repo
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.');
    if !valid_owner || !valid_repo {
        return None;
    }
    Some(format!("{owner}/{repo}"))
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    html_url: Option<String>,
}

pub fn parse_latest_release(body: &str) -> Option<(String, Option<String>)> {
    let release: Release = serde_json::from_str(body).ok()?;
    let tag = release.tag_name.trim();
    if tag.is_empty() {
        return None;
    }
    Some((tag.to_string(), release.html_url))
}

/// Numeric version parts, with a leading `v` and any pre-release suffix removed.
fn version_key(value: &str) -> Vec<u64> {
    let value = value.trim();
    let value = value
        .strip_prefix('v')
        .or_else(|| value.strip_prefix('V'))
        .unwrap_or(value);
    let core = value.split(['-', '+']).next().unwrap_or(value);
    core.split('.')
        .map(|part| part.trim().parse::<u64>().unwrap_or(0))
        .collect()
}

pub fn compare_versions(current: &str, latest: &str) -> Ordering {
    let left = version_key(current);
    let right = version_key(latest);
    let len = left.len().max(right.len());
    for index in 0..len {
        let left = left.get(index).copied().unwrap_or(0);
        let right = right.get(index).copied().unwrap_or(0);
        match left.cmp(&right) {
            Ordering::Equal => continue,
            other => return other,
        }
    }
    Ordering::Equal
}

pub fn is_newer(current: &str, latest: &str) -> bool {
    compare_versions(current, latest) == Ordering::Less
}

fn info(
    current: String,
    latest: Option<String>,
    url: Option<String>,
    detail: Option<String>,
) -> UpdateInfo {
    let newer = latest
        .as_deref()
        .map(|tag| is_newer(&current, tag))
        .unwrap_or(false);
    UpdateInfo {
        current_version: current,
        latest_version: latest,
        newer,
        url,
        checked_at: Some(now_rfc3339()),
        detail,
    }
}

pub async fn check() -> UpdateInfo {
    let current = env!("CARGO_PKG_VERSION").to_string();
    let Some(repo) = releases_repo() else {
        return info(
            current,
            None,
            None,
            Some("No GitHub releases repository is configured for this build.".into()),
        );
    };
    let client = match reqwest::Client::builder()
        .user_agent("LocalDock update check")
        .timeout(CHECK_TIMEOUT)
        .connect_timeout(CHECK_TIMEOUT)
        .build()
    {
        Ok(client) => client,
        Err(error) => {
            return info(
                current,
                None,
                None,
                Some(format!("Unable to create the HTTP client: {error}")),
            )
        }
    };
    let url = format!("{RELEASES_API}/{repo}/releases/latest");
    let response = match client
        .get(&url)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
    {
        Ok(response) => response,
        Err(error) => {
            return info(
                current,
                None,
                None,
                Some(format!("Could not reach GitHub: {error}")),
            )
        }
    };
    let status = response.status();
    if status == reqwest::StatusCode::NOT_FOUND {
        return info(
            current,
            None,
            None,
            Some("This repository has no published release yet.".into()),
        );
    }
    if !status.is_success() {
        return info(
            current,
            None,
            None,
            Some(format!("GitHub returned HTTP {status}.")),
        );
    }
    match response.text().await {
        Ok(body) => match parse_latest_release(&body) {
            Some((tag, url)) => info(current, Some(tag), url, None),
            None => info(
                current,
                None,
                None,
                Some("GitHub returned an unexpected release payload.".into()),
            ),
        },
        Err(error) => info(
            current,
            None,
            None,
            Some(format!("Could not read the release payload: {error}")),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_github_urls_and_slugs() {
        assert_eq!(
            parse_repo("https://github.com/HoosseinRahimi/localdock").as_deref(),
            Some("HoosseinRahimi/localdock")
        );
        assert_eq!(
            parse_repo("https://github.com/HoosseinRahimi/localdock.git").as_deref(),
            Some("HoosseinRahimi/localdock")
        );
        assert_eq!(
            parse_repo(" HoosseinRahimi/localdock ").as_deref(),
            Some("HoosseinRahimi/localdock")
        );
        assert!(parse_repo("https://gitlab.com/owner/repo").is_none());
        assert!(parse_repo("https://github.com/owner").is_none());
        assert!(parse_repo("https://github.com/owner/repo/tree/main").is_none());
        assert!(parse_repo("").is_none());
    }

    #[test]
    fn release_versions_compare_numerically() {
        assert!(is_newer("0.1.0", "v0.2.0"));
        assert!(is_newer("0.9.0", "0.10.0"));
        assert!(is_newer("0.1.0", "0.1.1"));
        assert!(!is_newer("0.2.0", "0.2.0"));
        assert!(!is_newer("0.2.0", "v0.1.9"));
        // A pre-release of the same core version is never advertised as an update.
        assert!(!is_newer("0.2.0", "0.2.0-beta.1"));
    }

    #[test]
    fn latest_release_payload_is_parsed() {
        let body = r#"{"tag_name":"v0.2.0","html_url":"https://github.com/o/r/releases/tag/v0.2.0","draft":false}"#;
        let (tag, url) = parse_latest_release(body).expect("payload should parse");
        assert_eq!(tag, "v0.2.0");
        assert_eq!(
            url.as_deref(),
            Some("https://github.com/o/r/releases/tag/v0.2.0")
        );
        assert!(parse_latest_release(r#"{"tag_name":"  "}"#).is_none());
        assert!(parse_latest_release("not json").is_none());
    }

    #[test]
    fn unconfigured_build_never_claims_an_update() {
        // The comparison itself never reports an update without a real tag.
        let info = info("0.1.0".into(), None, None, Some("no releases".into()));
        assert!(!info.newer);
        assert!(info.latest_version.is_none());
    }
}
