export type IpFamily = "ipv4" | "ipv6";
export type BindScope = "loopback" | "any-interface" | "interface";
export type AccessLevel = "full" | "limited" | "denied";
export type ProcessAccess = "full" | "limited" | "denied";
export type Transport = "tcp" | "udp";
export type RestartPolicy = "never" | "on-failure";
export type ServiceKind =
  | "web-dashboard"
  | "http-api"
  | "dev-server"
  | "database"
  | "infrastructure"
  | "unknown-tcp";
export type Framework =
  | "react"
  | "vite"
  | "next-js"
  | "angular"
  | "vue"
  | "fast-api"
  | "flask"
  | "django"
  | "express"
  | "nest-js"
  | "spring-boot"
  | "asp-net-core"
  | "jupyter-lab"
  | "streamlit"
  | "gradio"
  | "grafana"
  | "prometheus"
  | "ollama"
  | "open-web-ui"
  | "postgre-sql"
  | "my-sql"
  | "redis"
  | "mongo-db"
  | "nginx"
  | "caddy"
  | "docker";
export type EvidenceKind =
  | "process-name"
  | "command-line"
  | "executable-path"
  | "http-header"
  | "http-content"
  | "endpoint-signature"
  | "project-metadata"
  | "port-convention"
  | "provider";
export type HealthStatus = "healthy" | "degraded" | "unhealthy" | "unknown";
export type HttpProtocol = "http" | "https";
export type ManagedState = "stopped" | "starting" | "running" | "stopping" | "failed" | "unknown";
export type ShutdownStrategy = "window-close" | "stdin-eof" | "console-break" | "taskkill" | "none";
export type Theme = "dark" | "light" | "system";
export type OriginPolicy = "local-only" | "allowlist";
export type DiscoveryEventReason =
  | "startup"
  | "timer"
  | "manual"
  | "process-action"
  | "managed-action"
  | "settings-change";

export interface Evidence {
  kind: EvidenceKind;
  label: string;
  detail: string;
  weight: number;
}

export interface ListenerEndpoint {
  address: string;
  port: number;
  family: IpFamily;
  scope: BindScope;
  protocol: string;
}

export interface HealthInfo {
  status: HealthStatus;
  httpStatus: number | null;
  latencyMs: number | null;
  checkedAt: string | null;
  detail: string | null;
  url: string | null;
}

export interface ResourceUsage {
  cpuPercent: number;
  memoryBytes: number;
}

export interface HealthSample {
  at: number;
  status: HealthStatus;
  latencyMs: number | null;
  cpuPercent: number;
}

/** Persisted health window for one service fingerprint. */
export interface HealthHistory {
  fingerprint: string;
  hours: number;
  retentionHours: number;
  points: HealthSample[];
  truncated: boolean;
}

export interface UpdateInfo {
  currentVersion: string;
  latestVersion: string | null;
  newer: boolean;
  url: string | null;
  checkedAt: string | null;
  detail: string | null;
}

export interface DiscoveredService {
  id: string;
  fingerprint: string;
  name: string;
  kind: ServiceKind;
  framework: Framework | null;
  confidence: number;
  evidence: Evidence[];
  provider: string;
  sourceDetails: Record<string, string>;
  pid: number | null;
  processName: string | null;
  processPath: string | null;
  commandLine: string | null;
  workingDir: string | null;
  listeners: ListenerEndpoint[];
  ports: number[];
  primaryPort: number;
  url: string | null;
  protocol: HttpProtocol | null;
  title: string | null;
  httpStatus: number | null;
  health: HealthInfo;
  history: HealthSample[];
  resources: ResourceUsage | null;
  startTime: number | null;
  access: AccessLevel;
  isCritical: boolean;
  managedServiceId: string | null;
  favorite: boolean;
  customLabel: string | null;
  warnings: string[];
  firstSeen: number;
  lastSeen: number;
}

export interface ConflictHolder {
  pid: number | null;
  processName: string | null;
  serviceId: string | null;
  provider: string;
}

export interface PortConflict {
  id: string;
  port: number;
  protocol: string;
  holders: ConflictHolder[];
  relatedManagedServiceIds: string[];
  severity: "error" | "warning";
  message: string;
}

export interface DiscoveryStats {
  totalServices: number;
  webDashboards: number;
  httpApis: number;
  devServers: number;
  databases: number;
  infrastructure: number;
  unknown: number;
  managedServices: number;
  managedRunning: number;
  unhealthyServices: number;
  portConflicts: number;
  listenerCount: number;
  servicesCpuPercent: number;
  servicesMemoryBytes: number;
  systemCpuPercent: number;
  systemMemoryUsedBytes: number;
  systemMemoryTotalBytes: number;
}

export interface ProviderCapabilities {
  discovery: boolean;
  lifecycle: boolean;
  logs: boolean;
  managed: boolean;
}

export interface ProviderStatus {
  id: string;
  name: string;
  description: string;
  available: boolean;
  version: string | null;
  detail: string | null;
  capabilities: ProviderCapabilities;
  lastCheckedAt: string | null;
}

export interface DiscoverySnapshot {
  generatedAt: string;
  services: DiscoveredService[];
  conflicts: PortConflict[];
  stats: DiscoveryStats;
  providers: ProviderStatus[];
  scanDurationMs: number;
  probingEnabled: boolean;
  errors: string[];
}

export interface ProcessInfo {
  pid: number;
  parentPid: number | null;
  name: string;
  exePath: string | null;
  commandLine: string | null;
  workingDir: string | null;
  status: string;
  startTime: number | null;
  cpuPercent: number;
  memoryBytes: number;
  listeningPorts: number[];
  access: ProcessAccess;
  isCritical: boolean;
  managedServiceId: string | null;
  childPids: number[];
}

export interface ProcessDetails {
  process: ProcessInfo;
  children: ProcessInfo[];
  listeners: ListenerEndpoint[];
  services: DiscoveredService[];
}

export interface EnvVarInfo {
  key: string;
  isSecret: boolean;
  hasValue: boolean;
  value: string | null;
}

export interface EnvVarInput {
  key: string;
  value?: string | null;
  isSecret: boolean;
}

export interface ManagedServiceDefinition {
  id: string;
  name: string;
  projectDirectory: string | null;
  executable: string;
  arguments: string[];
  environment: EnvVarInfo[];
  workingDirectory: string | null;
  expectedPort: number | null;
  healthCheckUrl: string | null;
  startupDependencies: string[];
  startupTimeoutSecs: number;
  shutdownStrategy: ShutdownStrategy;
  autoStart: boolean;
  group: string | null;
  restartPolicy: RestartPolicy;
  maxRestartAttempts: number;
  createdAt: string;
  updatedAt: string;
}

export interface ManagedRuntime {
  state: ManagedState;
  pid: number | null;
  startedAt: string | null;
  lastExitAt: string | null;
  exitCode: number | null;
  lastError: string | null;
  health: HealthInfo;
  uptimeSeconds: number | null;
  restartAttempts: number;
}

export interface ManagedService {
  definition: ManagedServiceDefinition;
  runtime: ManagedRuntime;
}

export interface ManagedServiceInput {
  name: string;
  projectDirectory?: string | null;
  executable: string;
  arguments: string[];
  environment: EnvVarInput[];
  workingDirectory?: string | null;
  expectedPort?: number | null;
  healthCheckUrl?: string | null;
  startupDependencies: string[];
  startupTimeoutSecs: number;
  shutdownStrategy: ShutdownStrategy;
  autoStart: boolean;
  group?: string | null;
  restartPolicy: RestartPolicy;
  maxRestartAttempts: number;
}

export interface ImportReport {
  created: string[];
  skipped: string[];
  errors: string[];
  needsSecrets: string[];
}

export interface Settings {
  refreshIntervalSeconds: number;
  theme: Theme;
  startMinimized: boolean;
  closeToTray: boolean;
  notificationsEnabled: boolean;
  probeHttp: boolean;
  probeHttps: boolean;
  probeTimeoutMs: number;
  probeConcurrency: number;
  trustedOriginPolicy: OriginPolicy;
  trustedOrigins: string[];
  showUnknownTcp: boolean;
  compactCards: boolean;
  autoStartManaged: boolean;
  confirmForceStop: boolean;
  checkForUpdates: boolean;
  sidebarWidth: number;
  dashboardMaxTabs: number;
}

export interface AppInfo {
  version: string;
  identifier: string;
  platform: string;
  arch: string;
  dataDir: string;
  logDir: string;
  databasePath: string;
  buildProfile: string;
}

export interface ServiceMetadata {
  fingerprint: string;
  favorite: boolean;
  customLabel: string | null;
}

export interface PublishedPort {
  hostIp: string;
  hostPort: number;
  containerPort: number;
  protocol: string;
}

export interface DockerContainer {
  id: string;
  name: string;
  image: string;
  state: string;
  status: string;
  ports: PublishedPort[];
  createdAt: string;
  composeProject: string | null;
  composeService: string | null;
}

export interface WslDistribution {
  name: string;
  state: string;
  version: string;
  isDefault: boolean;
}

export interface LogEntry {
  seq: number;
  timestamp: string;
  stream: string;
  text: string;
}

export interface ManagedLogs {
  serviceId: string;
  entries: LogEntry[];
  truncated: boolean;
}

export interface ManagedLogEvent {
  serviceId: string;
  serviceName: string;
  entry: LogEntry;
}

export interface DashboardBounds {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface DashboardSession {
  label: string;
  url: string;
}

export interface ActionResult {
  ok: boolean;
  message: string;
  processExited: boolean | null;
}

export interface StopProcessRequest {
  pid: number;
  expectedName: string;
  expectedStartTime: number | null;
}

export interface ForceStopRequest extends StopProcessRequest {
  /** Terminate every descendant the process started as well. */
  includeChildren: boolean;
  confirm: boolean;
}

export interface ContainerActionRequest {
  containerId: string;
  action: "start" | "stop" | "restart";
  confirm: boolean;
}

export interface DiscoveryEvent {
  reason: DiscoveryEventReason;
  snapshot: DiscoverySnapshot;
}

export interface BootstrapState {
  settings: Settings;
  providers: ProviderStatus[];
  managedServices: ManagedService[];
  app: AppInfo;
}

export interface ApiError {
  code: string;
  message: string;
  details?: string | null;
  recoverable?: boolean;
}

export class LocalDockError extends Error {
  code: string;
  details?: string | null;
  recoverable: boolean;

  constructor(error: ApiError) {
    super(error.message);
    this.name = "LocalDockError";
    this.code = error.code;
    this.details = error.details;
    this.recoverable = error.recoverable ?? true;
  }
}

export function isApiError(value: unknown): value is ApiError {
  return (
    typeof value === "object" &&
    value !== null &&
    "message" in value &&
    "code" in value &&
    typeof (value as ApiError).message === "string"
  );
}
