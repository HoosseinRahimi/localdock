use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::error::{ApiError, ApiResult};
use crate::models::{
    DockerContainer, LogEntry, ManagedLogs, ProviderCapabilities, ProviderStatus, PublishedPort,
};
use crate::providers::{listener, ProviderService};
use crate::util::{now_rfc3339, redact_sensitive_text};

const DOCKER_TIMEOUT: Duration = Duration::from_secs(8);
const DOCKER_ACTION_TIMEOUT: Duration = Duration::from_secs(45);
const AVAILABILITY_TTL: Duration = Duration::from_secs(20);

pub struct DockerProvider {
    path: Option<PathBuf>,
    cli_version: Option<String>,
    server_version: Option<String>,
    available: bool,
    detail: Option<String>,
    checked_at: Option<Instant>,
    checked_at_string: Option<String>,
    containers: Vec<DockerContainer>,
}

impl Default for DockerProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl DockerProvider {
    pub fn new() -> Self {
        Self {
            path: crate::providers::find_executable("docker.exe")
                .or_else(|| crate::providers::find_executable("docker")),
            cli_version: None,
            server_version: None,
            available: false,
            detail: None,
            checked_at: None,
            checked_at_string: None,
            containers: Vec::new(),
        }
    }

    pub fn status(&self) -> ProviderStatus {
        ProviderStatus {
            id: "docker".into(),
            name: "Docker Engine".into(),
            description: "Containers, published ports and container logs via the Docker CLI."
                .into(),
            available: self.available,
            version: self
                .server_version
                .clone()
                .or_else(|| self.cli_version.clone()),
            detail: self.detail.clone(),
            capabilities: ProviderCapabilities {
                discovery: self.available,
                lifecycle: self.available,
                logs: self.available,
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
            self.detail = Some("Docker CLI was not found in PATH.".into());
            return false;
        };
        if self.cli_version.is_none() {
            if let Ok(output) = self
                .run_with(&path, &["--version".into()], Duration::from_secs(5))
                .await
            {
                self.cli_version = parse_cli_version(&output);
            }
        }
        match self
            .run_with(
                &path,
                &[
                    "info".into(),
                    "--format".into(),
                    "{{.ServerVersion}}".into(),
                ],
                Duration::from_secs(6),
            )
            .await
        {
            Ok(version) => {
                self.server_version = Some(version.trim().to_string());
                self.available = true;
                self.detail = Some("Docker Engine is reachable.".into());
                true
            }
            Err(error) => {
                self.available = false;
                self.detail = Some(format!(
                    "Docker CLI found, but the engine is unavailable: {error}"
                ));
                false
            }
        }
    }

    async fn run_with(
        &self,
        path: &PathBuf,
        args: &[String],
        timeout: Duration,
    ) -> Result<String, String> {
        let mut command = tokio::process::Command::new(path);
        command.args(args);
        command.stdin(std::process::Stdio::null());
        command.stdout(std::process::Stdio::piped());
        command.stderr(std::process::Stdio::piped());
        command.kill_on_drop(true);
        #[cfg(windows)]
        {
            command.creation_flags(0x0800_0000);
        }
        let output = tokio::time::timeout(timeout, command.output())
            .await
            .map_err(|_| "Docker command timed out".to_string())?
            .map_err(|err| err.to_string())?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let message = stderr.trim();
            return Err(if message.is_empty() {
                format!("Docker exited with {}", output.status)
            } else {
                message.chars().take(800).collect()
            });
        }
        Ok(String::from_utf8_lossy(&output.stdout).to_string())
    }

    async fn run(&mut self, args: &[String], timeout: Duration) -> Result<String, String> {
        let Some(path) = self.path.clone() else {
            return Err("Docker CLI was not found in PATH.".into());
        };
        self.run_with(&path, args, timeout).await
    }

    pub async fn containers(&mut self, force: bool) -> ApiResult<Vec<DockerContainer>> {
        if !self.ensure_available(force).await && force {
            return Err(ApiError::new(
                "provider_unavailable",
                self.detail
                    .clone()
                    .unwrap_or_else(|| "Docker is not available.".into()),
            ));
        }
        if !self.available {
            return Ok(Vec::new());
        }
        let output = self
            .run(
                &[
                    "ps".into(),
                    "-a".into(),
                    "--no-trunc".into(),
                    "--format".into(),
                    "{{json .}}".into(),
                ],
                DOCKER_TIMEOUT,
            )
            .await
            .map_err(|error| ApiError::new("docker_error", error))?;
        let containers = parse_container_lines(&output);
        self.containers = containers.clone();
        Ok(containers)
    }

    pub async fn scan(&mut self, force: bool) -> Result<Vec<ProviderService>, String> {
        let containers = self
            .containers(force)
            .await
            .map_err(|error| error.message)?;
        Ok(services_from_containers(&containers))
    }

    pub async fn action(
        &mut self,
        container_id: &str,
        action: &str,
        confirm: bool,
    ) -> ApiResult<String> {
        if !confirm {
            return Err(ApiError::new(
                "confirmation_required",
                "Container lifecycle actions require explicit confirmation.",
            ));
        }
        let id = crate::security::validate_container_id(container_id)?;
        let args = match action {
            "start" => vec!["start".to_string(), id.clone()],
            "stop" => vec![
                "stop".to_string(),
                "--time".to_string(),
                "10".to_string(),
                id.clone(),
            ],
            "restart" => vec![
                "restart".to_string(),
                "--time".to_string(),
                "10".to_string(),
                id.clone(),
            ],
            _ => {
                return Err(ApiError::validation(
                    "Unsupported container action. Use start, stop or restart.",
                ))
            }
        };
        self.run(&args, DOCKER_ACTION_TIMEOUT)
            .await
            .map_err(|error| ApiError::new("docker_error", error))?;
        let _ = self.containers(true).await;
        Ok(format!("Container {action} requested."))
    }

    pub async fn logs(&mut self, container_id: &str, tail: usize) -> ApiResult<ManagedLogs> {
        let id = crate::security::validate_container_id(container_id)?;
        let tail = tail.clamp(10, 2000).to_string();
        let output = self
            .run(
                &[
                    "logs".into(),
                    "--timestamps".into(),
                    "--tail".into(),
                    tail,
                    "--".into(),
                    id.clone(),
                ],
                DOCKER_TIMEOUT,
            )
            .await
            .map_err(|error| ApiError::new("docker_error", error))?;
        let mut entries = Vec::new();
        for (index, line) in output.lines().enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            let (timestamp, text) = split_timestamp(line);
            entries.push(LogEntry {
                seq: index as u64 + 1,
                timestamp,
                stream: "stdout".into(),
                text: redact_sensitive_text(text),
            });
        }
        Ok(ManagedLogs {
            service_id: id,
            entries,
            truncated: false,
        })
    }
}

fn parse_cli_version(output: &str) -> Option<String> {
    let line = output.lines().next()?.trim();
    line.strip_prefix("Docker version ")
        .and_then(|rest| rest.split(',').next())
        .map(|value| value.trim().to_string())
}

fn split_timestamp(line: &str) -> (String, &str) {
    if let Some((timestamp, rest)) = line.split_once(' ') {
        if chrono::DateTime::parse_from_rfc3339(timestamp).is_ok() {
            return (timestamp.to_string(), rest);
        }
    }
    (now_rfc3339(), line)
}

pub fn parse_container_lines(output: &str) -> Vec<DockerContainer> {
    output
        .lines()
        .filter(|line| !line.trim().is_empty())
        .filter_map(|line| {
            let value: Value = serde_json::from_str(line).ok()?;
            Some(container_from_json(&value))
        })
        .collect()
}

fn container_from_json(value: &Value) -> DockerContainer {
    let id = string_field(value, "ID").unwrap_or_default();
    let name = string_field(value, "Names")
        .or_else(|| string_field(value, "Name"))
        .unwrap_or_else(|| id.chars().take(12).collect());
    let labels = parse_labels(value);
    DockerContainer {
        id,
        name,
        image: string_field(value, "Image").unwrap_or_default(),
        state: string_field(value, "State").unwrap_or_default(),
        status: string_field(value, "Status").unwrap_or_default(),
        ports: string_field(value, "Ports")
            .map(|ports| parse_published_ports(&ports))
            .unwrap_or_default(),
        created_at: string_field(value, "CreatedAt").unwrap_or_default(),
        compose_project: labels.get("com.docker.compose.project").cloned(),
        compose_service: labels.get("com.docker.compose.service").cloned(),
    }
}

fn parse_labels(value: &Value) -> HashMap<String, String> {
    let mut result = HashMap::new();
    if let Some(labels) = value.get("Labels").and_then(|labels| labels.as_str()) {
        for pair in labels.split(',') {
            if let Some((key, value)) = pair.split_once('=') {
                result.insert(key.trim().to_string(), value.trim().to_string());
            }
        }
    }
    result
}

fn string_field(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(|field| match field {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    })
}

/// Parse Docker's compact port summary:
/// `0.0.0.0:8080->80/tcp, [::]:8080->80/tcp, 127.0.0.1:5432->5432/tcp`
pub fn parse_published_ports(summary: &str) -> Vec<PublishedPort> {
    use regex::Regex;
    use std::sync::OnceLock;
    static PORT_RE: OnceLock<Regex> = OnceLock::new();
    let re = PORT_RE.get_or_init(|| {
        Regex::new(
            r"(?:(?P<host>\[[0-9a-fA-F:]+\]|[0-9a-fA-F:.]+):)?(?P<hostport>\d+)->(?P<container>\d+)/(?P<proto>tcp|udp)",
        )
        .expect("valid docker port regex")
    });
    let mut result = Vec::new();
    for captures in re.captures_iter(summary) {
        let Some(host_port) = captures.name("hostport") else {
            continue;
        };
        let Ok(host_port) = host_port.as_str().parse::<u16>() else {
            continue;
        };
        let Some(container_port) = captures
            .name("container")
            .and_then(|value| value.as_str().parse::<u16>().ok())
        else {
            continue;
        };
        let host_ip = captures
            .name("host")
            .map(|value| value.as_str().trim_matches(['[', ']']).to_string())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| "0.0.0.0".into());
        let protocol = captures
            .name("proto")
            .map(|value| value.as_str().to_string())
            .unwrap_or_else(|| "tcp".into());
        let candidate = PublishedPort {
            host_ip,
            host_port,
            container_port,
            protocol,
        };
        if !result.iter().any(|existing: &PublishedPort| {
            existing.host_ip == candidate.host_ip
                && existing.host_port == candidate.host_port
                && existing.container_port == candidate.container_port
                && existing.protocol == candidate.protocol
        }) {
            result.push(candidate);
        }
    }
    result
}

pub fn services_from_containers(containers: &[DockerContainer]) -> Vec<ProviderService> {
    let mut services = Vec::new();
    for container in containers {
        if !container.state.eq_ignore_ascii_case("running") {
            continue;
        }
        let mut by_port: HashMap<u16, Vec<PublishedPort>> = HashMap::new();
        for port in &container.ports {
            if port.protocol.eq_ignore_ascii_case("tcp") {
                by_port
                    .entry(port.host_port)
                    .or_default()
                    .push(port.clone());
            }
        }
        for (host_port, mappings) in by_port {
            let mut listeners = Vec::new();
            for mapping in &mappings {
                let entry = listener(&mapping.host_ip, mapping.host_port);
                if !listeners
                    .iter()
                    .any(|existing: &crate::models::ListenerEndpoint| {
                        existing.address == entry.address && existing.port == entry.port
                    })
                {
                    listeners.push(entry);
                }
            }
            if listeners.is_empty() {
                listeners.push(listener("0.0.0.0", host_port));
            }
            let mut details = BTreeMap::new();
            details.insert(
                "containerId".into(),
                container.id.chars().take(12).collect(),
            );
            details.insert("containerName".into(), container.name.clone());
            details.insert("image".into(), container.image.clone());
            details.insert("containerState".into(), container.state.clone());
            details.insert(
                "containerPort".into(),
                mappings
                    .first()
                    .map(|mapping| mapping.container_port.to_string())
                    .unwrap_or_default(),
            );
            if let Some(project) = &container.compose_project {
                details.insert("composeProject".into(), project.clone());
            }
            if let Some(service) = &container.compose_service {
                details.insert("composeService".into(), service.clone());
            }
            let stable_key = format!(
                "docker:{}:{}:{}",
                container.id,
                host_port,
                mappings.first().map(|m| m.container_port).unwrap_or(0)
            );
            services.push(ProviderService {
                provider: "docker".into(),
                stable_key,
                display_hint: Some(container.name.clone()),
                source_details: details,
                listeners,
                pid: None,
                warnings: Vec::new(),
            });
        }
    }
    services.sort_by(|a, b| {
        a.listeners
            .first()
            .map(|l| l.port)
            .cmp(&b.listeners.first().map(|l| l.port))
    });
    services
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_published_ports() {
        let ports = parse_published_ports(
            "0.0.0.0:8080->80/tcp, [::]:8080->80/tcp, 127.0.0.1:5432->5432/tcp, 0.0.0.0:5353->53/udp",
        );
        assert_eq!(ports.len(), 4);
        assert_eq!(ports[0].host_ip, "0.0.0.0");
        assert_eq!(ports[0].host_port, 8080);
        assert_eq!(ports[0].container_port, 80);
        assert_eq!(ports[1].host_ip, "::");
        assert_eq!(ports[3].protocol, "udp");
    }

    #[test]
    fn parses_container_json_and_compose_labels() {
        let json = r#"{"ID":"abcdef0123456789","Names":"redis-dev","Image":"redis:7","State":"running","Status":"Up 2 hours","Ports":"0.0.0.0:6379->6379/tcp","CreatedAt":"2026-01-01 00:00:00 +0000 UTC","Labels":"com.docker.compose.project=shop,com.docker.compose.service=cache"}"#;
        let containers = parse_container_lines(json);
        assert_eq!(containers.len(), 1);
        assert_eq!(containers[0].name, "redis-dev");
        assert_eq!(containers[0].compose_project.as_deref(), Some("shop"));
        assert_eq!(containers[0].ports[0].host_port, 6379);
    }

    #[test]
    fn stopped_containers_produce_no_listening_service() {
        let container = DockerContainer {
            id: "abc".into(),
            name: "stopped".into(),
            image: "nginx".into(),
            state: "exited".into(),
            status: "Exited".into(),
            ports: vec![PublishedPort {
                host_ip: "0.0.0.0".into(),
                host_port: 80,
                container_port: 80,
                protocol: "tcp".into(),
            }],
            created_at: String::new(),
            compose_project: None,
            compose_service: None,
        };
        assert!(services_from_containers(&[container]).is_empty());
    }

    #[test]
    fn creates_one_service_per_published_tcp_port() {
        let container = DockerContainer {
            id: "abcdef".into(),
            name: "grafana".into(),
            image: "grafana/grafana".into(),
            state: "running".into(),
            status: "Up".into(),
            ports: vec![
                PublishedPort {
                    host_ip: "0.0.0.0".into(),
                    host_port: 3000,
                    container_port: 3000,
                    protocol: "tcp".into(),
                },
                PublishedPort {
                    host_ip: "0.0.0.0".into(),
                    host_port: 3001,
                    container_port: 3001,
                    protocol: "tcp".into(),
                },
            ],
            created_at: String::new(),
            compose_project: None,
            compose_service: None,
        };
        let services = services_from_containers(&[container]);
        assert_eq!(services.len(), 2);
        assert_eq!(
            services[0].source_details.get("image").map(String::as_str),
            Some("grafana/grafana")
        );
    }
}
