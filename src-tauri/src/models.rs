use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Stable identifier for the provider that produced a service.
pub const PROVIDER_WINDOWS: &str = "windows";
pub const PROVIDER_WSL: &str = "wsl";
pub const PROVIDER_DOCKER: &str = "docker";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum IpFamily {
    Ipv4,
    Ipv6,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BindScope {
    Loopback,
    AnyInterface,
    Interface,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AccessLevel {
    Full,
    Limited,
    Denied,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ServiceKind {
    WebDashboard,
    HttpApi,
    DevServer,
    Database,
    Infrastructure,
    UnknownTcp,
}

impl ServiceKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::WebDashboard => "web-dashboard",
            Self::HttpApi => "http-api",
            Self::DevServer => "dev-server",
            Self::Database => "database",
            Self::Infrastructure => "infrastructure",
            Self::UnknownTcp => "unknown-tcp",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Framework {
    React,
    Vite,
    NextJs,
    Angular,
    Vue,
    FastApi,
    Flask,
    Django,
    Express,
    NestJs,
    SpringBoot,
    AspNetCore,
    JupyterLab,
    Streamlit,
    Gradio,
    Grafana,
    Prometheus,
    Ollama,
    OpenWebUi,
    PostgreSql,
    MySql,
    Redis,
    MongoDb,
    Nginx,
    Caddy,
    Docker,
}

impl Framework {
    pub fn label(&self) -> &'static str {
        match self {
            Self::React => "React",
            Self::Vite => "Vite",
            Self::NextJs => "Next.js",
            Self::Angular => "Angular",
            Self::Vue => "Vue",
            Self::FastApi => "FastAPI",
            Self::Flask => "Flask",
            Self::Django => "Django",
            Self::Express => "Express",
            Self::NestJs => "NestJS",
            Self::SpringBoot => "Spring Boot",
            Self::AspNetCore => "ASP.NET Core",
            Self::JupyterLab => "JupyterLab",
            Self::Streamlit => "Streamlit",
            Self::Gradio => "Gradio",
            Self::Grafana => "Grafana",
            Self::Prometheus => "Prometheus",
            Self::Ollama => "Ollama",
            Self::OpenWebUi => "Open WebUI",
            Self::PostgreSql => "PostgreSQL",
            Self::MySql => "MySQL",
            Self::Redis => "Redis",
            Self::MongoDb => "MongoDB",
            Self::Nginx => "nginx",
            Self::Caddy => "Caddy",
            Self::Docker => "Docker",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EvidenceKind {
    ProcessName,
    CommandLine,
    ExecutablePath,
    HttpHeader,
    HttpContent,
    EndpointSignature,
    ProjectMetadata,
    PortConvention,
    Provider,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Evidence {
    pub kind: EvidenceKind,
    /// Short human-readable label.
    pub label: String,
    /// The concrete matched value. Never contains secrets.
    pub detail: String,
    pub weight: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Transport {
    Tcp,
    Udp,
}

impl Transport {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Tcp => "tcp",
            Self::Udp => "udp",
        }
    }

    /// Only stream transports can carry an HTTP request.
    pub fn is_http_capable(self) -> bool {
        matches!(self, Self::Tcp)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListenerEndpoint {
    pub address: String,
    pub port: u16,
    pub family: IpFamily,
    pub scope: BindScope,
    pub protocol: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HealthStatus {
    Healthy,
    Degraded,
    Unhealthy,
    Unknown,
}

impl HealthStatus {
    /// Stable token stored in SQLite. Changing it would break persisted history,
    /// so it intentionally mirrors the serialized form.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Healthy => "healthy",
            Self::Degraded => "degraded",
            Self::Unhealthy => "unhealthy",
            Self::Unknown => "unknown",
        }
    }

    /// Unknown rows (including ones written by a future build) degrade to
    /// `Unknown` instead of failing the whole history query.
    pub fn parse(value: &str) -> Self {
        match value {
            "healthy" => Self::Healthy,
            "degraded" => Self::Degraded,
            "unhealthy" => Self::Unhealthy,
            _ => Self::Unknown,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HealthInfo {
    pub status: HealthStatus,
    pub http_status: Option<u16>,
    pub latency_ms: Option<u64>,
    pub checked_at: Option<String>,
    pub detail: Option<String>,
    pub url: Option<String>,
}

impl Default for HealthInfo {
    fn default() -> Self {
        Self {
            status: HealthStatus::Unknown,
            http_status: None,
            latency_ms: None,
            checked_at: None,
            detail: None,
            url: None,
        }
    }
}

/// One point of health history. The most recent samples live in memory for the
/// sparkline on service cards; a coarser subset is also written to SQLite so the
/// detail dialog can chart several hours across application restarts.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HealthSample {
    pub at: i64,
    pub status: HealthStatus,
    pub latency_ms: Option<u64>,
    pub cpu_percent: f32,
}

/// Persisted health window for one service, keyed by fingerprint so the chart
/// survives a restart or a PID change of the same endpoint.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HealthHistory {
    pub fingerprint: String,
    pub hours: u32,
    pub retention_hours: u32,
    pub points: Vec<HealthSample>,
    /// The window holds more samples than the response limit, so only the most
    /// recent ones are included.
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceUsage {
    pub cpu_percent: f32,
    pub memory_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HttpProtocol {
    Http,
    Https,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveredService {
    pub id: String,
    /// Stable across process restarts for the same port + executable/name.
    pub fingerprint: String,
    pub name: String,
    pub kind: ServiceKind,
    pub framework: Option<Framework>,
    pub confidence: f32,
    pub evidence: Vec<Evidence>,
    pub provider: String,
    pub source_details: BTreeMap<String, String>,
    pub pid: Option<u32>,
    pub process_name: Option<String>,
    pub process_path: Option<String>,
    pub command_line: Option<String>,
    pub working_dir: Option<String>,
    pub listeners: Vec<ListenerEndpoint>,
    pub ports: Vec<u16>,
    pub primary_port: u16,
    pub url: Option<String>,
    pub protocol: Option<HttpProtocol>,
    pub title: Option<String>,
    pub http_status: Option<u16>,
    pub health: HealthInfo,
    #[serde(default)]
    pub history: Vec<HealthSample>,
    pub resources: Option<ResourceUsage>,
    pub start_time: Option<i64>,
    pub access: AccessLevel,
    pub is_critical: bool,
    pub managed_service_id: Option<String>,
    pub favorite: bool,
    pub custom_label: Option<String>,
    pub warnings: Vec<String>,
    pub first_seen: i64,
    pub last_seen: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConflictHolder {
    pub pid: Option<u32>,
    pub process_name: Option<String>,
    pub service_id: Option<String>,
    pub provider: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PortConflict {
    pub id: String,
    pub port: u16,
    pub protocol: String,
    pub holders: Vec<ConflictHolder>,
    pub related_managed_service_ids: Vec<String>,
    pub severity: String,
    pub message: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveryStats {
    pub total_services: usize,
    pub web_dashboards: usize,
    pub http_apis: usize,
    pub dev_servers: usize,
    pub databases: usize,
    pub infrastructure: usize,
    pub unknown: usize,
    pub managed_services: usize,
    pub managed_running: usize,
    pub unhealthy_services: usize,
    pub port_conflicts: usize,
    pub listener_count: usize,
    pub services_cpu_percent: f32,
    pub services_memory_bytes: u64,
    pub system_cpu_percent: f32,
    pub system_memory_used_bytes: u64,
    pub system_memory_total_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoverySnapshot {
    pub generated_at: String,
    pub services: Vec<DiscoveredService>,
    pub conflicts: Vec<PortConflict>,
    pub stats: DiscoveryStats,
    pub providers: Vec<ProviderStatus>,
    pub scan_duration_ms: u64,
    pub probing_enabled: bool,
    pub errors: Vec<String>,
}

impl Default for DiscoverySnapshot {
    fn default() -> Self {
        Self {
            generated_at: String::new(),
            services: Vec::new(),
            conflicts: Vec::new(),
            stats: DiscoveryStats::default(),
            providers: Vec::new(),
            scan_duration_ms: 0,
            probing_enabled: true,
            errors: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderCapabilities {
    pub discovery: bool,
    pub lifecycle: bool,
    pub logs: bool,
    pub managed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderStatus {
    pub id: String,
    pub name: String,
    pub description: String,
    pub available: bool,
    pub version: Option<String>,
    pub detail: Option<String>,
    pub capabilities: ProviderCapabilities,
    pub last_checked_at: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProcessAccess {
    Full,
    Limited,
    Denied,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessInfo {
    pub pid: u32,
    pub parent_pid: Option<u32>,
    pub name: String,
    pub exe_path: Option<String>,
    pub command_line: Option<String>,
    pub working_dir: Option<String>,
    pub status: String,
    pub start_time: Option<i64>,
    pub cpu_percent: f32,
    pub memory_bytes: u64,
    pub listening_ports: Vec<u16>,
    pub access: ProcessAccess,
    pub is_critical: bool,
    pub managed_service_id: Option<String>,
    pub child_pids: Vec<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessDetails {
    pub process: ProcessInfo,
    pub children: Vec<ProcessInfo>,
    pub listeners: Vec<ListenerEndpoint>,
    pub services: Vec<DiscoveredService>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ShutdownStrategy {
    WindowClose,
    StdinEof,
    ConsoleBreak,
    Taskkill,
    None,
}

impl ShutdownStrategy {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::WindowClose => "window-close",
            Self::StdinEof => "stdin-eof",
            Self::ConsoleBreak => "console-break",
            Self::Taskkill => "taskkill",
            Self::None => "none",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RestartPolicy {
    /// A crashed service stays failed until the user acts (default).
    Never,
    /// Restart after an unexpected non-zero exit, with exponential backoff.
    OnFailure,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvVarInfo {
    pub key: String,
    pub is_secret: bool,
    pub has_value: bool,
    /// Non-secret values are returned to the trusted UI. Secret values are never returned.
    pub value: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManagedServiceDefinition {
    pub id: String,
    pub name: String,
    pub project_directory: Option<String>,
    pub executable: String,
    pub arguments: Vec<String>,
    pub environment: Vec<EnvVarInfo>,
    pub working_directory: Option<String>,
    pub expected_port: Option<u16>,
    pub health_check_url: Option<String>,
    pub startup_dependencies: Vec<String>,
    pub startup_timeout_secs: u64,
    pub shutdown_strategy: ShutdownStrategy,
    pub auto_start: bool,
    /// Optional project/group label used to start and stop related services together.
    #[serde(default)]
    pub group: Option<String>,
    #[serde(default = "default_restart_policy")]
    pub restart_policy: RestartPolicy,
    #[serde(default = "default_max_restart_attempts")]
    pub max_restart_attempts: u32,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ManagedState {
    Stopped,
    Starting,
    Running,
    Stopping,
    Failed,
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManagedRuntime {
    pub state: ManagedState,
    pub pid: Option<u32>,
    pub started_at: Option<String>,
    pub last_exit_at: Option<String>,
    pub exit_code: Option<i32>,
    pub last_error: Option<String>,
    pub health: HealthInfo,
    pub uptime_seconds: Option<u64>,
    /// Consecutive automatic restarts since the service last ran healthily.
    #[serde(default)]
    pub restart_attempts: u32,
}

impl Default for ManagedRuntime {
    fn default() -> Self {
        Self {
            state: ManagedState::Stopped,
            pid: None,
            started_at: None,
            last_exit_at: None,
            exit_code: None,
            last_error: None,
            health: HealthInfo::default(),
            uptime_seconds: None,
            restart_attempts: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManagedService {
    pub definition: ManagedServiceDefinition,
    pub runtime: ManagedRuntime,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvVarInput {
    pub key: String,
    #[serde(default)]
    pub value: Option<String>,
    #[serde(default)]
    pub is_secret: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManagedServiceInput {
    pub name: String,
    #[serde(default)]
    pub project_directory: Option<String>,
    pub executable: String,
    #[serde(default)]
    pub arguments: Vec<String>,
    #[serde(default)]
    pub environment: Vec<EnvVarInput>,
    #[serde(default)]
    pub working_directory: Option<String>,
    #[serde(default)]
    pub expected_port: Option<u16>,
    #[serde(default)]
    pub health_check_url: Option<String>,
    #[serde(default)]
    pub startup_dependencies: Vec<String>,
    #[serde(default = "default_startup_timeout")]
    pub startup_timeout_secs: u64,
    #[serde(default = "default_shutdown_strategy")]
    pub shutdown_strategy: ShutdownStrategy,
    #[serde(default)]
    pub auto_start: bool,
    #[serde(default)]
    pub group: Option<String>,
    #[serde(default = "default_restart_policy")]
    pub restart_policy: RestartPolicy,
    #[serde(default = "default_max_restart_attempts")]
    pub max_restart_attempts: u32,
}

fn default_restart_policy() -> RestartPolicy {
    RestartPolicy::Never
}

fn default_max_restart_attempts() -> u32 {
    3
}

fn default_startup_timeout() -> u64 {
    30
}

fn default_shutdown_strategy() -> ShutdownStrategy {
    ShutdownStrategy::WindowClose
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Theme {
    Dark,
    Light,
    System,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OriginPolicy {
    LocalOnly,
    Allowlist,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub refresh_interval_seconds: u64,
    pub theme: Theme,
    pub start_minimized: bool,
    pub close_to_tray: bool,
    pub notifications_enabled: bool,
    pub probe_http: bool,
    pub probe_https: bool,
    pub probe_timeout_ms: u64,
    pub probe_concurrency: usize,
    pub trusted_origin_policy: OriginPolicy,
    pub trusted_origins: Vec<String>,
    pub show_unknown_tcp: bool,
    pub compact_cards: bool,
    pub auto_start_managed: bool,
    pub confirm_force_stop: bool,
    /// `default` keeps settings written by an older build loadable: without it a
    /// missing field would deserialize the whole record to defaults.
    #[serde(default = "default_true")]
    pub check_for_updates: bool,
    pub sidebar_width: u32,
    pub dashboard_max_tabs: u8,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            refresh_interval_seconds: 6,
            theme: Theme::Dark,
            start_minimized: false,
            close_to_tray: true,
            notifications_enabled: true,
            probe_http: true,
            probe_https: true,
            probe_timeout_ms: 1100,
            probe_concurrency: 16,
            trusted_origin_policy: OriginPolicy::LocalOnly,
            trusted_origins: Vec::new(),
            show_unknown_tcp: true,
            compact_cards: false,
            auto_start_managed: false,
            confirm_force_stop: true,
            check_for_updates: true,
            sidebar_width: 232,
            dashboard_max_tabs: 10,
        }
    }
}

impl Settings {
    pub fn sanitize(mut self) -> Self {
        self.refresh_interval_seconds = self.refresh_interval_seconds.clamp(2, 120);
        self.probe_timeout_ms = self.probe_timeout_ms.clamp(250, 10_000);
        self.probe_concurrency = self.probe_concurrency.clamp(1, 64);
        self.sidebar_width = self.sidebar_width.clamp(180, 420);
        self.dashboard_max_tabs = self.dashboard_max_tabs.clamp(1, 24);
        self.trusted_origins = self
            .trusted_origins
            .into_iter()
            .filter(|o| o.len() <= 300)
            .take(50)
            .collect();
        self
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub version: String,
    pub identifier: String,
    pub platform: String,
    pub arch: String,
    pub data_dir: String,
    pub log_dir: String,
    pub database_path: String,
    pub build_profile: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BootstrapState {
    pub settings: Settings,
    pub providers: Vec<ProviderStatus>,
    pub managed_services: Vec<ManagedService>,
    pub app: AppInfo,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServiceMetadata {
    pub fingerprint: String,
    #[serde(default)]
    pub favorite: bool,
    #[serde(default)]
    pub custom_label: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PublishedPort {
    pub host_ip: String,
    pub host_port: u16,
    pub container_port: u16,
    pub protocol: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DockerContainer {
    pub id: String,
    pub name: String,
    pub image: String,
    pub state: String,
    pub status: String,
    pub ports: Vec<PublishedPort>,
    pub created_at: String,
    pub compose_project: Option<String>,
    pub compose_service: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WslDistribution {
    pub name: String,
    pub state: String,
    pub version: String,
    pub is_default: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogEntry {
    pub seq: u64,
    pub timestamp: String,
    pub stream: String,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManagedLogs {
    pub service_id: String,
    pub entries: Vec<LogEntry>,
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManagedLogEvent {
    pub service_id: String,
    pub service_name: String,
    pub entry: LogEntry,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardBounds {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardSession {
    pub label: String,
    pub url: String,
}

/// Result of comparing the running build with the latest published release.
/// LocalDock never downloads or installs an update itself.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub current_version: String,
    pub latest_version: Option<String>,
    pub newer: bool,
    pub url: Option<String>,
    pub checked_at: Option<String>,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionResult {
    pub ok: bool,
    pub message: String,
    #[serde(default)]
    pub process_exited: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StopProcessRequest {
    pub pid: u32,
    /// Used to guard against PID reuse between the UI snapshot and the action.
    pub expected_name: String,
    #[serde(default)]
    pub expected_start_time: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ForceStopRequest {
    pub pid: u32,
    pub expected_name: String,
    #[serde(default)]
    pub expected_start_time: Option<i64>,
    /// Terminate every descendant the process started as well, instead of only
    /// the process itself. Every descendant is validated before anything is killed.
    #[serde(default)]
    pub include_children: bool,
    pub confirm: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContainerActionRequest {
    pub container_id: String,
    pub action: String,
    pub confirm: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SecretInput {
    pub key: String,
    pub value: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DiscoveryEventReason {
    Startup,
    #[default]
    Timer,
    Manual,
    ProcessAction,
    ManagedAction,
    SettingsChange,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveryEvent {
    pub reason: DiscoveryEventReason,
    pub snapshot: DiscoverySnapshot,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportReport {
    pub created: Vec<String>,
    pub skipped: Vec<String>,
    pub errors: Vec<String>,
    /// Imported services that declare secret variables; their values must be
    /// re-entered on this machine because exports never carry them.
    #[serde(default)]
    pub needs_secrets: Vec<String>,
}

impl ImportReport {
    pub fn new() -> Self {
        Self {
            created: Vec::new(),
            skipped: Vec::new(),
            errors: Vec::new(),
            needs_secrets: Vec::new(),
        }
    }
}

impl Default for ImportReport {
    fn default() -> Self {
        Self::new()
    }
}

/// Export envelope for managed service definitions. Secret values are never
/// included: only the key name and a has-value marker survive a round trip.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManagedServiceBundle {
    pub version: u32,
    pub exported_at: String,
    pub services: Vec<ManagedServiceDefinition>,
}

pub const EVENT_DISCOVERY_UPDATED: &str = "discovery://updated";
pub const EVENT_DISCOVERY_ERROR: &str = "discovery://error";
pub const EVENT_MANAGED_UPDATED: &str = "managed://updated";
pub const EVENT_MANAGED_LOG: &str = "managed://log";
pub const EVENT_PROVIDER_UPDATED: &str = "providers://updated";
pub const EVENT_REFRESH_REQUESTED: &str = "app://refresh-requested";
pub const EVENT_NOTIFICATION: &str = "app://notification";
pub const EVENT_SETTINGS_UPDATED: &str = "settings://updated";

#[cfg(test)]
mod tests {
    use super::*;

    /// A definition written by LocalDock 0.1.0, before `group`,
    /// `restartPolicy`, and `maxRestartAttempts` existed. Rows stored in SQLite
    /// by an older build must still load.
    const LEGACY_DEFINITION: &str = r#"{
        "id": "svc-1",
        "name": "api",
        "projectDirectory": null,
        "executable": "C:\\tools\\node.exe",
        "arguments": ["server.js"],
        "environment": [],
        "workingDirectory": null,
        "expectedPort": 3000,
        "healthCheckUrl": null,
        "startupDependencies": [],
        "startupTimeoutSecs": 30,
        "shutdownStrategy": "window-close",
        "autoStart": false,
        "createdAt": "2026-01-01T00:00:00Z",
        "updatedAt": "2026-01-01T00:00:00Z"
    }"#;

    #[test]
    fn legacy_definitions_load_with_restart_defaults() {
        let definition: ManagedServiceDefinition =
            serde_json::from_str(LEGACY_DEFINITION).expect("legacy row should deserialize");
        assert_eq!(definition.restart_policy, RestartPolicy::Never);
        assert_eq!(definition.max_restart_attempts, 3);
        assert_eq!(definition.group, None);
        assert_eq!(definition.name, "api");
    }

    #[test]
    fn restart_policy_round_trips_as_kebab_case() {
        let encoded = serde_json::to_string(&RestartPolicy::OnFailure).unwrap();
        assert_eq!(encoded, "\"on-failure\"");
        let decoded: RestartPolicy = serde_json::from_str("\"on-failure\"").unwrap();
        assert_eq!(decoded, RestartPolicy::OnFailure);
    }

    #[test]
    fn transport_round_trips_and_orders_tcp_first() {
        assert_eq!(serde_json::to_string(&Transport::Udp).unwrap(), "\"udp\"");
        let decoded: Transport = serde_json::from_str("\"tcp\"").unwrap();
        assert_eq!(decoded, Transport::Tcp);
        assert!(!Transport::Udp.is_http_capable());
        assert!(Transport::Tcp.is_http_capable());
        assert!(Transport::Tcp < Transport::Udp);
    }

    #[test]
    fn health_status_tokens_are_stable() {
        for status in [
            HealthStatus::Healthy,
            HealthStatus::Degraded,
            HealthStatus::Unhealthy,
            HealthStatus::Unknown,
        ] {
            assert_eq!(HealthStatus::parse(status.as_str()), status);
        }
        // Unknown tokens from a future build must not fail a history read.
        assert_eq!(HealthStatus::parse("maintenance"), HealthStatus::Unknown);
    }

    #[test]
    fn settings_written_before_update_check_still_load() {
        let mut value = serde_json::to_value(Settings::default()).unwrap();
        value
            .as_object_mut()
            .expect("settings serialize as an object")
            .remove("checkForUpdates");
        let settings: Settings = serde_json::from_value(value).unwrap();
        assert!(settings.check_for_updates);
    }
}
