use std::collections::BTreeMap;

use crate::discovery::http_probe::ProbeOutcome;
use crate::models::{Evidence, EvidenceKind, Framework, ProcessAccess, ProcessInfo, ServiceKind};

#[derive(Debug, Clone)]
pub struct Classification {
    pub kind: ServiceKind,
    pub framework: Option<Framework>,
    pub confidence: f32,
    pub evidence: Vec<Evidence>,
    pub warnings: Vec<String>,
    pub name: String,
    pub title: Option<String>,
}

pub struct ClassifyInput<'a> {
    pub process: Option<&'a ProcessInfo>,
    pub probe: &'a ProbeOutcome,
    pub port: u16,
    pub provider: &'a str,
    pub source_details: &'a BTreeMap<String, String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Family {
    DevServer,
    WebDashboard,
    HttpApi,
    Database,
    Infrastructure,
}

pub fn classify(input: ClassifyInput<'_>) -> Classification {
    let process_text = input
        .process
        .map(|process| {
            format!(
                "{} {} {}",
                process.name,
                process.exe_path.as_deref().unwrap_or(""),
                process.command_line.as_deref().unwrap_or("")
            )
            .to_ascii_lowercase()
        })
        .unwrap_or_default();
    let source_text = input
        .source_details
        .values()
        .cloned()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase();
    let headers = input.probe.headers_lower();
    let body = input.probe.body_lower();
    let title = input
        .probe
        .title
        .clone()
        .or_else(|| crate::discovery::http_probe::extract_title(&input.probe.body_excerpt));
    let all = format!("{process_text} {source_text} {headers} {body}");

    let mut evidence: Vec<Evidence> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();
    let mut detections: Vec<(Framework, Family, f32, Evidence)> = Vec::new();

    detect_frameworks(
        input.process,
        input.probe,
        &process_text,
        &source_text,
        &headers,
        &body,
        &all,
        &mut detections,
        &mut evidence,
    );

    // Provider metadata is concrete evidence but never sufficient by itself for
    // an endpoint's HTTP category.
    if !source_text.is_empty() {
        let provider_label = if input.provider == "docker" {
            "Docker container metadata"
        } else if input.provider == "wsl" {
            "WSL process metadata"
        } else {
            "Provider metadata"
        };
        let detail = input
            .source_details
            .iter()
            .map(|(key, value)| format!("{key}={value}"))
            .collect::<Vec<_>>()
            .join(", ");
        evidence.push(Evidence {
            kind: EvidenceKind::Provider,
            label: provider_label.into(),
            detail: detail.chars().take(240).collect(),
            weight: 0.35,
        });
    }

    detections.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal));
    let best = detections.first().cloned();
    if let Some((framework, family, weight, detection)) = best {
        evidence.push(detection);
        if port_convention_for(framework) == Some(input.port) {
            evidence.push(Evidence {
                kind: EvidenceKind::PortConvention,
                label: "Port convention".into(),
                detail: format!(
                    "Port {} is commonly used by {} (supporting evidence only)",
                    input.port,
                    framework.label()
                ),
                weight: 0.05,
            });
        }
        let mut kind = match family {
            Family::Database => ServiceKind::Database,
            Family::Infrastructure => ServiceKind::Infrastructure,
            Family::DevServer => ServiceKind::DevServer,
            Family::WebDashboard => {
                if input.probe.is_http {
                    ServiceKind::WebDashboard
                } else {
                    ServiceKind::UnknownTcp
                }
            }
            Family::HttpApi => {
                if !input.probe.is_http {
                    ServiceKind::UnknownTcp
                } else if input.probe.is_html() && !input.probe.is_json() {
                    ServiceKind::WebDashboard
                } else {
                    ServiceKind::HttpApi
                }
            }
        };
        // A development-server process that failed its probe is still a
        // development server, but it is not a web dashboard.
        if !input.probe.is_http
            && !matches!(
                family,
                Family::Database | Family::Infrastructure | Family::DevServer
            )
        {
            kind = ServiceKind::UnknownTcp;
        }
        if kind == ServiceKind::DevServer && !input.probe.is_http {
            warnings.push(
                "The TCP listener did not answer an HTTP probe; the dashboard URL is unavailable."
                    .into(),
            );
        }
        let confidence = (0.58 + weight + if input.probe.is_http { 0.18 } else { 0.0 }).min(0.99);
        let title = title.filter(|value| !value.trim().is_empty());
        let name = title
            .as_deref()
            .map(sanitize_name)
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| format!("{} on :{}", framework.label(), input.port));
        append_process_warnings(input.process, &mut warnings);
        append_tls_warning(input.probe, &mut warnings);
        evidence.sort_by(|a, b| {
            b.weight
                .partial_cmp(&a.weight)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        evidence.truncate(8);
        return Classification {
            kind,
            framework: Some(framework),
            confidence,
            evidence,
            warnings,
            name,
            title,
        };
    }

    append_process_warnings(input.process, &mut warnings);
    append_tls_warning(input.probe, &mut warnings);

    if input.probe.is_http {
        let kind = if input.probe.is_html() {
            ServiceKind::WebDashboard
        } else if input.probe.is_json() {
            ServiceKind::HttpApi
        } else if matches!(input.probe.status, Some(300..=399)) {
            ServiceKind::WebDashboard
        } else {
            ServiceKind::HttpApi
        };
        let label = if input.probe.is_html() {
            "HTTP response contains HTML"
        } else if input.probe.is_json() {
            "HTTP response contains JSON"
        } else {
            "TCP endpoint answered an HTTP request"
        };
        let detail = match input.probe.status {
            Some(status) => format!(
                "HTTP {status} from {}",
                input.probe.url.as_deref().unwrap_or("listener")
            ),
            None => "HTTP response received".into(),
        };
        evidence.push(Evidence {
            kind: if input.probe.is_html() || input.probe.is_json() {
                EvidenceKind::HttpContent
            } else {
                EvidenceKind::HttpHeader
            },
            label: label.into(),
            detail,
            weight: 0.6,
        });
        let title = title.filter(|value| !value.trim().is_empty());
        let name = title
            .as_deref()
            .map(sanitize_name)
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| {
                if kind == ServiceKind::HttpApi {
                    format!("HTTP API on :{}", input.port)
                } else {
                    format!("Web dashboard on :{}", input.port)
                }
            });
        evidence.sort_by(|a, b| {
            b.weight
                .partial_cmp(&a.weight)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        return Classification {
            kind,
            framework: None,
            confidence: 0.64,
            evidence,
            warnings,
            name,
            title,
        };
    }

    // Process-only evidence for pure database and infrastructure processes.
    if let Some((framework, family, _)) =
        detect_database_or_infrastructure(&process_text, &source_text)
    {
        let kind = if family == Family::Database {
            ServiceKind::Database
        } else {
            ServiceKind::Infrastructure
        };
        evidence.push(Evidence {
            kind: EvidenceKind::ProcessName,
            label: "Process identity".into(),
            detail: format!(
                "{} matches {}",
                input.process.map(|p| p.name.as_str()).unwrap_or("service"),
                framework.label()
            ),
            weight: 0.8,
        });
        let name = framework.label().to_string();
        if !input.probe.is_http {
            warnings.push(
                "This listener does not appear to serve HTTP; it is shown as a TCP service.".into(),
            );
        }
        return Classification {
            kind,
            framework: Some(framework),
            confidence: 0.88,
            evidence,
            warnings,
            name,
            title,
        };
    }

    let name = input
        .process
        .map(|process| friendly_process_name(&process.name, input.port))
        .unwrap_or_else(|| format!("TCP service on :{}", input.port));
    if input.probe.probed {
        warnings.push("No HTTP response was received within the probe timeout.".into());
    }
    Classification {
        kind: ServiceKind::UnknownTcp,
        framework: None,
        confidence: 0.3,
        evidence,
        warnings,
        name,
        title,
    }
}

#[allow(clippy::too_many_arguments)]
fn detect_frameworks(
    process: Option<&ProcessInfo>,
    probe: &ProbeOutcome,
    process_text: &str,
    source_text: &str,
    headers: &str,
    body: &str,
    all: &str,
    detections: &mut Vec<(Framework, Family, f32, Evidence)>,
    evidence: &mut Vec<Evidence>,
) {
    let mut add = |framework: Framework,
                   family: Family,
                   weight: f32,
                   kind: EvidenceKind,
                   label: &str,
                   detail: String| {
        detections.push((
            framework,
            family,
            weight,
            Evidence {
                kind,
                label: label.into(),
                detail: detail.chars().take(240).collect(),
                weight,
            },
        ));
    };

    // Process-only identity for non-HTTP server processes is handled later, but
    // strong process matches are also useful when the endpoint does answer HTTP.
    if let Some((framework, family, _)) =
        detect_database_or_infrastructure(process_text, source_text)
    {
        add(
            framework,
            family,
            0.95,
            EvidenceKind::ProcessName,
            "Process identity",
            format!(
                "{} matched {}",
                process.map(|p| p.name.as_str()).unwrap_or("listener"),
                framework.label()
            ),
        );
    }

    if contains_any(process_text, &["vite", "vite.js"])
        || contains_any(all, &["/@vite/client", "vite/modulepreload"])
    {
        add(
            Framework::Vite,
            Family::DevServer,
            0.9,
            EvidenceKind::CommandLine,
            "Vite process/response",
            "Vite development server signature".into(),
        );
    }
    if contains_any(process_text, &["react-scripts", "react-dom"])
        || contains_any(all, &["data-reactroot", "__react_devtools", "react-dom"])
    {
        add(
            Framework::React,
            Family::DevServer,
            0.78,
            EvidenceKind::CommandLine,
            "React toolchain",
            "React runtime or dev-server signature".into(),
        );
    }
    if contains_any(
        process_text,
        &["next-server", "next dev", "next start", "next/dist"],
    ) || headers.contains("x-powered-by: next.js")
        || body.contains("__next_data__")
    {
        add(
            Framework::NextJs,
            Family::DevServer,
            0.92,
            EvidenceKind::CommandLine,
            "Next.js server",
            "Next.js command or response signature".into(),
        );
    }
    if contains_any(process_text, &["@angular/cli", "ng serve", "angular.json"])
        || contains_any(all, &["ng-version"])
    {
        add(
            Framework::Angular,
            Family::DevServer,
            0.86,
            EvidenceKind::CommandLine,
            "Angular CLI",
            "Angular development server signature".into(),
        );
    }
    if contains_any(process_text, &["vue-cli-service", "@vue/cli"])
        || (contains_any(process_text, &["vite"]) && contains_any(all, &["data-v-"]))
    {
        add(
            Framework::Vue,
            Family::DevServer,
            0.8,
            EvidenceKind::CommandLine,
            "Vue toolchain",
            "Vue development signature".into(),
        );
    }
    if contains_any(process_text, &["uvicorn", "fastapi"])
        || contains_any(headers, &["server: uvicorn"])
        || body.contains("fastapi")
    {
        add(
            Framework::FastApi,
            Family::HttpApi,
            0.9,
            EvidenceKind::CommandLine,
            "FastAPI/Uvicorn",
            "FastAPI or Uvicorn signature".into(),
        );
    }
    if contains_any(process_text, &["flask run", "flask.exe"])
        || headers.contains("server: werkzeug")
    {
        add(
            Framework::Flask,
            Family::HttpApi,
            0.86,
            EvidenceKind::CommandLine,
            "Flask/Werkzeug",
            "Flask or Werkzeug signature".into(),
        );
    }
    if contains_any(process_text, &["manage.py runserver", "django", "wsgiref"]) {
        add(
            Framework::Django,
            Family::HttpApi,
            0.86,
            EvidenceKind::CommandLine,
            "Django",
            "Django development server signature".into(),
        );
    }
    if headers.contains("x-powered-by: express") || contains_any(process_text, &["express"]) {
        add(
            Framework::Express,
            Family::HttpApi,
            0.78,
            EvidenceKind::HttpHeader,
            "Express",
            "Express response/process signature".into(),
        );
    }
    if contains_any(process_text, &["nest start", "@nestjs", "nest.js"]) {
        add(
            Framework::NestJs,
            Family::HttpApi,
            0.86,
            EvidenceKind::CommandLine,
            "NestJS",
            "NestJS process signature".into(),
        );
    }
    if contains_any(process_text, &["spring-boot", "springframework", "bootrun"])
        || body.contains("whitelabel error page")
    {
        add(
            Framework::SpringBoot,
            Family::HttpApi,
            0.87,
            EvidenceKind::CommandLine,
            "Spring Boot",
            "Spring Boot runtime signature".into(),
        );
    }
    if headers.contains("server: kestrel")
        || (process
            .map(|p| p.name.to_ascii_lowercase().contains("dotnet"))
            .unwrap_or(false)
            && headers.contains("aspnet"))
    {
        add(
            Framework::AspNetCore,
            Family::HttpApi,
            0.86,
            EvidenceKind::HttpHeader,
            "ASP.NET Core/Kestrel",
            "Kestrel server response signature".into(),
        );
    }
    if matches!(
        process.map(|p| p.name.to_ascii_lowercase()).as_deref(),
        Some("dotnet.exe") | Some("dotnet")
    ) && body.contains("aspnet")
    {
        add(
            Framework::AspNetCore,
            Family::HttpApi,
            0.72,
            EvidenceKind::ProcessName,
            ".NET host",
            "ASP.NET Core response signature".into(),
        );
    }
    if contains_any(
        process_text,
        &[
            "jupyter-lab",
            "jupyter lab",
            "jupyter-notebook",
            "jupyter notebook",
        ],
    ) || body.contains("_jupyter")
        || title_contains(probe, "jupyter")
    {
        add(
            Framework::JupyterLab,
            Family::WebDashboard,
            0.9,
            EvidenceKind::CommandLine,
            "JupyterLab",
            "JupyterLab process or page signature".into(),
        );
    }
    if contains_any(process_text, &["streamlit"])
        || body.contains("streamlit")
        || title_contains(probe, "streamlit")
    {
        add(
            Framework::Streamlit,
            Family::WebDashboard,
            0.9,
            EvidenceKind::CommandLine,
            "Streamlit",
            "Streamlit process or page signature".into(),
        );
    }
    if contains_any(process_text, &["gradio"])
        || body.contains("gradio")
        || title_contains(probe, "gradio")
    {
        add(
            Framework::Gradio,
            Family::WebDashboard,
            0.88,
            EvidenceKind::CommandLine,
            "Gradio",
            "Gradio process or page signature".into(),
        );
    }
    if contains_any(process_text, &["grafana-server", "grafana"])
        || body.contains("grafana")
        || title_contains(probe, "grafana")
    {
        add(
            Framework::Grafana,
            Family::WebDashboard,
            0.92,
            EvidenceKind::ProcessName,
            "Grafana",
            "Grafana process or page signature".into(),
        );
    }
    if contains_any(process_text, &["prometheus"]) || title_contains(probe, "prometheus") {
        add(
            Framework::Prometheus,
            Family::WebDashboard,
            0.9,
            EvidenceKind::ProcessName,
            "Prometheus",
            "Prometheus process or page signature".into(),
        );
    }
    if contains_any(process_text, &["ollama"])
        || headers.contains("ollama")
        || body.contains("ollama")
    {
        add(
            Framework::Ollama,
            Family::WebDashboard,
            0.88,
            EvidenceKind::ProcessName,
            "Ollama",
            "Ollama process or response signature".into(),
        );
    }
    if body.contains("open webui")
        || title_contains(probe, "open webui")
        || contains_any(source_text, &["open-webui", "open_webui"])
    {
        add(
            Framework::OpenWebUi,
            Family::WebDashboard,
            0.9,
            EvidenceKind::HttpContent,
            "Open WebUI",
            "Open WebUI page or container signature".into(),
        );
    }
    if contains_any(process_text, &["nginx"]) {
        add(
            Framework::Nginx,
            Family::Infrastructure,
            0.82,
            EvidenceKind::ProcessName,
            "nginx",
            "nginx process".into(),
        );
    }
    if contains_any(process_text, &["caddy"]) {
        add(
            Framework::Caddy,
            Family::Infrastructure,
            0.82,
            EvidenceKind::ProcessName,
            "Caddy",
            "Caddy process".into(),
        );
    }
    if contains_any(
        process_text,
        &["com.docker.backend", "dockerd", "docker desktop"],
    ) {
        add(
            Framework::Docker,
            Family::Infrastructure,
            0.8,
            EvidenceKind::ProcessName,
            "Docker",
            "Docker engine process".into(),
        );
    }

    if process.is_some() && evidence.is_empty() && probe.is_http {
        evidence.push(Evidence {
            kind: EvidenceKind::HttpHeader,
            label: "HTTP surface".into(),
            detail: "The local listener answered an HTTP request".into(),
            weight: 0.3,
        });
    }
}

fn detect_database_or_infrastructure(
    process_text: &str,
    source_text: &str,
) -> Option<(Framework, Family, f32)> {
    let text = format!("{process_text} {source_text}");
    let database = [
        (
            Framework::PostgreSql,
            &["postgres", "postmaster", "pg_ctl"][..],
        ),
        (Framework::MySql, &["mysqld", "mariadbd", "mysql"][..]),
        (
            Framework::Redis,
            &["redis-server", "redis-server.exe", "redis"][..],
        ),
        (Framework::MongoDb, &["mongod", "mongodb"][..]),
    ];
    for (framework, needles) in database {
        if contains_any(&text, needles) {
            return Some((framework, Family::Database, 0.95));
        }
    }
    let infrastructure = [
        (Framework::Nginx, &["nginx"][..]),
        (Framework::Caddy, &["caddy"][..]),
        (
            Framework::Docker,
            &[
                "com.docker.backend",
                "dockerd",
                "docker desktop",
                "docker-proxy",
            ][..],
        ),
    ];
    for (framework, needles) in infrastructure {
        if contains_any(&text, needles) {
            return Some((framework, Family::Infrastructure, 0.9));
        }
    }
    let system = ["svchost", "system", "services", "lsass", "rpcss", "wininit"];
    if contains_any(process_text, &system) {
        return None; // system listeners stay unknown unless HTTP says otherwise
    }
    None
}

fn contains_any(haystack: &str, needles: &[&str]) -> bool {
    needles.iter().any(|needle| haystack.contains(needle))
}

fn title_contains(probe: &ProbeOutcome, needle: &str) -> bool {
    probe
        .title
        .as_deref()
        .map(|title| title.to_ascii_lowercase().contains(needle))
        .unwrap_or(false)
}

fn port_convention_for(framework: Framework) -> Option<u16> {
    match framework {
        Framework::Vite => Some(5173),
        Framework::NextJs | Framework::Express | Framework::NestJs => Some(3000),
        Framework::Angular => Some(4200),
        Framework::FastApi | Framework::Django => Some(8000),
        Framework::Flask => Some(5000),
        Framework::SpringBoot => Some(8080),
        Framework::AspNetCore => Some(5000),
        Framework::JupyterLab => Some(8888),
        Framework::Streamlit => Some(8501),
        Framework::Gradio => Some(7860),
        Framework::Grafana => Some(3000),
        Framework::Prometheus => Some(9090),
        Framework::Ollama => Some(11434),
        Framework::PostgreSql => Some(5432),
        Framework::MySql => Some(3306),
        Framework::Redis => Some(6379),
        Framework::MongoDb => Some(27017),
        _ => None,
    }
}

fn append_process_warnings(process: Option<&ProcessInfo>, warnings: &mut Vec<String>) {
    match process {
        None => warnings.push(
            "The owning process could not be identified. The listener is still shown; process controls are unavailable.".into(),
        ),
        Some(process) => {
            if matches!(process.access, ProcessAccess::Denied) {
                warnings.push(
                    "Windows denied process inspection. Metadata may be incomplete and process controls are disabled.".into(),
                );
            } else if matches!(process.access, ProcessAccess::Limited) {
                warnings.push("Some process metadata is unavailable due to Windows permissions.".into());
            }
            if process.is_critical {
                warnings.push("This is a protected Windows process; LocalDock will not stop it.".into());
            }
        }
    }
}

fn append_tls_warning(probe: &ProbeOutcome, warnings: &mut Vec<String>) {
    if probe.tls_error {
        warnings.push(
            "TLS certificate validation failed. LocalDock never disables certificate validation; use a trusted local certificate for embedded viewing.".into(),
        );
    }
}

fn sanitize_name(value: &str) -> String {
    value
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim_matches(['-', '|', '·', '—'])
        .chars()
        .take(96)
        .collect()
}

fn friendly_process_name(name: &str, port: u16) -> String {
    let lower = name.to_ascii_lowercase();
    let stem = lower.strip_suffix(".exe").unwrap_or(&lower);
    match stem {
        "node" => "Node.js service".into(),
        "python" | "python3" => "Python service".into(),
        "dotnet" => ".NET service".into(),
        "java" | "javaw" => "Java service".into(),
        "ruby" => "Ruby service".into(),
        "php" | "php-cgi" => "PHP service".into(),
        "go" => "Go service".into(),
        _ => {
            let mut chars = stem.chars();
            match chars.next() {
                Some(first) if first.is_ascii_alphabetic() => {
                    let rest: String = chars.collect();
                    format!(
                        "{}{} service on :{}",
                        first.to_ascii_uppercase(),
                        rest,
                        port
                    )
                }
                _ => format!("TCP service on :{port}"),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{ProcessAccess, ProcessInfo, ServiceKind};

    fn process(name: &str, cmd: &str) -> ProcessInfo {
        ProcessInfo {
            pid: 1234,
            parent_pid: None,
            name: name.into(),
            exe_path: Some(format!("C:\\tools\\{name}")),
            command_line: Some(cmd.into()),
            working_dir: None,
            status: "running".into(),
            start_time: Some(1_700_000_000),
            cpu_percent: 0.4,
            memory_bytes: 20_000_000,
            listening_ports: vec![5173],
            access: ProcessAccess::Full,
            is_critical: false,
            managed_service_id: None,
            child_pids: vec![],
        }
    }

    fn http(status: u16, html: &str) -> ProbeOutcome {
        ProbeOutcome {
            probed: true,
            is_http: true,
            protocol: Some(crate::models::HttpProtocol::Http),
            url: Some("http://127.0.0.1:5173/".into()),
            status: Some(status),
            content_type: Some("text/html".into()),
            body_excerpt: html.into(),
            ..ProbeOutcome::default()
        }
    }

    fn input<'a>(process: Option<&'a ProcessInfo>, probe: &'a ProbeOutcome) -> ClassifyInput<'a> {
        use std::sync::OnceLock;
        static EMPTY_DETAILS: OnceLock<BTreeMap<String, String>> = OnceLock::new();
        ClassifyInput {
            process,
            probe,
            port: 5173,
            provider: "windows",
            source_details: EMPTY_DETAILS.get_or_init(BTreeMap::new),
        }
    }

    #[test]
    fn detects_vite_as_dev_server() {
        let process = process("node.exe", "node C:\\dev\\node_modules\\vite\\bin\\vite.js");
        let probe = http(
            200,
            "<html><title>Vite + React</title><script src=\"/@vite/client\"></script></html>",
        );
        let result = classify(input(Some(&process), &probe));
        assert_eq!(result.kind, ServiceKind::DevServer);
        assert_eq!(result.framework, Some(Framework::Vite));
        assert!(result.confidence > 0.8);
        assert!(result
            .evidence
            .iter()
            .any(|e| e.kind == EvidenceKind::CommandLine));
    }

    #[test]
    fn detects_postgres_without_http_and_does_not_call_it_dashboard() {
        let process = process(
            "postgres.exe",
            "\"C:\\PostgreSQL\\bin\\postgres.exe\" -D data",
        );
        let probe = ProbeOutcome {
            probed: true,
            is_http: false,
            error: Some("connection reset".into()),
            ..ProbeOutcome::default()
        };
        let result = classify(ClassifyInput {
            port: 5432,
            ..input(Some(&process), &probe)
        });
        assert_eq!(result.kind, ServiceKind::Database);
        assert!(result.framework == Some(Framework::PostgreSql));
    }

    #[test]
    fn unknown_port_alone_is_not_classified() {
        let probe = ProbeOutcome {
            probed: true,
            is_http: false,
            ..ProbeOutcome::default()
        };
        let result = classify(ClassifyInput {
            port: 5432,
            ..input(None, &probe)
        });
        assert_eq!(result.kind, ServiceKind::UnknownTcp);
        assert_eq!(result.framework, None);
    }

    #[test]
    fn generic_html_is_dashboard() {
        let probe = http(200, "<!doctype html><html><title>My Admin</title></html>");
        let result = classify(input(None, &probe));
        assert_eq!(result.kind, ServiceKind::WebDashboard);
        assert_eq!(result.name, "My Admin");
    }

    #[test]
    fn generic_json_is_api() {
        let mut probe = http(200, "{\"ok\":true}");
        probe.content_type = Some("application/json".into());
        let result = classify(input(None, &probe));
        assert_eq!(result.kind, ServiceKind::HttpApi);
    }

    #[test]
    fn tls_error_is_reported_without_weakening_policy() {
        let mut probe = http(200, "<html>App</html>");
        probe.tls_error = true;
        let result = classify(input(None, &probe));
        assert!(result.warnings.iter().any(|w| w.contains("TLS")));
    }

    #[test]
    fn limited_process_access_produces_warning() {
        let mut process = process("node.exe", "node server.js");
        process.access = ProcessAccess::Denied;
        let probe = http(200, "<html><title>App</title></html>");
        let result = classify(input(Some(&process), &probe));
        assert!(result.warnings.iter().any(|w| w.contains("denied")));
    }

    #[test]
    fn references_fastapi_from_command_line_and_json_body() {
        let process = process("python.exe", "python -m uvicorn main:app --port 8000");
        let mut probe = http(200, r#"{"title":"FastAPI","version":"0.1.0"}"#);
        probe.content_type = Some("application/json".into());
        let result = classify(ClassifyInput {
            port: 8000,
            ..input(Some(&process), &probe)
        });
        assert_eq!(result.framework, Some(Framework::FastApi));
        assert_eq!(result.kind, ServiceKind::HttpApi);
    }

    #[test]
    fn references_grafana_from_page_title() {
        let probe = http(
            200,
            "<html><head><title>Grafana</title></head><body>Loading</body></html>",
        );
        let result = classify(input(None, &probe));
        assert_eq!(result.framework, Some(Framework::Grafana));
        assert_eq!(result.kind, ServiceKind::WebDashboard);
    }

    #[test]
    fn references_nginx_from_process_name() {
        let process = process("nginx.exe", "nginx.exe -g daemon off;");
        let probe = ProbeOutcome {
            probed: true,
            is_http: false,
            error: Some("connection reset".into()),
            ..ProbeOutcome::default()
        };
        let result = classify(ClassifyInput {
            port: 8080,
            ..input(Some(&process), &probe)
        });
        assert_eq!(result.framework, Some(Framework::Nginx));
    }
}
