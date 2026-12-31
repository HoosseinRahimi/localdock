import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import {
  isApiError,
  LocalDockError,
  type ActionResult,
  type BootstrapState,
  type ContainerActionRequest,
  type DashboardBounds,
  type DashboardSession,
  type DiscoveryEvent,
  type DiscoverySnapshot,
  type DockerContainer,
  type ForceStopRequest,
  type HealthHistory,
  type ImportReport,
  type ManagedLogEvent,
  type ManagedLogs,
  type ManagedService,
  type ManagedServiceInput,
  type ProcessDetails,
  type ProcessInfo,
  type ProviderStatus,
  type ServiceMetadata,
  type Settings,
  type StopProcessRequest,
  type UpdateInfo,
  type WslDistribution,
} from "./types";

export const EVENTS = {
  discoveryUpdated: "discovery://updated",
  managedUpdated: "managed://updated",
  managedLog: "managed://log",
  settingsUpdated: "settings://updated",
  refreshRequested: "app://refresh-requested",
} as const;

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

async function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  if (!isTauriRuntime()) {
    throw new LocalDockError({
      code: "backend_unavailable",
      message: "The LocalDock native backend is not available in this browser preview.",
      recoverable: true,
    });
  }
  try {
    return await invoke<T>(command, args);
  } catch (error) {
    if (isApiError(error)) {
      throw new LocalDockError(error);
    }
    if (error instanceof Error) {
      throw new LocalDockError({
        code: "ipc_error",
        message: error.message,
        recoverable: true,
      });
    }
    throw new LocalDockError({
      code: "ipc_error",
      message: String(error),
      recoverable: true,
    });
  }
}

export function errorMessage(error: unknown): string {
  if (error instanceof LocalDockError) return error.message;
  if (error instanceof Error) return error.message;
  if (isApiError(error)) return error.message;
  return "An unexpected error occurred.";
}

export function errorDetails(error: unknown): string | null {
  if (error instanceof LocalDockError) return error.details ?? null;
  return null;
}

export const api = {
  bootstrap: () => call<BootstrapState>("get_bootstrap"),
  discovery: () => call<DiscoverySnapshot>("get_discovery_snapshot"),
  refreshDiscovery: () => call<DiscoverySnapshot>("refresh_discovery"),
  providers: () => call<ProviderStatus[]>("get_providers"),
  processes: () => call<ProcessInfo[]>("get_processes"),
  processDetails: (pid: number) => call<ProcessDetails>("get_process_details", { pid }),
  stopProcess: (request: StopProcessRequest) =>
    call<ActionResult>("stop_process", { request }),
  forceStopProcess: (request: ForceStopRequest) =>
    call<ActionResult>("force_stop_process", { request }),
  openProcessLocation: (pid: number) => call<ActionResult>("open_process_location", { pid }),
  settings: () => call<Settings>("get_settings"),
  updateSettings: (settings: Settings) => call<Settings>("update_settings", { settings }),
  setMetadata: (metadata: ServiceMetadata) =>
    call<ServiceMetadata>("set_service_metadata", { metadata }),
  clearMetadata: () => call<void>("clear_service_metadata"),
  healthHistory: (fingerprint: string, hours: number) =>
    call<HealthHistory>("get_health_history", { fingerprint, hours }),
  checkForUpdates: () => call<UpdateInfo>("check_for_updates"),
  managed: () => call<ManagedService[]>("list_managed_services"),
  createManaged: (input: ManagedServiceInput) =>
    call<ManagedService>("create_managed_service", { input }),
  updateManaged: (id: string, input: ManagedServiceInput) =>
    call<ManagedService>("update_managed_service", { id, input }),
  deleteManaged: (id: string) => call<void>("delete_managed_service", { id }),
  startManaged: (id: string) => call<ManagedService>("start_managed_service", { id }),
  stopManaged: (id: string, force = false, confirm = false) =>
    call<ManagedService>("stop_managed_service", { id, force, confirm }),
  restartManaged: (id: string) => call<ManagedService>("restart_managed_service", { id }),
  startAllManaged: () => call<ActionResult[]>("start_all_managed_services"),
  stopAllManaged: () => call<ActionResult[]>("stop_all_managed_services"),
  startManagedGroup: (group: string) =>
    call<ActionResult[]>("start_managed_group", { group }),
  stopManagedGroup: (group: string) => call<ActionResult[]>("stop_managed_group", { group }),
  renameManagedGroup: (from: string, to: string) =>
    call<number>("rename_managed_group", { from, to }),
  exportManaged: () => call<string>("export_managed_services"),
  importManaged: (json: string) => call<ImportReport>("import_managed_services", { json }),
  exportManagedLogs: (id: string, lines?: number) =>
    call<string>("export_managed_logs", { id, lines }),
  managedLogs: (id: string, limit = 400) =>
    call<ManagedLogs>("get_managed_logs", { id, limit }),
  allManagedLogs: (limitPerService = 200) =>
    call<ManagedLogEvent[]>("get_all_managed_logs", { limitPerService }),
  clearManagedLogs: (id: string) => call<void>("clear_managed_logs", { id }),
  dockerContainers: () => call<DockerContainer[]>("get_docker_containers"),
  dockerAction: (request: ContainerActionRequest) =>
    call<ActionResult>("docker_container_action", { request }),
  dockerLogs: (containerId: string, tail = 400) =>
    call<ManagedLogs>("get_docker_logs", { containerId, tail }),
  wslDistributions: () => call<WslDistribution[]>("get_wsl_distributions"),
  openDashboard: (label: string, url: string, bounds: DashboardBounds) =>
    call<DashboardSession>("open_dashboard", { label, url, bounds }),
  setDashboardBounds: (label: string, bounds: DashboardBounds) =>
    call<void>("set_dashboard_bounds", { label, bounds }),
  setDashboardVisible: (label: string, visible: boolean) =>
    call<void>("set_dashboard_visible", { label, visible }),
  navigateDashboard: (label: string, url: string) =>
    call<DashboardSession>("navigate_dashboard", { label, url }),
  reloadDashboard: (label: string) => call<void>("reload_dashboard", { label }),
  setDashboardZoom: (label: string, scale: number) =>
    call<void>("set_dashboard_zoom", { label, scale }),
  dashboardHistory: (label: string, direction: "back" | "forward") =>
    call<void>("dashboard_history", { label, direction }),
  closeDashboard: (label: string) => call<void>("close_dashboard", { label }),
  dashboardSessions: () => call<DashboardSession[]>("list_dashboard_sessions"),
  openExternal: (url: string) => call<void>("open_external_url", { url }),
  showMainWindow: () => call<void>("show_main_window"),
  reportClientError: (message: string) =>
    call<void>("report_client_error", { message }),
};

export function onDiscoveryUpdated(
  callback: (event: DiscoveryEvent) => void,
): Promise<UnlistenFn> {
  return listen<DiscoveryEvent>(EVENTS.discoveryUpdated, (event) => callback(event.payload));
}

export function onManagedUpdated(
  callback: (services: ManagedService[]) => void,
): Promise<UnlistenFn> {
  return listen<ManagedService[]>(EVENTS.managedUpdated, (event) => callback(event.payload));
}

export function onManagedLog(
  callback: (event: ManagedLogEvent) => void,
): Promise<UnlistenFn> {
  return listen<ManagedLogEvent>(EVENTS.managedLog, (event) => callback(event.payload));
}

export function onSettingsUpdated(
  callback: (settings: Settings) => void,
): Promise<UnlistenFn> {
  return listen<Settings>(EVENTS.settingsUpdated, (event) => callback(event.payload));
}

export function onRefreshRequested(callback: () => void): Promise<UnlistenFn> {
  return listen(EVENTS.refreshRequested, callback);
}
