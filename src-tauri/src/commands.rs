use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use tauri::{AppHandle, Emitter, Manager, State};

use crate::dashboards::DashboardManager;
use crate::discovery::DiscoveryEngine;
use crate::error::{ApiError, ApiResult};
use crate::models::{
    ActionResult, AppInfo, BootstrapState, ContainerActionRequest, DashboardBounds,
    DashboardSession, DiscoveryEventReason, DiscoverySnapshot, DockerContainer, ForceStopRequest,
    ImportReport, ManagedLogEvent, ManagedLogs, ManagedService, ManagedServiceBundle,
    ManagedServiceInput, ProcessDetails, ProcessInfo, ProviderStatus, ServiceMetadata, Settings,
    StopProcessRequest, WslDistribution, EVENT_SETTINGS_UPDATED,
};
use crate::processes::{self, ProcessSampler, ProcessUniverse};
use crate::providers::ProviderManager;
use crate::services::ManagedManager;
use crate::storage::Store;
use crate::util::{now_rfc3339, safe_label};

pub struct AppState {
    pub app: AppHandle,
    pub store: Arc<Store>,
    pub settings: Arc<RwLock<Settings>>,
    pub sampler: Arc<Mutex<ProcessSampler>>,
    pub managed: Arc<ManagedManager>,
    pub engine: Arc<DiscoveryEngine>,
    pub dashboards: Arc<DashboardManager>,
    pub providers: Arc<tokio::sync::Mutex<ProviderManager>>,
}

#[tauri::command]
pub fn get_bootstrap(state: State<'_, AppState>) -> ApiResult<BootstrapState> {
    let settings = state
        .settings
        .read()
        .map(|settings| settings.clone())
        .unwrap_or_default();
    let cached = state.engine.cached();
    let providers = if cached.providers.is_empty() {
        state.engine.initial_providers()
    } else {
        cached.providers
    };
    let app = state.app.clone();
    let data_dir = app
        .path()
        .app_data_dir()
        .map(|path| path.display().to_string())
        .unwrap_or_default();
    let log_dir = app
        .path()
        .app_log_dir()
        .map(|path| path.display().to_string())
        .unwrap_or_default();
    let database_path = app
        .path()
        .app_data_dir()
        .map(|path| path.join("localdock.sqlite3").display().to_string())
        .unwrap_or_default();
    Ok(BootstrapState {
        settings,
        providers,
        managed_services: state.managed.snapshot(),
        app: AppInfo {
            version: env!("CARGO_PKG_VERSION").to_string(),
            identifier: app.config().identifier.clone(),
            platform: "windows".into(),
            arch: std::env::consts::ARCH.into(),
            data_dir,
            log_dir,
            database_path,
            build_profile: if cfg!(debug_assertions) {
                "debug".into()
            } else {
                "release".into()
            },
        },
    })
}

#[tauri::command]
pub fn get_discovery_snapshot(state: State<'_, AppState>) -> DiscoverySnapshot {
    // The startup scan always runs from `lib.rs`; returning the cached snapshot
    // here avoids starting a second, serialized scan on first query.
    state.engine.cached()
}

#[tauri::command]
pub async fn refresh_discovery(state: State<'_, AppState>) -> ApiResult<DiscoverySnapshot> {
    Ok(state.engine.refresh().await)
}

#[tauri::command]
pub fn get_providers(state: State<'_, AppState>) -> Vec<ProviderStatus> {
    let cached = state.engine.cached();
    if cached.providers.is_empty() {
        state.engine.initial_providers()
    } else {
        cached.providers
    }
}

#[tauri::command]
pub async fn get_processes(state: State<'_, AppState>) -> ApiResult<Vec<ProcessInfo>> {
    let universe = live_universe(&state).await?;
    Ok(universe.processes)
}

#[tauri::command]
pub async fn get_process_details(
    state: State<'_, AppState>,
    pid: u32,
) -> ApiResult<ProcessDetails> {
    let fresh = {
        let sampler = state
            .sampler
            .lock()
            .map_err(|_| ApiError::internal("Process sampler lock poisoned"))?;
        sampler.latest()
    };
    let universe = match fresh {
        Some(universe) if universe.by_pid.contains_key(&pid) => universe,
        _ => live_universe(&state).await?,
    };
    let services = state.engine.cached().services;
    processes::process_details(&universe, &services, pid)
}

#[tauri::command]
pub async fn stop_process(
    state: State<'_, AppState>,
    request: StopProcessRequest,
) -> ApiResult<ActionResult> {
    let universe = live_universe(&state).await?;
    let result =
        tokio::task::spawn_blocking(move || processes::control::graceful_stop(&universe, &request))
            .await
            .map_err(|error| {
                ApiError::internal(format!("Process action task failed: {error}"))
            })??;
    refresh_after_action(state.engine.clone());
    Ok(result)
}

#[tauri::command]
pub async fn force_stop_process(
    state: State<'_, AppState>,
    request: ForceStopRequest,
) -> ApiResult<ActionResult> {
    let universe = live_universe(&state).await?;
    let result =
        tokio::task::spawn_blocking(move || processes::control::force_stop(&universe, &request))
            .await
            .map_err(|error| {
                ApiError::internal(format!("Process action task failed: {error}"))
            })??;
    refresh_after_action(state.engine.clone());
    Ok(result)
}

#[tauri::command]
pub async fn open_process_location(
    state: State<'_, AppState>,
    pid: u32,
) -> ApiResult<ActionResult> {
    let universe = live_universe(&state).await?;
    tokio::task::spawn_blocking(move || processes::control::open_process_location(&universe, pid))
        .await
        .map_err(|error| ApiError::internal(format!("Explorer action task failed: {error}")))?
}

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> Settings {
    state
        .settings
        .read()
        .map(|settings| settings.clone())
        .unwrap_or_default()
}

#[tauri::command]
pub fn update_settings(state: State<'_, AppState>, settings: Settings) -> ApiResult<Settings> {
    let mut sanitized = settings.sanitize();
    sanitized.trusted_origins =
        crate::security::validate_trusted_origins(&sanitized.trusted_origins)?;
    state.store.save_settings(&sanitized)?;
    {
        let mut guard = state
            .settings
            .write()
            .map_err(|_| ApiError::internal("Settings lock poisoned"))?;
        *guard = sanitized.clone();
    }
    let _ = state.app.emit(EVENT_SETTINGS_UPDATED, &sanitized);
    tracing::info!("settings updated");
    Ok(sanitized)
}

#[tauri::command]
pub fn set_service_metadata(
    state: State<'_, AppState>,
    metadata: ServiceMetadata,
) -> ApiResult<ServiceMetadata> {
    if metadata.fingerprint.trim().is_empty() || metadata.fingerprint.len() > 512 {
        return Err(ApiError::validation("Invalid service fingerprint."));
    }
    let custom_label = metadata
        .custom_label
        .as_deref()
        .map(|label| safe_label(label, "", 80))
        .filter(|label| !label.is_empty());
    let normalized = ServiceMetadata {
        fingerprint: metadata.fingerprint.trim().to_string(),
        favorite: metadata.favorite,
        custom_label,
    };
    state.store.set_metadata(&normalized)?;
    refresh_after_action(state.engine.clone());
    Ok(normalized)
}

#[tauri::command]
pub fn clear_service_metadata(state: State<'_, AppState>) -> ApiResult<()> {
    state.store.clear_metadata()?;
    refresh_after_action(state.engine.clone());
    Ok(())
}

#[tauri::command]
pub fn list_managed_services(state: State<'_, AppState>) -> Vec<ManagedService> {
    state.managed.snapshot()
}

#[tauri::command]
pub fn create_managed_service(
    state: State<'_, AppState>,
    input: ManagedServiceInput,
) -> ApiResult<ManagedService> {
    let service = state.managed.create(input)?;
    refresh_after_action(state.engine.clone());
    Ok(service)
}

#[tauri::command]
pub fn update_managed_service(
    state: State<'_, AppState>,
    id: String,
    input: ManagedServiceInput,
) -> ApiResult<ManagedService> {
    let service = state.managed.update(&id, input)?;
    refresh_after_action(state.engine.clone());
    Ok(service)
}

#[tauri::command]
pub fn delete_managed_service(state: State<'_, AppState>, id: String) -> ApiResult<()> {
    state.managed.delete(&id)?;
    refresh_after_action(state.engine.clone());
    Ok(())
}

#[tauri::command]
pub async fn start_managed_service(
    state: State<'_, AppState>,
    id: String,
) -> ApiResult<ManagedService> {
    let service = state.managed.start(&id).await?;
    refresh_after_action(state.engine.clone());
    Ok(service)
}

#[tauri::command]
pub async fn stop_managed_service(
    state: State<'_, AppState>,
    id: String,
    force: bool,
    confirm: bool,
) -> ApiResult<ManagedService> {
    let service = state.managed.stop(&id, force, confirm).await?;
    refresh_after_action(state.engine.clone());
    Ok(service)
}

#[tauri::command]
pub async fn restart_managed_service(
    state: State<'_, AppState>,
    id: String,
) -> ApiResult<ManagedService> {
    let service = state.managed.restart(&id).await?;
    refresh_after_action(state.engine.clone());
    Ok(service)
}

#[tauri::command]
pub async fn start_all_managed_services(
    state: State<'_, AppState>,
) -> ApiResult<Vec<ActionResult>> {
    let results = state.managed.start_all().await;
    refresh_after_action(state.engine.clone());
    Ok(results
        .into_iter()
        .map(|result| match result {
            Ok(service) => ActionResult {
                ok: true,
                message: format!("{} is running.", service.definition.name),
                process_exited: None,
            },
            Err(error) => ActionResult {
                ok: false,
                message: error.message,
                process_exited: None,
            },
        })
        .collect())
}

#[tauri::command]
pub async fn stop_all_managed_services(state: State<'_, AppState>) -> ApiResult<Vec<ActionResult>> {
    let results = state.managed.stop_all().await;
    refresh_after_action(state.engine.clone());
    Ok(results
        .into_iter()
        .map(|result| match result {
            Ok(service) => ActionResult {
                ok: true,
                message: format!("{} is stopped.", service.definition.name),
                process_exited: Some(true),
            },
            Err(error) => ActionResult {
                ok: false,
                message: error.message,
                process_exited: None,
            },
        })
        .collect())
}

#[tauri::command]
pub fn export_managed_services(state: State<'_, AppState>) -> ApiResult<String> {
    let bundle = state.managed.export();
    Ok(serde_json::to_string_pretty(&bundle)?)
}

#[tauri::command]
pub fn import_managed_services(
    state: State<'_, AppState>,
    json: String,
) -> ApiResult<ImportReport> {
    if json.len() > 1_000_000 {
        return Err(ApiError::validation(
            "The import payload is larger than 1 MB.",
        ));
    }
    let bundle: ManagedServiceBundle = serde_json::from_str(&json).map_err(|error| {
        ApiError::validation(format!("This is not a LocalDock export: {error}"))
    })?;
    let report = state.managed.import(bundle);
    refresh_after_action(state.engine.clone());
    Ok(report)
}

#[tauri::command]
pub async fn start_managed_group(
    state: State<'_, AppState>,
    group: String,
) -> ApiResult<Vec<ActionResult>> {
    let results = state.managed.start_group(&group).await;
    refresh_after_action(state.engine.clone());
    Ok(results
        .into_iter()
        .map(|result| match result {
            Ok(service) => ActionResult {
                ok: true,
                message: format!("{} is running.", service.definition.name),
                process_exited: None,
            },
            Err(error) => ActionResult {
                ok: false,
                message: error.message,
                process_exited: None,
            },
        })
        .collect())
}

#[tauri::command]
pub async fn stop_managed_group(
    state: State<'_, AppState>,
    group: String,
) -> ApiResult<Vec<ActionResult>> {
    let results = state.managed.stop_group(&group).await;
    refresh_after_action(state.engine.clone());
    Ok(results
        .into_iter()
        .map(|result| match result {
            Ok(service) => ActionResult {
                ok: true,
                message: format!("{} is stopped.", service.definition.name),
                process_exited: Some(true),
            },
            Err(error) => ActionResult {
                ok: false,
                message: error.message,
                process_exited: None,
            },
        })
        .collect())
}

#[tauri::command]
pub fn get_managed_logs(
    state: State<'_, AppState>,
    id: String,
    limit: Option<usize>,
) -> ApiResult<ManagedLogs> {
    state.managed.logs(&id, limit.unwrap_or(400))
}

#[tauri::command]
pub fn get_all_managed_logs(
    state: State<'_, AppState>,
    limit_per_service: Option<usize>,
) -> Vec<ManagedLogEvent> {
    state.managed.all_logs(limit_per_service.unwrap_or(200))
}

#[tauri::command]
pub fn clear_managed_logs(state: State<'_, AppState>, id: String) -> ApiResult<()> {
    state.managed.clear_logs(&id)
}

#[tauri::command]
pub async fn get_docker_containers(state: State<'_, AppState>) -> ApiResult<Vec<DockerContainer>> {
    let mut providers = state.providers.lock().await;
    providers.docker.containers(true).await
}

#[tauri::command]
pub async fn docker_container_action(
    state: State<'_, AppState>,
    request: ContainerActionRequest,
) -> ApiResult<ActionResult> {
    let message = {
        let mut providers = state.providers.lock().await;
        providers
            .docker
            .action(&request.container_id, &request.action, request.confirm)
            .await?
    };
    refresh_after_action(state.engine.clone());
    Ok(ActionResult {
        ok: true,
        message,
        process_exited: None,
    })
}

#[tauri::command]
pub async fn get_docker_logs(
    state: State<'_, AppState>,
    container_id: String,
    tail: Option<usize>,
) -> ApiResult<ManagedLogs> {
    let mut providers = state.providers.lock().await;
    providers
        .docker
        .logs(&container_id, tail.unwrap_or(400))
        .await
}

#[tauri::command]
pub async fn get_wsl_distributions(state: State<'_, AppState>) -> ApiResult<Vec<WslDistribution>> {
    let mut providers = state.providers.lock().await;
    Ok(providers.wsl.distributions(true).await)
}

#[tauri::command]
pub async fn open_dashboard(
    state: State<'_, AppState>,
    label: String,
    url: String,
    bounds: DashboardBounds,
) -> ApiResult<DashboardSession> {
    // Must not run on the UI thread: `Window::add_child` dispatches creation to
    // the main thread and blocks until it completes.
    state.dashboards.open(&label, &url, &bounds)
}

#[tauri::command]
pub fn set_dashboard_bounds(
    state: State<'_, AppState>,
    label: String,
    bounds: DashboardBounds,
) -> ApiResult<()> {
    state.dashboards.set_bounds(&label, &bounds)
}

#[tauri::command]
pub fn set_dashboard_visible(
    state: State<'_, AppState>,
    label: String,
    visible: bool,
) -> ApiResult<()> {
    state.dashboards.set_visible(&label, visible)
}

#[tauri::command]
pub fn navigate_dashboard(
    state: State<'_, AppState>,
    label: String,
    url: String,
) -> ApiResult<DashboardSession> {
    state.dashboards.navigate(&label, &url)
}

#[tauri::command]
pub fn reload_dashboard(state: State<'_, AppState>, label: String) -> ApiResult<()> {
    state.dashboards.reload(&label)
}

#[tauri::command]
pub fn dashboard_history(
    state: State<'_, AppState>,
    label: String,
    direction: String,
) -> ApiResult<()> {
    state.dashboards.history(&label, &direction)
}

#[tauri::command]
pub fn close_dashboard(state: State<'_, AppState>, label: String) -> ApiResult<()> {
    state.dashboards.close(&label)
}

#[tauri::command]
pub fn list_dashboard_sessions(state: State<'_, AppState>) -> Vec<DashboardSession> {
    state.dashboards.sessions()
}

#[tauri::command]
pub fn open_external_url(state: State<'_, AppState>, url: String) -> ApiResult<()> {
    state.dashboards.open_external(&url)
}

#[tauri::command]
pub fn show_main_window(app: AppHandle) {
    show_window(&app);
}

#[tauri::command]
pub fn report_client_error(message: String) {
    let message = message.chars().take(2000).collect::<String>();
    tracing::warn!(target: "frontend", "client error: {message}");
}

pub fn show_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

async fn live_universe(state: &State<'_, AppState>) -> ApiResult<ProcessUniverse> {
    let sampler = state.sampler.clone();
    let managed_pids = state.managed.running_pid_map();
    let result = tokio::task::spawn_blocking(move || -> Result<ProcessUniverse, String> {
        let listeners = crate::winapi::enumerate_tcp_listeners()?;
        let mut sampler = sampler
            .lock()
            .map_err(|_| "Process sampler lock poisoned".to_string())?;
        let mut universe = sampler.refresh(listeners);
        processes::enrich_with_managed(&mut universe, &managed_pids);
        Ok(universe)
    })
    .await
    .map_err(|error| ApiError::internal(format!("Process sampling task failed: {error}")))?;
    result.map_err(|error| ApiError::new("process_enumeration_failed", error))
}

fn refresh_after_action(engine: Arc<DiscoveryEngine>) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(120)).await;
        engine.scan(DiscoveryEventReason::ProcessAction, true).await;
    });
}

/// Serialize current settings into a timestamped line for support logs without
/// secret material (Settings contains no secret values by design).
pub fn settings_summary(settings: &Settings) -> String {
    format!(
        "refresh={}s theme={:?} probe_http={} probe_https={} timeout={}ms concurrency={}",
        settings.refresh_interval_seconds,
        settings.theme,
        settings.probe_http,
        settings.probe_https,
        settings.probe_timeout_ms,
        settings.probe_concurrency
    )
}

pub fn bootstrap_log_line(app: &AppInfo) -> String {
    format!(
        "LocalDock {} started ({} {}), data={}, logs={}, db={}, built={} @ {}",
        app.version,
        app.platform,
        app.arch,
        app.data_dir,
        app.log_dir,
        app.database_path,
        app.build_profile,
        now_rfc3339()
    )
}
