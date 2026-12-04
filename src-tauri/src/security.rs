use std::net::{IpAddr, Ipv4Addr};

use url::{Host, Url};

use crate::error::{ApiError, ApiResult};
use crate::models::{OriginPolicy, Settings};
use crate::util::is_private_or_local_ip;

/// A constrained, explicit policy for what may be loaded in an embedded dashboard.
///
/// The policy never relaxes TLS validation, strips authentication, or permits
/// non-HTTP schemes. LocalDashboards are expected to live on the local machine,
/// but private-LAN addresses remain reachable because many dev servers bind to a
/// LAN interface.
pub fn validate_dashboard_url(raw: &str, settings: &Settings) -> ApiResult<Url> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(ApiError::validation("Dashboard URL is empty."));
    }
    if trimmed.len() > 2048 {
        return Err(ApiError::validation("Dashboard URL is too long."));
    }
    let url = Url::parse(trimmed)
        .map_err(|err| ApiError::validation(format!("Invalid dashboard URL: {err}")))?;
    validate_parsed_url(&url, settings)
}

pub fn validate_parsed_url(url: &Url, settings: &Settings) -> ApiResult<Url> {
    if !matches!(url.scheme(), "http" | "https") {
        return Err(ApiError::new(
            "origin_blocked",
            "Only HTTP and HTTPS dashboards can be embedded.",
        ));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(ApiError::new(
            "origin_blocked",
            "URLs with embedded credentials are not allowed.",
        ));
    }
    if url.host().is_none() {
        return Err(ApiError::validation("Dashboard URL has no host."));
    }
    if is_local_host(url) {
        return Ok(url.clone());
    }
    if settings.trusted_origin_policy == OriginPolicy::Allowlist
        && origin_is_trusted(url, &settings.trusted_origins)
    {
        return Ok(url.clone());
    }
    Err(ApiError::new(
        "origin_blocked",
        format!(
            "The origin '{origin}' is not trusted. Local-only dashboards are enabled; add the exact origin in Settings if you explicitly trust it.",
            origin = origin_of(url)
        ),
    ))
}

fn is_local_host(url: &Url) -> bool {
    match url.host() {
        Some(Host::Ipv4(v4)) => is_private_or_local_ip(IpAddr::V4(v4)) && !v4.is_unspecified(),
        Some(Host::Ipv6(v6)) => is_private_or_local_ip(IpAddr::V6(v6)) && !v6.is_unspecified(),
        Some(Host::Domain(domain)) => {
            let domain = domain.trim_end_matches('.').to_ascii_lowercase();
            domain == "localhost"
                || domain.ends_with(".localhost")
                || domain.ends_with(".local")
                || domain == "host.docker.internal"
                || domain == "gateway.docker.internal"
                || domain == "host.containers.internal"
                || domain == "kubernetes.docker.internal"
        }
        None => false,
    }
}

/// Validate the user-supplied trusted-origin allowlist. Entries must be bare
/// origins (scheme + host + optional port), never paths, queries, or credentials.
pub fn validate_trusted_origins(entries: &[String]) -> ApiResult<Vec<String>> {
    if entries.len() > 50 {
        return Err(ApiError::validation(
            "At most 50 trusted origins are allowed.",
        ));
    }
    let mut normalized = Vec::new();
    for entry in entries {
        let trimmed = entry.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.len() > 300 {
            return Err(ApiError::validation("A trusted origin is too long."));
        }
        let url = Url::parse(trimmed).map_err(|err| {
            ApiError::validation(format!("Invalid trusted origin '{trimmed}': {err}"))
        })?;
        if !matches!(url.scheme(), "http" | "https") {
            return Err(ApiError::validation(
                "Trusted origins must use http or https.",
            ));
        }
        if !url.username().is_empty() || url.password().is_some() {
            return Err(ApiError::validation(
                "Trusted origins must not contain credentials.",
            ));
        }
        if url.host().is_none() {
            return Err(ApiError::validation("A trusted origin has no host."));
        }
        if !matches!(url.path(), "" | "/") || url.query().is_some() || url.fragment().is_some() {
            return Err(ApiError::validation(
                "Trusted origins must contain only scheme, host, and optional port.",
            ));
        }
        if !normalized
            .iter()
            .any(|existing: &String| existing.eq_ignore_ascii_case(&origin_of(&url)))
        {
            normalized.push(origin_of(&url));
        }
    }
    Ok(normalized)
}

pub fn origin_of(url: &Url) -> String {
    let host = match url.host() {
        Some(Host::Ipv6(v6)) => format!("[{v6}]"),
        Some(Host::Ipv4(v4)) => v4.to_string(),
        Some(Host::Domain(domain)) => domain.to_ascii_lowercase(),
        None => String::new(),
    };
    match url.port_or_known_default() {
        Some(port) => format!("{}://{host}:{port}", url.scheme()),
        None => format!("{}://{host}", url.scheme()),
    }
}

fn origin_is_trusted(url: &Url, trusted: &[String]) -> bool {
    let candidate = origin_of(url);
    trusted.iter().any(|entry| {
        let normalized = entry.trim().trim_end_matches('/');
        normalized.eq_ignore_ascii_case(&candidate)
    })
}

/// URLs shown in the UI are always built from a validated service listener.
pub fn build_service_url(protocol: &str, address: &str, port: u16) -> String {
    let host = if address.contains(':') {
        format!("[{address}]")
    } else {
        address.to_string()
    };
    format!("{protocol}://{host}:{port}/")
}

pub fn normalize_display_host(address: &IpAddr) -> String {
    match address {
        IpAddr::V4(v4) if v4.is_unspecified() => Ipv4Addr::LOCALHOST.to_string(),
        IpAddr::V6(v6) if v6.is_unspecified() => "::1".to_string(),
        other => other.to_string(),
    }
}

/// Validate a user-supplied executable path for a managed service. No shell
/// expansion is performed, and path traversal is not special-cased because the
/// user explicitly registers the command.
pub fn validate_executable(value: &str) -> ApiResult<String> {
    let value = value.trim();
    if value.is_empty() {
        return Err(ApiError::validation("Executable is required."));
    }
    if value.len() > 1024 {
        return Err(ApiError::validation("Executable path is too long."));
    }
    if value.contains('\0') || value.contains('\n') || value.contains('\r') {
        return Err(ApiError::validation(
            "Executable path contains invalid characters.",
        ));
    }
    Ok(value.to_string())
}

pub fn validate_env_key(key: &str) -> ApiResult<()> {
    use regex::Regex;
    use std::sync::OnceLock;
    static ENV_RE: OnceLock<Regex> = OnceLock::new();
    let re = ENV_RE.get_or_init(|| Regex::new(r"^[A-Za-z_][A-Za-z0-9_]{0,127}$").unwrap());
    if !re.is_match(key) {
        return Err(ApiError::validation(format!(
            "Environment variable name '{key}' is invalid. Use letters, digits and underscores, starting with a letter or underscore."
        )));
    }
    Ok(())
}

pub fn validate_container_id(id: &str) -> ApiResult<String> {
    let trimmed = id.trim();
    let valid = !trimmed.is_empty()
        && trimmed.len() <= 128
        && trimmed
            .chars()
            .all(|c| c.is_ascii_hexdigit() || c == '-' || c == '_' || c.is_ascii_alphanumeric());
    if !valid {
        return Err(ApiError::validation("Invalid container identifier."));
    }
    // The CLI requires the id to be the first argument after the subcommand;
    // reject leading dashes so it can never be interpreted as an option.
    if trimmed.starts_with('-') {
        return Err(ApiError::validation("Invalid container identifier."));
    }
    Ok(trimmed.to_string())
}

pub fn validate_wsl_distro_name(name: &str) -> ApiResult<String> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.len() > 128 {
        return Err(ApiError::validation("Invalid WSL distribution name."));
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ' '))
        || trimmed.starts_with('-')
    {
        return Err(ApiError::validation("Invalid WSL distribution name."));
    }
    Ok(trimmed.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::Settings;

    fn settings(policy: OriginPolicy) -> Settings {
        Settings {
            trusted_origin_policy: policy,
            ..Settings::default()
        }
    }

    #[test]
    fn accepts_localhost_and_loopback() {
        for raw in [
            "http://localhost:5173",
            "http://127.0.0.1:8000/docs",
            "https://[::1]:8443/",
            "http://myapp.localhost:3000",
            "http://192.168.1.5:8080",
        ] {
            assert!(
                validate_dashboard_url(raw, &settings(OriginPolicy::LocalOnly)).is_ok(),
                "expected {raw} to be accepted"
            );
        }
    }

    #[test]
    fn rejects_external_and_unsafe_urls() {
        for raw in [
            "https://example.com",
            "http://8.8.8.8:80",
            "file:///C:/Windows/win.ini",
            "javascript:alert(1)",
            "ftp://localhost:21",
            "http://user:pass@localhost:3000",
            "http://0.0.0.0:3000",
        ] {
            assert!(
                validate_dashboard_url(raw, &settings(OriginPolicy::LocalOnly)).is_err(),
                "expected {raw} to be rejected"
            );
        }
    }

    #[test]
    fn allowlist_requires_exact_origin() {
        let mut s = settings(OriginPolicy::Allowlist);
        s.trusted_origins = vec!["https://dev.example.com:443".into()];
        assert!(validate_dashboard_url("https://dev.example.com/app", &s).is_ok());
        assert!(validate_dashboard_url("https://dev.example.com:8443/app", &s).is_err());
        assert!(validate_dashboard_url("https://evil.example.com/app", &s).is_err());
    }

    #[test]
    fn policy_does_not_relax_tls() {
        // The validator must permit HTTPS URLs but has no facility to disable
        // certificate verification; this test documents that property.
        let s = settings(OriginPolicy::LocalOnly);
        assert!(validate_dashboard_url("https://localhost:9443", &s).is_ok());
        assert!(!format!("{:?}", s).contains("danger_accept_invalid_certs"));
    }

    #[test]
    fn env_key_validation() {
        assert!(validate_env_key("DATABASE_URL").is_ok());
        assert!(validate_env_key("_SECRET").is_ok());
        assert!(validate_env_key("1BAD").is_err());
        assert!(validate_env_key("BAD-KEY").is_err());
    }
}
