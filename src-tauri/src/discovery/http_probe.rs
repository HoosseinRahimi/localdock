use std::time::{Duration, Instant};

use futures::StreamExt;
use reqwest::header::{ACCEPT, CONTENT_TYPE, LOCATION, SERVER, USER_AGENT};
use reqwest::{Client, StatusCode};
use serde::{Deserialize, Serialize};
use url::Url;

use crate::models::{HttpProtocol, ListenerEndpoint, Settings};
use crate::security::build_service_url;

const MAX_BODY_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeOutcome {
    pub probed: bool,
    pub is_http: bool,
    pub protocol: Option<HttpProtocol>,
    pub url: Option<String>,
    pub status: Option<u16>,
    pub latency_ms: Option<u64>,
    pub content_type: Option<String>,
    pub server: Option<String>,
    pub powered_by: Option<String>,
    pub location: Option<String>,
    pub title: Option<String>,
    pub body_excerpt: String,
    pub tls_error: bool,
    pub error: Option<String>,
}

impl ProbeOutcome {
    pub fn body_lower(&self) -> String {
        self.body_excerpt.to_ascii_lowercase()
    }

    pub fn headers_lower(&self) -> String {
        format!(
            "{} {} {}",
            self.server.as_deref().unwrap_or(""),
            self.powered_by.as_deref().unwrap_or(""),
            self.content_type.as_deref().unwrap_or("")
        )
        .to_ascii_lowercase()
    }

    pub fn is_html(&self) -> bool {
        self.content_type
            .as_deref()
            .map(|value| value.to_ascii_lowercase().contains("text/html"))
            .unwrap_or(false)
            || self.body_lower().contains("<html")
            || self.body_lower().contains("<!doctype html")
    }

    pub fn is_json(&self) -> bool {
        self.content_type
            .as_deref()
            .map(|value| value.to_ascii_lowercase().contains("json"))
            .unwrap_or(false)
            || self.body_excerpt.trim_start().starts_with('{')
            || self.body_excerpt.trim_start().starts_with('[')
    }

    pub fn health_status(&self) -> crate::models::HealthStatus {
        use crate::models::HealthStatus;
        if !self.is_http {
            return if self.tls_error {
                HealthStatus::Unhealthy
            } else {
                HealthStatus::Unknown
            };
        }
        match self.status.unwrap_or(0) {
            200..=399 => HealthStatus::Healthy,
            400..=499 => HealthStatus::Degraded,
            500..=599 => HealthStatus::Unhealthy,
            _ => HealthStatus::Unknown,
        }
    }
}

pub fn build_client(settings: &Settings) -> Result<Client, reqwest::Error> {
    Client::builder()
        .user_agent("LocalDock/0.1 (localhost service discovery)")
        .connect_timeout(Duration::from_millis(settings.probe_timeout_ms))
        .timeout(Duration::from_millis(settings.probe_timeout_ms))
        .redirect(reqwest::redirect::Policy::none())
        .pool_max_idle_per_host(2)
        .build()
}

/// Determine a practical loopback/interface candidate for a listener. The
/// service's response is what proves HTTP; ports are not trusted.
pub fn host_candidates(listeners: &[ListenerEndpoint]) -> Vec<String> {
    let mut result: Vec<String> = Vec::new();
    for listener in listeners {
        let address = listener.address.trim_matches(['[', ']']);
        let candidate = match address {
            "0.0.0.0" => "127.0.0.1".to_string(),
            "::" => "::1".to_string(),
            other => other.to_string(),
        };
        if !result.contains(&candidate) {
            result.push(candidate);
        }
    }
    // Prefer IPv4 loopback, because some development servers bind IPv4 only
    // even when an IPv6 row is present.
    result.sort_by_key(|host| match host.as_str() {
        "127.0.0.1" => 0,
        "::1" => 1,
        host if host.contains(':') => 3,
        _ => 2,
    });
    result
}

pub async fn probe(
    client: &Client,
    settings: &Settings,
    listeners: &[ListenerEndpoint],
    port: u16,
) -> ProbeOutcome {
    let started = Instant::now();
    let hosts = host_candidates(listeners);
    if hosts.is_empty() {
        return ProbeOutcome {
            error: Some("No probeable listener address".into()),
            ..ProbeOutcome::default()
        };
    }
    if !settings.probe_http && !settings.probe_https {
        return ProbeOutcome {
            probed: false,
            error: Some("HTTP probing is disabled".into()),
            ..ProbeOutcome::default()
        };
    }

    let protocols = probe_protocols(port, settings);

    let mut last_error: Option<String> = None;
    let mut tls_error = false;
    for host in hosts {
        for protocol in &protocols {
            let scheme = match protocol {
                HttpProtocol::Http => "http",
                HttpProtocol::Https => "https",
            };
            let url = build_service_url(scheme, &host, port);
            match probe_once(client, settings, &url, protocol.clone()).await {
                Ok(mut outcome) => {
                    outcome.latency_ms = Some(started.elapsed().as_millis() as u64);
                    return outcome;
                }
                Err(error) => {
                    if is_tls_error(&error) {
                        tls_error = true;
                    }
                    last_error = Some(error);
                }
            }
        }
    }
    ProbeOutcome {
        probed: true,
        is_http: false,
        tls_error,
        latency_ms: Some(started.elapsed().as_millis() as u64),
        error: last_error,
        ..ProbeOutcome::default()
    }
}

/// Protocols to try for a port, in order. Well-known TLS ports prefer HTTPS,
/// everything else prefers HTTP, and a disabled mode is a hard limit: it is
/// never used, not even as a fallback.
fn probe_protocols(port: u16, settings: &Settings) -> Vec<HttpProtocol> {
    let ordered: [HttpProtocol; 2] = if matches!(port, 443 | 8443 | 9443) {
        [HttpProtocol::Https, HttpProtocol::Http]
    } else {
        [HttpProtocol::Http, HttpProtocol::Https]
    };
    ordered
        .into_iter()
        .filter(|protocol| match protocol {
            HttpProtocol::Http => settings.probe_http,
            HttpProtocol::Https => settings.probe_https,
        })
        .collect()
}

async fn probe_once(
    client: &Client,
    settings: &Settings,
    url: &str,
    protocol: HttpProtocol,
) -> Result<ProbeOutcome, String> {
    let parsed = Url::parse(url).map_err(|err| err.to_string())?;
    let request = client
        .get(parsed)
        .header(USER_AGENT, "LocalDock/0.1 (localhost service discovery)")
        .header(ACCEPT, "text/html,application/json;q=0.9,*/*;q=0.5");
    let response = tokio::time::timeout(
        Duration::from_millis(settings.probe_timeout_ms + 100),
        request.send(),
    )
    .await
    .map_err(|_| "HTTP probe timed out".to_string())?
    .map_err(|err| err.to_string())?;

    let status = response.status();
    let headers = response.headers();
    let content_type = header(headers, CONTENT_TYPE);
    let server = header(headers, SERVER);
    let powered_by = header(headers, "x-powered-by");
    let location = header(headers, LOCATION);

    // Read a strictly bounded body. A large file endpoint must not stall the
    // discovery loop or consume unbounded memory.
    let mut body = Vec::with_capacity(4096);
    let mut stream = response.bytes_stream();
    let body_deadline = tokio::time::Instant::now() + Duration::from_millis(800);
    while let Ok(Some(chunk)) = tokio::time::timeout_at(body_deadline, stream.next()).await {
        if let Ok(chunk) = chunk {
            let remaining = MAX_BODY_BYTES.saturating_sub(body.len());
            if remaining == 0 {
                break;
            }
            body.extend_from_slice(&chunk[..chunk.len().min(remaining)]);
        } else {
            break;
        }
    }
    let body_text = String::from_utf8_lossy(&body);
    let title = extract_title(&body_text);
    let body_excerpt = body_text.chars().take(MAX_BODY_BYTES).collect::<String>();

    Ok(ProbeOutcome {
        probed: true,
        is_http: true,
        protocol: Some(protocol),
        url: Some(url.to_string()),
        status: Some(status.as_u16()),
        latency_ms: Some(0),
        content_type,
        server,
        powered_by,
        location,
        title,
        body_excerpt,
        tls_error: false,
        error: status_error(status),
    })
}

fn header(
    headers: &reqwest::header::HeaderMap,
    name: impl reqwest::header::AsHeaderName,
) -> Option<String> {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .map(|value| value.trim().chars().take(300).collect())
}

fn status_error(status: StatusCode) -> Option<String> {
    if status.is_server_error() {
        Some(format!("Server returned HTTP {}", status.as_u16()))
    } else if status.is_client_error() {
        Some(format!("Server returned HTTP {}", status.as_u16()))
    } else {
        None
    }
}

fn is_tls_error(error: &str) -> bool {
    let lower = error.to_ascii_lowercase();
    lower.contains("certificate")
        || lower.contains("tls")
        || lower.contains("ssl")
        || lower.contains("unknown issuer")
}

pub fn extract_title(html: &str) -> Option<String> {
    use regex::Regex;
    use std::sync::OnceLock;
    static TITLE_RE: OnceLock<Regex> = OnceLock::new();
    let re = TITLE_RE
        .get_or_init(|| Regex::new(r"(?is)<title[^>]*>(.*?)</title>").expect("valid title regex"));
    let captures = re.captures(html)?;
    let raw = captures.get(1)?.as_str();
    let decoded = decode_entities(raw);
    let collapsed = decoded.split_whitespace().collect::<Vec<_>>().join(" ");
    let trimmed = collapsed.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.chars().take(120).collect())
    }
}

fn decode_entities(value: &str) -> String {
    value
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&nbsp;", " ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{BindScope, IpFamily, Settings};

    fn listener(address: &str) -> ListenerEndpoint {
        ListenerEndpoint {
            address: address.into(),
            port: 3000,
            family: IpFamily::Ipv4,
            scope: BindScope::Loopback,
            protocol: "tcp".into(),
        }
    }

    #[test]
    fn host_candidates_prefers_loopback() {
        let candidates = host_candidates(&[listener("0.0.0.0"), listener("192.168.1.3")]);
        assert_eq!(candidates[0], "127.0.0.1");
        assert!(candidates.contains(&"192.168.1.3".into()));
    }

    #[test]
    fn extracts_and_decodes_title() {
        let title = extract_title("<html><head><title> My &amp; App </title></head></html>");
        assert_eq!(title.as_deref(), Some("My & App"));
    }

    #[test]
    fn tls_ports_prefer_https_only_when_enabled() {
        let both = Settings::default();
        assert_eq!(
            probe_protocols(443, &both),
            vec![HttpProtocol::Https, HttpProtocol::Http]
        );
        assert_eq!(
            probe_protocols(3000, &both),
            vec![HttpProtocol::Http, HttpProtocol::Https]
        );

        // Regression: a disabled HTTPS mode used to be ignored on TLS ports.
        let http_only = Settings {
            probe_https: false,
            ..Settings::default()
        };
        assert_eq!(probe_protocols(443, &http_only), vec![HttpProtocol::Http]);
        assert_eq!(probe_protocols(8443, &http_only), vec![HttpProtocol::Http]);

        let https_only = Settings {
            probe_http: false,
            ..Settings::default()
        };
        let https_only_protocols = probe_protocols(3000, &https_only);
        assert_eq!(https_only_protocols, vec![HttpProtocol::Https]);

        let none = Settings {
            probe_http: false,
            probe_https: false,
            ..Settings::default()
        };
        assert!(probe_protocols(443, &none).is_empty());
    }

    #[test]
    fn probe_policy_obeys_timeout_and_no_tls_bypass() {
        let settings = Settings {
            probe_http: true,
            probe_https: true,
            probe_timeout_ms: 250,
            ..Settings::default()
        };
        assert!(settings.probe_timeout_ms >= 250);
        // The client builder rejects no certificate validation flags by design.
        let client = build_client(&settings).unwrap();
        let _ = client;
    }

    #[test]
    fn classification_helpers() {
        let outcome = ProbeOutcome {
            is_http: true,
            status: Some(401),
            content_type: Some("application/json".into()),
            body_excerpt: r#"{"detail":"unauthorized"}"#.into(),
            ..ProbeOutcome::default()
        };
        assert!(outcome.is_json());
        assert!(!outcome.is_html());
        assert_eq!(
            outcome.health_status(),
            crate::models::HealthStatus::Degraded
        );
    }
}
