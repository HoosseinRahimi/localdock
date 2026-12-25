use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use futures::{stream, StreamExt};

use crate::models::{ProviderCapabilities, ProviderStatus, WslDistribution};
use crate::providers::{listener, ProviderService};
use crate::util::now_rfc3339;

const WSL_TIMEOUT: Duration = Duration::from_secs(8);
const AVAILABILITY_TTL: Duration = Duration::from_secs(20);
const SERVICE_LIST_COMMAND: &str = "ss -ltnp 2>/dev/null || netstat -ltnp 2>/dev/null";

pub struct WslProvider {
    path: Option<PathBuf>,
    available: bool,
    detail: Option<String>,
    checked_at: Option<Instant>,
    checked_at_string: Option<String>,
    distributions: Vec<WslDistribution>,
}

impl Default for WslProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl WslProvider {
    pub fn new() -> Self {
        Self {
            path: crate::providers::find_executable("wsl.exe").or_else(|| {
                Some(PathBuf::from(r"C:\Windows\System32\wsl.exe")).filter(|path| path.exists())
            }),
            available: false,
            detail: None,
            checked_at: None,
            checked_at_string: None,
            distributions: Vec::new(),
        }
    }

    pub fn status(&self) -> ProviderStatus {
        ProviderStatus {
            id: "wsl".into(),
            name: "WSL 2".into(),
            description:
                "Listening services inside running Windows Subsystem for Linux distributions."
                    .into(),
            available: self.available,
            version: Some("WSL".into()),
            detail: self.detail.clone(),
            capabilities: ProviderCapabilities {
                discovery: self.available,
                lifecycle: false,
                logs: false,
                managed: false,
            },
            last_checked_at: self.checked_at_string.clone(),
        }
    }

    fn stale(&self) -> bool {
        self.checked_at
            .map(|time| time.elapsed() > AVAILABILITY_TTL)
            .unwrap_or(true)
    }

    pub async fn ensure_available(&mut self, force: bool) -> bool {
        if !force && !self.stale() {
            return self.available;
        }
        self.checked_at = Some(Instant::now());
        self.checked_at_string = Some(now_rfc3339());
        let Some(path) = self.path.clone() else {
            self.available = false;
            self.detail = Some("wsl.exe was not found.".into());
            return false;
        };
        let output = run_command(&path, &["-l".into(), "-v".into()], Duration::from_secs(5)).await;
        match output {
            Ok(output) => {
                let text = decode_wsl_output(&output.stdout);
                let mut distributions = parse_wsl_distributions(&text);
                if distributions.is_empty() {
                    let quiet =
                        run_command(&path, &["-l".into(), "-q".into()], Duration::from_secs(5))
                            .await
                            .ok();
                    if let Some(quiet) = quiet {
                        distributions = parse_distribution_names(&decode_wsl_output(&quiet.stdout));
                    }
                }
                self.distributions = distributions;
                self.available = !self.distributions.is_empty();
                self.detail = Some(if self.available {
                    format!(
                        "{} distribution(s) registered. Localhost forwarding is used for reachable endpoints.",
                        self.distributions.len()
                    )
                } else {
                    "WSL is present but no distributions are registered.".into()
                });
                self.available
            }
            Err(error) => {
                self.available = false;
                self.detail = Some(format!("WSL command failed: {error}"));
                false
            }
        }
    }

    pub async fn distributions(&mut self, force: bool) -> Vec<WslDistribution> {
        self.ensure_available(force).await;
        self.distributions.clone()
    }

    pub async fn scan(&mut self, force: bool) -> Result<Vec<ProviderService>, String> {
        self.ensure_available(force).await;
        if !self.available {
            return Ok(Vec::new());
        }
        let Some(path) = self.path.clone() else {
            return Ok(Vec::new());
        };
        let running: Vec<WslDistribution> = self
            .distributions
            .iter()
            .filter(|distribution| distribution.state.eq_ignore_ascii_case("running"))
            .cloned()
            .collect();
        if running.is_empty() {
            return Ok(Vec::new());
        }
        let mut results: Vec<Result<Vec<ProviderService>, String>> =
            stream::iter(running.into_iter().map(|distribution| {
                let path = path.clone();
                async move { scan_distribution(&path, &distribution).await }
            }))
            .buffer_unordered(4)
            .collect()
            .await;
        let mut services = Vec::new();
        let mut errors = Vec::new();
        for result in results.drain(..) {
            match result {
                Ok(mut found) => services.append(&mut found),
                Err(error) => errors.push(error),
            }
        }
        services.sort_by(|a, b| {
            a.listeners
                .first()
                .map(|listener| listener.port)
                .cmp(&b.listeners.first().map(|listener| listener.port))
        });
        if services.is_empty() && !errors.is_empty() {
            Err(errors.join("; "))
        } else {
            Ok(services)
        }
    }
}

async fn scan_distribution(
    path: &PathBuf,
    distribution: &WslDistribution,
) -> Result<Vec<ProviderService>, String> {
    let name = crate::security::validate_wsl_distro_name(&distribution.name)
        .map_err(|error| error.message)?;
    let output = run_command(
        path,
        &[
            "-d".into(),
            name.clone(),
            "--".into(),
            "sh".into(),
            "-c".into(),
            SERVICE_LIST_COMMAND.into(),
        ],
        WSL_TIMEOUT,
    )
    .await
    .map_err(|error| format!("{name}: {error}"))?;
    if !output.status.success() {
        let stderr = decode_wsl_output(&output.stderr);
        return Err(format!(
            "{name}: listener enumeration failed: {}",
            stderr.trim().chars().take(300).collect::<String>()
        ));
    }
    let text = decode_wsl_output(&output.stdout);
    Ok(parse_listener_output(&text, distribution))
}

async fn run_command(
    path: &PathBuf,
    args: &[String],
    timeout: Duration,
) -> Result<std::process::Output, String> {
    let mut command = tokio::process::Command::new(path);
    command.args(args);
    command.stdin(std::process::Stdio::null());
    command.stdout(std::process::Stdio::piped());
    command.stderr(std::process::Stdio::piped());
    // A distribution that ignores the timeout must not leave a wsl.exe behind.
    command.kill_on_drop(true);
    #[cfg(windows)]
    {
        command.creation_flags(0x0800_0000);
    }
    // WSL commands occasionally block on distro startup. Awaiting through tokio
    // keeps the call off the async worker threads, so a slow distribution cannot
    // stall the rest of the discovery scan.
    match tokio::time::timeout(timeout, command.output()).await {
        Ok(result) => result.map_err(|error| error.to_string()),
        Err(_) => Err("WSL command timed out".into()),
    }
}

/// WSL tooling often writes UTF-16LE. Handle BOM, NUL-interleaved output and
/// plain UTF-8 (custom builds and newer Windows versions).
pub fn decode_wsl_output(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return String::new();
    }
    let has_bom = bytes.starts_with(&[0xff, 0xfe]) || bytes.starts_with(&[0xfe, 0xff]);
    let nul_count = bytes.iter().filter(|byte| **byte == 0).count();
    let looks_utf16 = has_bom || (bytes.len() > 3 && nul_count > bytes.len() / 4);
    if looks_utf16 {
        let start = if bytes.starts_with(&[0xff, 0xfe]) {
            2
        } else {
            0
        };
        let units: Vec<u16> = bytes[start..]
            .chunks_exact(2)
            .map(|chunk| u16::from_le_bytes([chunk[0], chunk[1]]))
            .collect();
        String::from_utf16_lossy(&units)
            .trim_matches('\0')
            .to_string()
    } else {
        String::from_utf8_lossy(bytes)
            .trim_matches('\0')
            .to_string()
    }
}

pub fn parse_wsl_distributions(output: &str) -> Vec<WslDistribution> {
    let mut result = Vec::new();
    for line in output.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let lower = trimmed.to_ascii_lowercase();
        if lower.starts_with("name")
            || lower.contains("windows subsystem")
            || lower.contains("no installed distributions")
        {
            continue;
        }
        let is_default = trimmed.starts_with('*');
        let body = trimmed.trim_start_matches('*').trim();
        let mut tokens = body.split_whitespace();
        let Some(name) = tokens.next() else {
            continue;
        };
        let mut state = tokens.next().unwrap_or("Unknown").to_string();
        let mut version = tokens.next().unwrap_or("").to_string();
        if !version.chars().all(|ch| ch.is_ascii_digit()) {
            version = String::new();
            // Some localized builds emit only name + state.
            if state.chars().all(|ch| ch.is_ascii_digit()) {
                version = state;
                state = "Unknown".into();
            }
        }
        if name.is_empty() {
            continue;
        }
        result.push(WslDistribution {
            name: name.to_string(),
            state,
            version,
            is_default,
        });
    }
    result
}

fn parse_distribution_names(output: &str) -> Vec<WslDistribution> {
    output
        .lines()
        .map(|line| line.trim().trim_start_matches('*').trim())
        .filter(|line| !line.is_empty())
        .map(|name| WslDistribution {
            name: name.to_string(),
            state: "Unknown".into(),
            version: String::new(),
            is_default: false,
        })
        .collect()
}

pub fn parse_listener_output(output: &str, distribution: &WslDistribution) -> Vec<ProviderService> {
    // Keyed by (port, pid) so IPv4 + IPv6 rows for one process collapse into a
    // single service while genuinely separate processes on the same port stay
    // visible as a conflict.
    let mut found: BTreeMap<(u16, u32), (Option<String>, Vec<String>)> = BTreeMap::new();
    for line in output.lines() {
        let parsed = if line.trim_start().starts_with("LISTEN") {
            parse_ss_line(line)
        } else {
            parse_netstat_line(line)
        };
        if let Some((port, pid, process_name, bind_address)) = parsed {
            if port == 0 {
                continue;
            }
            let entry = found.entry((port, pid)).or_insert((None, Vec::new()));
            if entry.0.is_none() {
                entry.0 = process_name;
            }
            if !entry.1.contains(&bind_address) {
                entry.1.push(bind_address);
            }
        }
    }
    found
        .into_iter()
        .map(|((port, pid), (process_name, bind_addresses))| {
            let mut details = BTreeMap::new();
            details.insert("distribution".into(), distribution.name.clone());
            if pid != 0 {
                details.insert("wslPid".into(), pid.to_string());
            }
            if let Some(process_name) = &process_name {
                details.insert("processName".into(), process_name.clone());
            }
            details.insert("bindAddress".into(), bind_addresses.join(", "));
            if !distribution.version.is_empty() {
                details.insert("wslVersion".into(), distribution.version.clone());
            }
            let mut warnings = Vec::new();
            if process_name.is_none() {
                warnings.push("WSL did not expose process metadata for this listener (it may belong to another user or namespace).".into());
            }
            ProviderService {
                provider: "wsl".into(),
                stable_key: format!("wsl:{}:{pid}:{port}", distribution.name),
                display_hint: process_name.clone(),
                source_details: details,
                // Windows localhost forwarding is the reachability path. The
                // Linux bind address is not routable from Windows, so probe the
                // forwarded host endpoint and let the response prove HTTP.
                listeners: vec![listener("127.0.0.1", port)],
                pid: None,
                warnings,
            }
        })
        .collect()
}

fn parse_ss_line(line: &str) -> Option<(u16, u32, Option<String>, String)> {
    use regex::Regex;
    use std::sync::OnceLock;
    static SS_PID: OnceLock<Regex> = OnceLock::new();
    static SS_PROC: OnceLock<Regex> = OnceLock::new();
    let tokens: Vec<&str> = line.split_whitespace().collect();
    if tokens.len() < 4 {
        return None;
    }
    let local = tokens[3];
    let (address, port) = split_address_port(local)?;
    let pid_re = SS_PID.get_or_init(|| Regex::new(r"pid=(\d+)").unwrap());
    let proc_re = SS_PROC.get_or_init(|| Regex::new(r#"users:\(\("([^"]+)""#).unwrap());
    let pid = pid_re
        .captures(line)
        .and_then(|captures| captures.get(1))
        .and_then(|value| value.as_str().parse::<u32>().ok())
        .unwrap_or(0);
    let process = proc_re
        .captures(line)
        .and_then(|captures| captures.get(1))
        .map(|value| value.as_str().to_string());
    Some((port, pid, process, address))
}

fn parse_netstat_line(line: &str) -> Option<(u16, u32, Option<String>, String)> {
    let tokens: Vec<&str> = line.split_whitespace().collect();
    if tokens.len() < 5 {
        return None;
    }
    let protocol = tokens[0].to_ascii_lowercase();
    if !matches!(protocol.as_str(), "tcp" | "tcp6") {
        return None;
    }
    let state_index = tokens.iter().position(|token| {
        token.eq_ignore_ascii_case("listen") || token.eq_ignore_ascii_case("listening")
    })?;
    if state_index <= 1 {
        return None;
    }
    // Linux `netstat -tlnp` includes Recv-Q/Send-Q columns while minimal
    // variants omit them, so walk backwards from the state column and take the
    // first parseable local endpoint. Foreign endpoints are usually wildcard
    // with port 0 or `*`, which this skips.
    let (address, port) = tokens[1..state_index]
        .iter()
        .rev()
        .find_map(|token| split_address_port(token).filter(|(_, port)| *port != 0))?;
    let (pid, process) = tokens
        .get(state_index + 1)
        .map(|value| {
            if let Some((pid, process)) = value.split_once('/') {
                (pid.parse::<u32>().unwrap_or(0), Some(process.to_string()))
            } else {
                (value.parse::<u32>().unwrap_or(0), None)
            }
        })
        .unwrap_or((0, None));
    Some((port, pid, process, address))
}

fn split_address_port(value: &str) -> Option<(String, u16)> {
    let (address, port) = value.rsplit_once(':')?;
    let port = port.parse::<u16>().ok()?;
    let address = address.trim_matches(['[', ']']).trim();
    let address = match address {
        "*" | "" => "0.0.0.0".to_string(),
        other => other.to_string(),
    };
    Some((address, port))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn distro() -> WslDistribution {
        WslDistribution {
            name: "Ubuntu-24.04".into(),
            state: "Running".into(),
            version: "2".into(),
            is_default: true,
        }
    }

    #[test]
    fn decodes_utf16_with_bom() {
        let mut bytes = vec![0xff, 0xfe];
        for unit in "Ubuntu".encode_utf16() {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
        assert_eq!(decode_wsl_output(&bytes), "Ubuntu");
    }

    #[test]
    fn parses_verbose_distribution_list() {
        let output = "  NAME            STATE           VERSION\n* Ubuntu-24.04    Running         2\n  Debian          Stopped         2\n";
        let distributions = parse_wsl_distributions(output);
        assert_eq!(distributions.len(), 2);
        assert!(distributions[0].is_default);
        assert_eq!(distributions[0].state, "Running");
        assert_eq!(distributions[1].name, "Debian");
    }

    #[test]
    fn parses_ss_listeners() {
        let output = "State Recv-Q Send-Q Local Address:Port Peer Address:Port Process\nLISTEN 0 511 127.0.0.1:5173 0.0.0.0:* users:((\"node\",pid=1234,fd=20))\nLISTEN 0 128 [::]:8000 [::]:* users:((\"python3\",pid=998,fd=7))\n";
        let services = parse_listener_output(output, &distro());
        assert_eq!(services.len(), 2);
        assert_eq!(services[0].listeners[0].port, 5173);
        assert_eq!(
            services[0].source_details.get("wslPid").map(String::as_str),
            Some("1234")
        );
        assert_eq!(
            services[0]
                .source_details
                .get("processName")
                .map(String::as_str),
            Some("node")
        );
        assert_eq!(services[1].listeners[0].port, 8000);
    }

    #[test]
    fn parses_netstat_listeners() {
        let output = "  TCP    127.0.0.1:8000         0.0.0.0:0              LISTENING       1234\n  TCP    0.0.0.0:3000           0.0.0.0:0              LISTENING       998/python3\n";
        let services = parse_listener_output(output, &distro());
        assert_eq!(services.len(), 2);
        let python = services
            .iter()
            .find(|service| service.listeners[0].port == 3000)
            .expect("3000 listener should be parsed");
        assert_eq!(
            python.source_details.get("processName").map(String::as_str),
            Some("python3")
        );
    }

    #[test]
    fn splits_ipv6_addresses() {
        assert_eq!(split_address_port("[::1]:8443"), Some(("::1".into(), 8443)));
        assert_eq!(
            split_address_port("0.0.0.0:80"),
            Some(("0.0.0.0".into(), 80))
        );
    }
}
