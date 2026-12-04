use std::time::{SystemTime, UNIX_EPOCH};

use chrono::{DateTime, SecondsFormat, Utc};

use crate::models::BindScope;

/// Stable, dependency-free small hash used for service fingerprints.
pub fn fnv1a64(input: &str) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in input.as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

pub fn stable_hash(input: &str) -> String {
    format!("{:016x}", fnv1a64(input))
}

pub fn now_rfc3339() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

pub fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub fn parse_rfc3339(value: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(value)
        .ok()
        .map(|v| v.with_timezone(&Utc))
}

pub fn system_time_to_unix(time: SystemTime) -> i64 {
    time.duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub fn bind_scope(address: std::net::IpAddr) -> BindScope {
    if address.is_loopback() {
        BindScope::Loopback
    } else if address.is_unspecified() {
        BindScope::AnyInterface
    } else {
        BindScope::Interface
    }
}

pub fn is_private_or_local_ip(address: std::net::IpAddr) -> bool {
    match address {
        std::net::IpAddr::V4(v4) => {
            v4.is_loopback() || v4.is_private() || v4.is_link_local() || v4.is_unspecified()
        }
        std::net::IpAddr::V6(v6) => {
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_unique_local()
                || v6.is_unicast_link_local()
        }
    }
}

pub fn is_critical_process(name: &str, pid: u32) -> bool {
    if pid <= 4 {
        return true;
    }
    let name = name.to_ascii_lowercase();
    let stem = name.strip_suffix(".exe").unwrap_or(&name);
    matches!(
        stem,
        "system"
            | "smss"
            | "csrss"
            | "wininit"
            | "winlogon"
            | "services"
            | "lsass"
            | "lsaiso"
            | "svchost"
            | "fontdrvhost"
            | "dwm"
            | "sihost"
            | "ctfmon"
            | "taskhostw"
            | "explorer"
            | "audiodg"
            | "registry"
            | "memcompression"
            | "wudfhost"
            | "securityhealthservice"
            | "msmpeng"
            | "nissrv"
    ) || pid == std::process::id()
}

/// Best-effort redaction for evidence and UI text. Secret values are replaced separately
/// by the managed-service log pipeline; this catches common inline credential flags.
pub fn redact_sensitive_text(input: &str) -> String {
    use regex::Regex;
    use std::sync::OnceLock;

    static FLAG_RE: OnceLock<Regex> = OnceLock::new();
    static BEARER_RE: OnceLock<Regex> = OnceLock::new();
    static BASIC_RE: OnceLock<Regex> = OnceLock::new();

    let flag_re = FLAG_RE.get_or_init(|| {
        Regex::new(
            r#"(?i)(--?(?:password|passwd|pwd|token|secret|api[-_]?key|auth|access[-_]?key|client[-_]?secret|connection[-_]?string)(?:=|\s+))([^\s'"]+)"#,
        )
        .expect("valid credential flag regex")
    });
    let bearer_re = BEARER_RE.get_or_init(|| {
        Regex::new(r#"(?i)(authorization:\s*bearer\s+)([^\s'"]+)"#).expect("valid bearer regex")
    });
    let basic_re = BASIC_RE.get_or_init(|| {
        Regex::new(r#"(?i)(authorization:\s*basic\s+)([^\s'"]+)"#).expect("valid basic regex")
    });

    let text = flag_re.replace_all(input, "$1••••••").to_string();
    let text = bearer_re.replace_all(&text, "$1••••••").to_string();
    basic_re.replace_all(&text, "$1••••••").to_string()
}

pub fn redact_values(input: &str, secrets: &[String]) -> String {
    let mut output = input.to_string();
    for secret in secrets {
        if secret.len() >= 4 && output.contains(secret) {
            output = output.replace(secret, "••••••");
        }
    }
    redact_sensitive_text(&output)
}

pub fn safe_label(input: &str, fallback: &str, max_len: usize) -> String {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed.chars().take(max_len).collect()
    }
}

/// Format bytes as a compact human-readable string. Used in logs and errors only;
/// the UI does its own formatting.
pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{} {}", bytes, UNITS[unit])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stable_hash_is_stable_and_distinct() {
        assert_eq!(stable_hash("vite:5173"), stable_hash("vite:5173"));
        assert_ne!(stable_hash("vite:5173"), stable_hash("vite:5174"));
    }

    #[test]
    fn redacts_credential_flags_and_bearer_tokens() {
        let input = "node server.js --token abcdef123456 --password=hunter2 Authorization: Bearer eyJhbGciOi";
        let output = redact_sensitive_text(input);
        assert!(!output.contains("abcdef123456"));
        assert!(!output.contains("hunter2"));
        assert!(!output.contains("eyJhbGciOi"));
        assert!(output.contains("--token ••••••"));
    }

    #[test]
    fn redacts_known_secret_values() {
        let output = redact_values(
            "loaded sk-live-12345678 from env",
            &["sk-live-12345678".into()],
        );
        assert_eq!(output, "loaded •••••• from env");
    }

    #[test]
    fn critical_process_detection() {
        assert!(is_critical_process("lsass.exe", 900));
        assert!(is_critical_process("anything.exe", 2));
        assert!(is_critical_process("explorer.exe", 4000));
        assert!(!is_critical_process("node.exe", 4100));
    }

    #[test]
    fn private_ip_classification() {
        use std::net::IpAddr;
        assert!(is_private_or_local_ip(
            "127.0.0.1".parse::<IpAddr>().unwrap()
        ));
        assert!(is_private_or_local_ip(
            "192.168.1.8".parse::<IpAddr>().unwrap()
        ));
        assert!(is_private_or_local_ip("::1".parse::<IpAddr>().unwrap()));
        assert!(!is_private_or_local_ip(
            "8.8.8.8".parse::<IpAddr>().unwrap()
        ));
    }
}
