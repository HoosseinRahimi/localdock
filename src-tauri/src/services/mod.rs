use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use tauri::{AppHandle, Emitter};
use tauri_plugin_notification::NotificationExt;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::Mutex as AsyncMutex;

use crate::error::{ApiError, ApiResult};
use crate::models::{
    EnvVarInfo, EnvVarInput, HealthInfo, HealthStatus, ImportReport, LogEntry, ManagedLogEvent,
    ManagedLogs, ManagedRuntime, ManagedService, ManagedServiceBundle, ManagedServiceDefinition,
    ManagedServiceInput, ManagedState, RestartPolicy, Settings, ShutdownStrategy,
    EVENT_MANAGED_LOG, EVENT_MANAGED_UPDATED,
};
use crate::storage::{SecretStore, Store};
use crate::util::{now_rfc3339, parse_rfc3339, redact_values, safe_label};

const LOG_CAPACITY: usize = 2500;
const LOG_LINE_LIMIT: usize = 16_384;
/// Persisted log file size before it is rotated to `<id>.log.1`.
const LOG_FILE_LIMIT: usize = 2 * 1024 * 1024;
const IMPORT_PAYLOAD_LIMIT: usize = 1_000_000;
const WINDOWS_CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
const WINDOWS_CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Everything the manager needs from the outer shell. Keeping it behind a trait
/// lets tests drive real child processes without a Tauri application handle.
pub trait ManagedHost: Send + Sync {
    fn emit_updated(&self, services: Vec<ManagedService>);
    fn emit_log(&self, event: ManagedLogEvent);
    fn notify(&self, title: &str, body: &str);
    /// Directory for persisted per-service log files; `None` keeps them in memory.
    fn log_dir(&self) -> Option<PathBuf>;
}

pub struct TauriManagedHost {
    app: AppHandle,
    log_dir: Option<PathBuf>,
}

impl TauriManagedHost {
    pub fn new(app: AppHandle, log_dir: Option<PathBuf>) -> Self {
        Self { app, log_dir }
    }
}

impl ManagedHost for TauriManagedHost {
    fn emit_updated(&self, services: Vec<ManagedService>) {
        // The tray lists Start/Stop actions per group, so it has to follow every
        // change of the managed set. Menu construction must happen on the main thread.
        let app = self.app.clone();
        let for_menu = services.clone();
        let _ = self
            .app
            .run_on_main_thread(move || crate::tray::refresh(&app, &for_menu));
        let _ = self.app.emit(EVENT_MANAGED_UPDATED, services);
    }

    fn emit_log(&self, event: ManagedLogEvent) {
        let _ = self.app.emit(EVENT_MANAGED_LOG, event);
    }

    fn notify(&self, title: &str, body: &str) {
        let _ = self
            .app
            .notification()
            .builder()
            .title(title)
            .body(body)
            .show();
    }

    fn log_dir(&self) -> Option<PathBuf> {
        self.log_dir.clone()
    }
}

pub struct ManagedManager {
    store: Arc<Store>,
    settings: Arc<RwLock<Settings>>,
    host: Arc<dyn ManagedHost>,
    definitions: Mutex<HashMap<String, ManagedServiceDefinition>>,
    runtimes: Mutex<HashMap<String, ManagedRuntime>>,
    children: Mutex<HashMap<String, Arc<AsyncMutex<Option<Child>>>>>,
    stdins: Mutex<HashMap<String, tokio::process::ChildStdin>>,
    logs: Mutex<HashMap<String, VecDeque<LogEntry>>>,
    log_file_lock: Mutex<()>,
    redaction_secrets: Mutex<HashMap<String, Vec<String>>>,
    intentional_stops: Mutex<HashSet<String>>,
    sequence: AtomicU64,
    start_lock: AsyncMutex<()>,
    health_client: reqwest::Client,
}

impl ManagedManager {
    pub fn new(
        host: Arc<dyn ManagedHost>,
        store: Arc<Store>,
        settings: Arc<RwLock<Settings>>,
    ) -> Arc<Self> {
        let definitions = store
            .list_managed_services()
            .unwrap_or_else(|error| {
                tracing::error!(%error, "unable to load managed services");
                Vec::new()
            })
            .into_iter()
            .map(|definition| (definition.id.clone(), definition))
            .collect::<HashMap<_, _>>();
        let runtimes = definitions
            .keys()
            .map(|id| (id.clone(), ManagedRuntime::default()))
            .collect();
        let health_client = reqwest::Client::builder()
            .user_agent("LocalDock/0.1 (managed service health check)")
            .timeout(Duration::from_secs(2))
            .connect_timeout(Duration::from_secs(2))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Arc::new(Self {
            store,
            settings,
            host,
            definitions: Mutex::new(definitions),
            runtimes: Mutex::new(runtimes),
            children: Mutex::new(HashMap::new()),
            stdins: Mutex::new(HashMap::new()),
            logs: Mutex::new(HashMap::new()),
            log_file_lock: Mutex::new(()),
            redaction_secrets: Mutex::new(HashMap::new()),
            intentional_stops: Mutex::new(HashSet::new()),
            sequence: AtomicU64::new(1),
            start_lock: AsyncMutex::new(()),
            health_client,
        })
    }

    pub fn snapshot(&self) -> Vec<ManagedService> {
        let definitions = self
            .definitions
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default();
        let runtimes = self
            .runtimes
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default();
        let mut result: Vec<ManagedService> = definitions
            .into_values()
            .map(|definition| {
                let mut runtime = runtimes.get(&definition.id).cloned().unwrap_or_default();
                runtime.uptime_seconds = runtime
                    .started_at
                    .as_deref()
                    .and_then(parse_rfc3339)
                    .map(|started| (chrono::Utc::now() - started).num_seconds().max(0) as u64)
                    .filter(|_| runtime.state == ManagedState::Running);
                ManagedService {
                    definition,
                    runtime,
                }
            })
            .collect();
        result.sort_by(|a, b| {
            a.definition
                .name
                .to_ascii_lowercase()
                .cmp(&b.definition.name.to_ascii_lowercase())
        });
        result
    }

    pub fn running_pid_map(&self) -> HashMap<u32, String> {
        self.runtimes
            .lock()
            .map(|runtimes| {
                runtimes
                    .iter()
                    .filter_map(|(id, runtime)| {
                        if runtime.state == ManagedState::Running {
                            runtime.pid.map(|pid| (pid, id.clone()))
                        } else {
                            None
                        }
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn expected_ports(&self) -> Vec<(String, u16)> {
        self.definitions
            .lock()
            .map(|definitions| {
                definitions
                    .values()
                    .filter_map(|definition| {
                        definition
                            .expected_port
                            .map(|port| (definition.id.clone(), port))
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn counts(&self) -> (usize, usize) {
        let total = self.definitions.lock().map(|d| d.len()).unwrap_or(0);
        let running = self
            .runtimes
            .lock()
            .map(|runtimes| {
                runtimes
                    .values()
                    .filter(|runtime| runtime.state == ManagedState::Running)
                    .count()
            })
            .unwrap_or(0);
        (total, running)
    }

    /// Export every definition. Secret values are never included; only the key
    /// and the "has value" marker survive, so the operator re-enters them.
    pub fn export(&self) -> ManagedServiceBundle {
        ManagedServiceBundle {
            version: 1,
            exported_at: now_rfc3339(),
            services: self
                .snapshot()
                .into_iter()
                .map(|service| service.definition)
                .collect(),
        }
    }

    /// Import definitions from a bundle. Services whose name already exists are
    /// skipped, dependencies are remapped onto the new ids, and one failing
    /// definition never aborts the rest of the import.
    pub fn import(&self, bundle: ManagedServiceBundle) -> ImportReport {
        let mut report = ImportReport::new();
        let mut created: Vec<(String, ManagedServiceDefinition)> = Vec::new();
        let mut remapped: HashMap<String, String> = HashMap::new();
        for definition in bundle.services {
            let duplicate = self
                .definitions
                .lock()
                .map(|existing| {
                    existing
                        .values()
                        .any(|service| service.name.eq_ignore_ascii_case(&definition.name))
                })
                .unwrap_or(false);
            if duplicate {
                report.skipped.push(definition.name);
                continue;
            }
            let name = definition.name.clone();
            let needs_secrets = definition
                .environment
                .iter()
                .any(|variable| variable.is_secret);
            match self.create(input_from_definition(&definition)) {
                Ok(service) => {
                    remapped.insert(definition.id.clone(), service.definition.id.clone());
                    created.push((service.definition.id, definition));
                    report.created.push(name.clone());
                    if needs_secrets {
                        report.needs_secrets.push(name);
                    }
                }
                Err(error) => report.errors.push(format!("{name}: {}", error.message)),
            }
        }
        for (new_id, definition) in created {
            if definition.startup_dependencies.is_empty() {
                continue;
            }
            let mapped = definition
                .startup_dependencies
                .iter()
                .filter_map(|old| remapped.get(old).cloned())
                .collect::<Vec<_>>();
            if mapped.len() == definition.startup_dependencies.len() {
                let mut input = input_from_definition(&definition);
                input.startup_dependencies = mapped;
                if let Err(error) = self.update(&new_id, input) {
                    report.errors.push(format!(
                        "{}: startup dependencies were not linked ({})",
                        definition.name, error.message
                    ));
                }
            } else {
                report.errors.push(format!(
                    "{}: some startup dependencies were not part of the bundle and were dropped.",
                    definition.name
                ));
            }
        }
        report
    }

    pub fn get(&self, id: &str) -> ApiResult<ManagedService> {
        self.snapshot()
            .into_iter()
            .find(|service| service.definition.id == id)
            .ok_or_else(|| ApiError::not_found("Managed service was not found."))
    }

    pub fn create(&self, input: ManagedServiceInput) -> ApiResult<ManagedService> {
        let now = now_rfc3339();
        let definition = self.build_definition(input, uuid::Uuid::new_v4().to_string(), &now)?;
        self.store.save_managed_service(&definition)?;
        if let Ok(mut definitions) = self.definitions.lock() {
            definitions.insert(definition.id.clone(), definition.clone());
        }
        if let Ok(mut runtimes) = self.runtimes.lock() {
            runtimes.insert(definition.id.clone(), ManagedRuntime::default());
        }
        self.emit_updated();
        self.get(&definition.id)
    }

    pub fn update(&self, id: &str, input: ManagedServiceInput) -> ApiResult<ManagedService> {
        self.ensure_not_running(id)?;
        let old = self
            .definitions
            .lock()
            .map_err(|_| ApiError::internal("Managed state lock poisoned"))?
            .get(id)
            .cloned()
            .ok_or_else(|| ApiError::not_found("Managed service was not found."))?;
        let now = now_rfc3339();
        let definition = self.build_definition_with_old(input, id.to_string(), &now, Some(&old))?;
        self.store.save_managed_service(&definition)?;
        if let Ok(mut definitions) = self.definitions.lock() {
            definitions.insert(id.to_string(), definition.clone());
        }
        self.emit_updated();
        self.get(id)
    }

    /// Move every service in `from` to `to` (case-insensitive). An empty `to`
    /// removes the group. Only the label changes, so running services are fine.
    pub fn rename_group(&self, from: &str, to: &str) -> ApiResult<usize> {
        let target = safe_label(to, "", 48).trim().to_string();
        let target = if target.is_empty() {
            None
        } else {
            Some(target)
        };
        let now = now_rfc3339();
        let updated: Vec<ManagedServiceDefinition> = {
            let definitions = self
                .definitions
                .lock()
                .map_err(|_| ApiError::internal("Managed state lock poisoned"))?;
            definitions
                .values()
                .filter(|definition| {
                    definition
                        .group
                        .as_deref()
                        .map(|group| group.eq_ignore_ascii_case(from))
                        .unwrap_or(false)
                })
                .map(|definition| {
                    let mut renamed = definition.clone();
                    renamed.group = target.clone();
                    renamed.updated_at = now.clone();
                    renamed
                })
                .collect()
        };
        if updated.is_empty() {
            return Err(ApiError::not_found("No managed service uses that group."));
        }
        for definition in &updated {
            self.store.save_managed_service(definition)?;
        }
        if let Ok(mut definitions) = self.definitions.lock() {
            for definition in &updated {
                definitions.insert(definition.id.clone(), definition.clone());
            }
        }
        self.emit_updated();
        Ok(updated.len())
    }

    pub fn delete(&self, id: &str) -> ApiResult<()> {
        self.ensure_not_running(id)?;
        let definition = self
            .definitions
            .lock()
            .map_err(|_| ApiError::internal("Managed state lock poisoned"))?
            .get(id)
            .cloned()
            .ok_or_else(|| ApiError::not_found("Managed service was not found."))?;
        let secret_keys = definition
            .environment
            .iter()
            .filter(|variable| variable.is_secret)
            .map(|variable| variable.key.clone())
            .collect::<Vec<_>>();
        SecretStore::delete_all_for_service(id, &secret_keys);
        self.store.delete_managed_service(id)?;
        if let Ok(mut definitions) = self.definitions.lock() {
            definitions.remove(id);
        }
        if let Ok(mut runtimes) = self.runtimes.lock() {
            runtimes.remove(id);
        }
        if let Ok(mut logs) = self.logs.lock() {
            logs.remove(id);
        }
        if let Some(path) = self.log_file_path(id) {
            let _ = std::fs::remove_file(&path);
            let _ = std::fs::remove_file(path.with_extension("log.1"));
        }
        self.emit_updated();
        Ok(())
    }

    pub async fn start(self: &Arc<Self>, id: &str) -> ApiResult<ManagedService> {
        let _guard = self.start_lock.lock().await;
        let mut stack = Vec::new();
        self.start_inner(id, &mut stack).await
    }

    async fn start_inner(
        self: &Arc<Self>,
        id: &str,
        stack: &mut Vec<String>,
    ) -> ApiResult<ManagedService> {
        if stack.iter().any(|entry| entry == id) {
            return Err(ApiError::new(
                "dependency_cycle",
                format!("Startup dependency cycle detected: {}", stack.join(" -> ")),
            ));
        }
        stack.push(id.to_string());
        let definition = self
            .definitions
            .lock()
            .map_err(|_| ApiError::internal("Managed state lock poisoned"))?
            .get(id)
            .cloned()
            .ok_or_else(|| ApiError::not_found("Managed service was not found."))?;

        {
            let runtimes = self
                .runtimes
                .lock()
                .map_err(|_| ApiError::internal("Managed state lock poisoned"))?;
            if let Some(runtime) = runtimes.get(id) {
                if matches!(
                    runtime.state,
                    ManagedState::Running | ManagedState::Starting
                ) {
                    drop(runtimes);
                    stack.pop();
                    return self.get(id);
                }
            }
        }

        for dependency in &definition.startup_dependencies {
            if !self
                .definitions
                .lock()
                .map(|definitions| definitions.contains_key(dependency))
                .unwrap_or(false)
            {
                stack.pop();
                return Err(ApiError::validation(format!(
                    "Dependency '{}' was not found.",
                    dependency
                )));
            }
            let result = Box::pin(self.start_inner(dependency, stack)).await;
            if let Err(error) = result {
                stack.pop();
                return Err(ApiError::new(
                    "dependency_failed",
                    format!(
                        "Could not start dependency '{}': {}",
                        self.display_name(dependency),
                        error.message
                    ),
                ));
            }
        }

        let launch = match self.build_launch(&definition) {
            Ok(launch) => launch,
            Err(error) => {
                self.set_runtime(id, |runtime| {
                    runtime.state = ManagedState::Failed;
                    runtime.last_error = Some(error.message.clone());
                });
                stack.pop();
                return Err(error);
            }
        };

        self.set_runtime(id, |runtime| {
            runtime.state = ManagedState::Starting;
            runtime.last_error = None;
            runtime.exit_code = None;
            runtime.health = HealthInfo::default();
        });
        self.emit_updated();

        let mut command = Command::new(&launch.program);
        command.args(&launch.arguments);
        command.current_dir(&launch.working_directory);
        command.envs(launch.environment.iter().map(|(key, value)| (key, value)));
        command.stdin(std::process::Stdio::piped());
        command.stdout(std::process::Stdio::piped());
        command.stderr(std::process::Stdio::piped());
        command.kill_on_drop(false);
        #[cfg(windows)]
        {
            command.creation_flags(WINDOWS_CREATE_NEW_PROCESS_GROUP | WINDOWS_CREATE_NO_WINDOW);
        }
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(error) => {
                self.set_runtime(id, |runtime| {
                    runtime.state = ManagedState::Failed;
                    runtime.last_error = Some(format!("Unable to start process: {error}"));
                });
                self.emit_updated();
                stack.pop();
                return Err(ApiError::new(
                    "spawn_failed",
                    format!("Unable to start '{}': {error}", definition.name),
                ));
            }
        };
        let Some(pid) = child.id() else {
            let _ = child.kill().await;
            self.set_runtime(id, |runtime| {
                runtime.state = ManagedState::Failed;
                runtime.last_error = Some("The spawned process has no PID.".into());
            });
            stack.pop();
            return Err(ApiError::new(
                "spawn_failed",
                "The spawned process has no PID.",
            ));
        };

        if let Some(stdout) = child.stdout.take() {
            self.spawn_log_reader(stdout, id.to_string(), "stdout");
        }
        if let Some(stderr) = child.stderr.take() {
            self.spawn_log_reader(stderr, id.to_string(), "stderr");
        }
        if let Some(stdin) = child.stdin.take() {
            if let Ok(mut stdins) = self.stdins.lock() {
                stdins.insert(id.to_string(), stdin);
            }
        }
        let child = Arc::new(AsyncMutex::new(Some(child)));
        if let Ok(mut children) = self.children.lock() {
            children.insert(id.to_string(), child.clone());
        }
        if let Ok(mut secrets) = self.redaction_secrets.lock() {
            secrets.insert(id.to_string(), launch.secret_values.clone());
        }
        self.set_runtime(id, |runtime| {
            runtime.state = ManagedState::Starting;
            runtime.pid = Some(pid);
            runtime.started_at = Some(now_rfc3339());
            runtime.last_exit_at = None;
            runtime.exit_code = None;
            runtime.last_error = None;
        });
        self.append_log(
            id,
            "system",
            format!(
                "Started '{}' (PID {pid}) from {}",
                definition.name,
                launch.program.display()
            ),
        );
        Self::spawn_exit_watcher(Arc::downgrade(self), id.to_string(), child);
        self.emit_updated();

        let timeout = Duration::from_secs(definition.startup_timeout_secs.clamp(1, 600));
        let readiness = self.wait_until_ready(&definition, pid, timeout).await;
        let alive = crate::winapi::is_process_alive(pid);
        match readiness {
            Ok(health) => {
                if !alive {
                    self.set_runtime(id, |runtime| {
                        runtime.state = ManagedState::Failed;
                        runtime.last_error = Some("Process exited during startup.".into());
                    });
                    self.emit_updated();
                    stack.pop();
                    return Err(ApiError::new(
                        "process_exited",
                        format!("'{}' exited during startup.", definition.name),
                    ));
                }
                self.set_runtime(id, |runtime| {
                    runtime.state = ManagedState::Running;
                    if let Some(health) = health.clone() {
                        runtime.health = health;
                    }
                });
                self.append_log(id, "system", "Service is ready.".to_string());
            }
            Err(error) => {
                if !alive {
                    self.set_runtime(id, |runtime| {
                        runtime.state = ManagedState::Failed;
                        runtime.last_error = Some(error.message.clone());
                    });
                    self.emit_updated();
                    stack.pop();
                    return Err(error);
                }
                self.set_runtime(id, |runtime| {
                    runtime.state = ManagedState::Running;
                    runtime.last_error = Some(error.message.clone());
                });
                self.append_log(
                    id,
                    "system",
                    format!(
                        "Process is running but readiness check failed: {}",
                        error.message
                    ),
                );
            }
        }
        self.emit_updated();
        stack.pop();
        self.get(id)
    }

    pub async fn stop(
        self: &Arc<Self>,
        id: &str,
        force: bool,
        confirm: bool,
    ) -> ApiResult<ManagedService> {
        let definition = self
            .definitions
            .lock()
            .map_err(|_| ApiError::internal("Managed state lock poisoned"))?
            .get(id)
            .cloned()
            .ok_or_else(|| ApiError::not_found("Managed service was not found."))?;
        let runtime = self
            .runtimes
            .lock()
            .map_err(|_| ApiError::internal("Managed state lock poisoned"))?
            .get(id)
            .cloned()
            .unwrap_or_default();
        let Some(pid) = runtime.pid else {
            self.set_runtime(id, |runtime| {
                runtime.state = ManagedState::Stopped;
                runtime.health = HealthInfo::default();
            });
            return self.get(id);
        };
        if runtime.state == ManagedState::Stopped && !crate::winapi::is_process_alive(pid) {
            return self.get(id);
        }
        if force && !confirm {
            return Err(ApiError::new(
                "confirmation_required",
                "Force stop requires explicit confirmation.",
            ));
        }
        self.set_intentional_stop(id, true);
        self.set_runtime(id, |runtime| {
            runtime.state = ManagedState::Stopping;
            runtime.last_error = None;
        });
        self.emit_updated();

        if force {
            self.append_log(
                id,
                "system",
                "Force stop requested by the user.".to_string(),
            );
            if let Some(child) = self
                .children
                .lock()
                .ok()
                .and_then(|children| children.get(id).cloned())
            {
                let mut guard = child.lock().await;
                if let Some(child) = guard.as_mut() {
                    if let Err(error) = child.kill().await {
                        tracing::warn!(%error, "failed to terminate managed child");
                    }
                    let _ = child.wait().await;
                }
                *guard = None;
            }
            self.finish_stop(id, None);
            self.emit_updated();
            return self.get(id);
        }

        let strategy = definition.shutdown_strategy;
        self.append_log(
            id,
            "system",
            format!("Graceful stop requested ({})", strategy.as_str()),
        );
        match strategy {
            ShutdownStrategy::StdinEof => {
                let stdin = self
                    .stdins
                    .lock()
                    .ok()
                    .and_then(|mut stdins| stdins.remove(id));
                drop(stdin);
            }
            ShutdownStrategy::WindowClose => {
                let windows = crate::winapi::request_window_close(pid);
                self.append_log(
                    id,
                    "system",
                    format!("Sent WM_CLOSE to {windows} top-level window(s)."),
                );
                if windows == 0 {
                    // Console tools launched with CREATE_NO_WINDOW have no window to
                    // close, but LocalDock created them in their own process group,
                    // so CTRL_BREAK is still addressable. This mirrors the graceful
                    // path used for discovered processes.
                    let sent = crate::winapi::request_console_break(pid);
                    self.append_log(
                        id,
                        "system",
                        if sent {
                            "No window was found; sent CTRL_BREAK to the process group.".to_string()
                        } else {
                            "No window was found and the process has no addressable console."
                                .to_string()
                        },
                    );
                }
            }
            ShutdownStrategy::ConsoleBreak => {
                let sent = crate::winapi::request_console_break(pid);
                self.append_log(
                    id,
                    "system",
                    if sent {
                        "Sent CTRL_BREAK to the process group.".into()
                    } else {
                        "No console is attached to the process; CTRL_BREAK was not delivered."
                            .to_string()
                    },
                );
            }
            ShutdownStrategy::Taskkill => {
                let _ = run_taskkill(pid, false).await;
            }
            ShutdownStrategy::None => {
                self.set_runtime(id, |runtime| {
                    runtime.state = ManagedState::Running;
                    runtime.last_error =
                        Some("No graceful shutdown strategy is configured.".into());
                });
                self.set_intentional_stop(id, false);
                self.emit_updated();
                return Err(ApiError::new(
                    "graceful_stop_unsupported",
                    "This service has no graceful shutdown strategy. Use Force Stop if you are sure.",
                ));
            }
        }
        let deadline = Instant::now() + Duration::from_secs(6);
        while Instant::now() < deadline {
            if !crate::winapi::is_process_alive(pid) {
                self.finish_stop(id, None);
                self.emit_updated();
                return self.get(id);
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        self.set_intentional_stop(id, false);
        self.set_runtime(id, |runtime| {
            runtime.state = ManagedState::Running;
            runtime.last_error =
                Some("Graceful stop was requested, but the process is still running.".into());
        });
        self.emit_updated();
        Err(ApiError::new(
            "graceful_stop_failed",
            "The process did not exit after a graceful stop request. Use Force Stop only after confirming it is safe.",
        ))
    }

    pub async fn restart(self: &Arc<Self>, id: &str) -> ApiResult<ManagedService> {
        let runtime = self
            .runtimes
            .lock()
            .map_err(|_| ApiError::internal("Managed state lock poisoned"))?
            .get(id)
            .cloned()
            .unwrap_or_default();
        if matches!(
            runtime.state,
            ManagedState::Running | ManagedState::Starting
        ) {
            self.stop(id, false, false).await?;
        }
        self.start(id).await
    }

    pub async fn start_all(self: &Arc<Self>) -> Vec<ApiResult<ManagedService>> {
        let mut results = Vec::new();
        let mut ids = self
            .definitions
            .lock()
            .map(|definitions| definitions.keys().cloned().collect::<Vec<_>>())
            .unwrap_or_default();
        ids.sort();
        for id in ids {
            results.push(self.start(&id).await);
        }
        results
    }

    pub async fn stop_all(self: &Arc<Self>) -> Vec<ApiResult<ManagedService>> {
        let mut results = Vec::new();
        let ids = self
            .definitions
            .lock()
            .map(|definitions| definitions.keys().cloned().collect::<Vec<_>>())
            .unwrap_or_default();
        for id in ids {
            results.push(self.stop(&id, false, false).await);
        }
        results
    }

    /// Start every service that belongs to `group` (case-insensitive).
    pub async fn start_group(self: &Arc<Self>, group: &str) -> Vec<ApiResult<ManagedService>> {
        let mut results = Vec::new();
        for id in self.group_members(group) {
            results.push(self.start(&id).await);
        }
        results
    }

    pub async fn stop_group(self: &Arc<Self>, group: &str) -> Vec<ApiResult<ManagedService>> {
        let mut results = Vec::new();
        for id in self.group_members(group) {
            results.push(self.stop(&id, false, false).await);
        }
        results
    }

    fn group_members(&self, group: &str) -> Vec<String> {
        let mut ids = self
            .definitions
            .lock()
            .map(|definitions| {
                definitions
                    .values()
                    .filter(|definition| {
                        definition
                            .group
                            .as_deref()
                            .map(|value| value.eq_ignore_ascii_case(group))
                            .unwrap_or(false)
                    })
                    .map(|definition| definition.id.clone())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        ids.sort();
        ids
    }

    pub async fn start_auto_services(self: &Arc<Self>) {
        let auto = self
            .definitions
            .lock()
            .map(|definitions| {
                definitions
                    .values()
                    .filter(|definition| definition.auto_start)
                    .map(|definition| definition.id.clone())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        for id in auto {
            tokio::time::sleep(Duration::from_millis(750)).await;
            if let Err(error) = self.start(&id).await {
                tracing::warn!(service = %id, %error, "auto-start failed");
            }
        }
    }

    pub fn logs(&self, id: &str, limit: usize) -> ApiResult<ManagedLogs> {
        self.get(id)?;
        let logs = self
            .logs
            .lock()
            .map_err(|_| ApiError::internal("Log buffer lock poisoned"))?;
        let entries = logs.get(id).cloned().unwrap_or_default();
        let limit = limit.clamp(10, 2000);
        let truncated = entries.len() > limit;
        let slice = entries
            .into_iter()
            .rev()
            .take(limit)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        Ok(ManagedLogs {
            service_id: id.to_string(),
            entries: slice,
            truncated,
        })
    }

    pub fn clear_logs(&self, id: &str) -> ApiResult<()> {
        self.get(id)?;
        if let Ok(mut logs) = self.logs.lock() {
            logs.remove(id);
        }
        if let Some(path) = self.log_file_path(id) {
            let _ = std::fs::remove_file(&path);
            let _ = std::fs::remove_file(path.with_extension("log.1"));
        }
        Ok(())
    }

    /// Tail of the persisted log file for a service, falling back to the
    /// in-memory ring buffer when no file exists yet.
    pub fn export_logs(&self, id: &str, max_lines: usize) -> ApiResult<String> {
        self.get(id)?;
        let limit = max_lines.clamp(10, 20_000);
        if let Some(path) = self.log_file_path(id) {
            if let Ok(text) = std::fs::read_to_string(&path) {
                let lines: Vec<&str> = text.lines().collect();
                let start = lines.len().saturating_sub(limit);
                return Ok(lines[start..].join("\n"));
            }
        }
        let logs = self
            .logs
            .lock()
            .map_err(|_| ApiError::internal("Log buffer lock poisoned"))?;
        let entries = logs.get(id).cloned().unwrap_or_default();
        let start = entries.len().saturating_sub(limit);
        Ok(entries
            .iter()
            .skip(start)
            .map(|entry| format!("{} [{}] {}", entry.timestamp, entry.stream, entry.text))
            .collect::<Vec<_>>()
            .join("\n"))
    }

    pub fn all_logs(&self, limit_per_service: usize) -> Vec<ManagedLogEvent> {
        let logs = self
            .logs
            .lock()
            .map(|logs| logs.clone())
            .unwrap_or_default();
        let definitions = self
            .definitions
            .lock()
            .map(|definitions| definitions.clone())
            .unwrap_or_default();
        let mut result = Vec::new();
        for (service_id, entries) in logs {
            let service_name = definitions
                .get(&service_id)
                .map(|definition| definition.name.clone())
                .unwrap_or_else(|| service_id.clone());
            for entry in entries
                .into_iter()
                .rev()
                .take(limit_per_service.clamp(10, 500))
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
            {
                result.push(ManagedLogEvent {
                    service_id: service_id.clone(),
                    service_name: service_name.clone(),
                    entry,
                });
            }
        }
        result.sort_by(|a, b| a.entry.timestamp.cmp(&b.entry.timestamp));
        result
    }

    fn build_definition(
        &self,
        input: ManagedServiceInput,
        id: String,
        now: &str,
    ) -> ApiResult<ManagedServiceDefinition> {
        self.build_definition_with_old(input, id, now, None)
    }

    fn build_definition_with_old(
        &self,
        input: ManagedServiceInput,
        id: String,
        now: &str,
        old: Option<&ManagedServiceDefinition>,
    ) -> ApiResult<ManagedServiceDefinition> {
        let name = safe_label(&input.name, "", 80);
        if name.is_empty() {
            return Err(ApiError::validation("Service name is required."));
        }
        let executable = crate::security::validate_executable(&input.executable)?;
        validate_no_shell(&executable)?;
        if input.arguments.len() > 64 {
            return Err(ApiError::validation("At most 64 arguments are allowed."));
        }
        for argument in &input.arguments {
            if argument.len() > 8192 || argument.contains('\0') {
                return Err(ApiError::validation(
                    "An argument is too long or contains NUL.",
                ));
            }
        }
        let working_directory = normalize_directory(
            input
                .working_directory
                .as_deref()
                .or(input.project_directory.as_deref()),
            "Working directory",
        )?;
        let project_directory =
            normalize_directory(input.project_directory.as_deref(), "Project directory")?;
        if input.environment.len() > 64 {
            return Err(ApiError::validation(
                "At most 64 environment variables are allowed.",
            ));
        }
        let mut seen_keys = HashSet::new();
        let old_secrets: HashMap<String, bool> = old
            .map(|definition| {
                definition
                    .environment
                    .iter()
                    .filter(|variable| variable.is_secret)
                    .map(|variable| (variable.key.clone(), variable.has_value))
                    .collect()
            })
            .unwrap_or_default();
        let mut environment = Vec::new();
        let mut current_secret_keys = HashSet::new();
        for variable in input.environment {
            crate::security::validate_env_key(&variable.key)?;
            let key = variable.key.trim().to_string();
            if !seen_keys.insert(key.clone()) {
                return Err(ApiError::validation(format!(
                    "Duplicate environment variable '{key}'."
                )));
            }
            if variable.is_secret {
                let provided = variable.value.unwrap_or_default();
                let has_value = if provided.is_empty() {
                    old_secrets.get(&key).copied().unwrap_or(false)
                } else {
                    SecretStore::set(&id, &key, &provided)?;
                    true
                };
                current_secret_keys.insert(key.clone());
                environment.push(EnvVarInfo {
                    key,
                    is_secret: true,
                    has_value,
                    value: None,
                });
            } else {
                let value = variable.value.unwrap_or_default();
                if value.len() > 65_536 {
                    return Err(ApiError::validation(format!(
                        "Environment variable '{key}' is too large."
                    )));
                }
                environment.push(EnvVarInfo {
                    key,
                    is_secret: false,
                    has_value: !value.is_empty(),
                    value: Some(value),
                });
            }
        }
        if let Some(old) = old {
            let stale = old
                .environment
                .iter()
                .filter(|variable| variable.is_secret)
                .map(|variable| variable.key.clone())
                .filter(|key| !current_secret_keys.contains(key))
                .collect::<Vec<_>>();
            SecretStore::delete_all_for_service(&id, &stale);
        }
        let health_check_url = match input.health_check_url.as_deref().map(str::trim) {
            Some("") | None => None,
            Some(url) => {
                let settings = self
                    .settings
                    .read()
                    .map(|settings| settings.clone())
                    .unwrap_or_default();
                let parsed = crate::security::validate_dashboard_url(url, &settings)?;
                Some(parsed.to_string())
            }
        };
        if let Some(port) = input.expected_port {
            if port == 0 {
                return Err(ApiError::validation(
                    "Expected port must be between 1 and 65535.",
                ));
            }
        }
        if let Some(health) = &health_check_url {
            let parsed = url::Url::parse(health).ok();
            if let (Some(port), Some(parsed)) = (input.expected_port, parsed) {
                if let Some(health_port) = parsed.port_or_known_default() {
                    if health_port != port {
                        // Not fatal: health endpoints can use another port, but
                        // readiness would be surprising. Keep it as user intent.
                        tracing::debug!(
                            port,
                            health_port,
                            "managed health URL uses a different port"
                        );
                    }
                }
            }
        }
        if let Ok(definitions) = self.definitions.lock() {
            for dependency in &input.startup_dependencies {
                if dependency == &id {
                    return Err(ApiError::validation("A service cannot depend on itself."));
                }
                if !definitions.contains_key(dependency) && old.is_none() {
                    return Err(ApiError::validation(format!(
                        "Startup dependency '{}' was not found. Create dependencies first.",
                        dependency
                    )));
                }
                if !definitions.contains_key(dependency) {
                    return Err(ApiError::validation(format!(
                        "Startup dependency '{}' was not found.",
                        dependency
                    )));
                }
            }
        }
        let group = input
            .group
            .as_deref()
            .map(|group| safe_label(group, "", 48))
            .filter(|group| !group.is_empty());
        let definition = ManagedServiceDefinition {
            id,
            name,
            project_directory,
            executable,
            arguments: input.arguments,
            environment,
            working_directory,
            expected_port: input.expected_port,
            health_check_url,
            startup_dependencies: input.startup_dependencies,
            startup_timeout_secs: input.startup_timeout_secs.clamp(1, 600),
            shutdown_strategy: input.shutdown_strategy,
            auto_start: input.auto_start,
            group,
            restart_policy: input.restart_policy,
            max_restart_attempts: input.max_restart_attempts.min(10),
            created_at: old
                .map(|value| value.created_at.clone())
                .unwrap_or_else(|| now.to_string()),
            updated_at: now.to_string(),
        };
        Ok(definition)
    }

    fn build_launch(&self, definition: &ManagedServiceDefinition) -> ApiResult<LaunchSpec> {
        let program = resolve_program(&definition.executable)?;
        if let Some(extension) = program.extension().and_then(|ext| ext.to_str()) {
            if matches!(
                extension.to_ascii_lowercase().as_str(),
                "cmd" | "bat" | "ps1" | "vbs" | "js"
            ) {
                return Err(ApiError::new(
                    "unsafe_executable",
                    "LocalDock never launches scripts through a command interpreter. Register the native executable (for example node.exe or python.exe) instead.",
                ));
            }
        }
        if let Some(name) = program.file_name().and_then(|name| name.to_str()) {
            let lower = name.to_ascii_lowercase();
            if matches!(
                lower.as_str(),
                "cmd.exe"
                    | "powershell.exe"
                    | "pwsh.exe"
                    | "wscript.exe"
                    | "cscript.exe"
                    | "mshta.exe"
            ) {
                return Err(ApiError::new(
                    "unsafe_executable",
                    "Command interpreters and script hosts cannot be registered as managed services.",
                ));
            }
        }
        if let Ok(current) = std::env::current_exe() {
            if current == program {
                return Err(ApiError::new(
                    "unsafe_executable",
                    "LocalDock cannot manage itself as a child process.",
                ));
            }
        }
        let working_directory = definition
            .working_directory
            .as_deref()
            .map(PathBuf::from)
            .or_else(|| definition.project_directory.as_deref().map(PathBuf::from))
            .or_else(|| program.parent().map(Path::to_path_buf))
            .unwrap_or_else(|| PathBuf::from("."));
        if !working_directory.is_dir() {
            return Err(ApiError::validation(format!(
                "Working directory '{}' does not exist.",
                working_directory.display()
            )));
        }
        let mut environment = Vec::new();
        let mut secret_values = Vec::new();
        for variable in &definition.environment {
            if variable.is_secret {
                if variable.has_value {
                    let value = SecretStore::get(&definition.id, &variable.key).ok_or_else(|| {
                        ApiError::new(
                            "secret_missing",
                            format!(
                                "Secret '{}' is unavailable in Windows Credential Manager. Re-enter it in the service editor.",
                                variable.key
                            ),
                        )
                    })?;
                    secret_values.push(value.clone());
                    environment.push((variable.key.clone(), value));
                }
            } else if let Some(value) = &variable.value {
                environment.push((variable.key.clone(), value.clone()));
            }
        }
        Ok(LaunchSpec {
            program,
            arguments: definition.arguments.clone(),
            working_directory,
            environment,
            secret_values,
        })
    }

    async fn wait_until_ready(
        &self,
        definition: &ManagedServiceDefinition,
        pid: u32,
        timeout: Duration,
    ) -> ApiResult<Option<HealthInfo>> {
        if definition.expected_port.is_none() && definition.health_check_url.is_none() {
            tokio::time::sleep(Duration::from_millis(350)).await;
            return Ok(None);
        }
        let deadline = Instant::now() + timeout;
        loop {
            if !crate::winapi::is_process_alive(pid) {
                return Err(ApiError::new(
                    "process_exited",
                    "The process exited before it became ready.",
                ));
            }
            if let Some(url) = &definition.health_check_url {
                if let Some(health) = self.check_health(url).await {
                    if matches!(
                        health.status,
                        HealthStatus::Healthy | HealthStatus::Degraded
                    ) {
                        return Ok(Some(health));
                    }
                }
            } else if let Some(port) = definition.expected_port {
                if self.port_open(port).await {
                    let checked_at = now_rfc3339();
                    return Ok(Some(HealthInfo {
                        status: HealthStatus::Healthy,
                        http_status: None,
                        latency_ms: None,
                        checked_at: Some(checked_at),
                        detail: Some(format!("TCP port {port} is accepting connections.")),
                        url: None,
                    }));
                }
            }
            if Instant::now() >= deadline {
                return Err(ApiError::new(
                    "startup_timeout",
                    format!(
                        "The process did not satisfy its readiness check within {} seconds.",
                        definition.startup_timeout_secs
                    ),
                ));
            }
            tokio::time::sleep(Duration::from_millis(400)).await;
        }
    }

    async fn check_health(&self, url: &str) -> Option<HealthInfo> {
        let started = Instant::now();
        match self.health_client.get(url).send().await {
            Ok(response) => {
                let status = response.status();
                let health_status = if status.is_success() || status.is_redirection() {
                    HealthStatus::Healthy
                } else if status.is_client_error() {
                    HealthStatus::Degraded
                } else {
                    HealthStatus::Unhealthy
                };
                Some(HealthInfo {
                    status: health_status,
                    http_status: Some(status.as_u16()),
                    latency_ms: Some(started.elapsed().as_millis() as u64),
                    checked_at: Some(now_rfc3339()),
                    detail: Some(format!("HTTP {}", status.as_u16())),
                    url: Some(url.to_string()),
                })
            }
            Err(error) => Some(HealthInfo {
                status: HealthStatus::Unhealthy,
                http_status: None,
                latency_ms: Some(started.elapsed().as_millis() as u64),
                checked_at: Some(now_rfc3339()),
                detail: Some(error.to_string()),
                url: Some(url.to_string()),
            }),
        }
    }

    async fn port_open(&self, port: u16) -> bool {
        let v4 = std::net::SocketAddr::from(([127, 0, 0, 1], port));
        let v6 = std::net::SocketAddr::from(([0, 0, 0, 0, 0, 0, 0, 1], port));
        tokio::task::spawn_blocking(move || {
            std::net::TcpStream::connect_timeout(&v4, Duration::from_millis(300)).is_ok()
                || std::net::TcpStream::connect_timeout(&v6, Duration::from_millis(300)).is_ok()
        })
        .await
        .unwrap_or(false)
    }

    fn spawn_log_reader<R>(self: &Arc<Self>, reader: R, service_id: String, stream: &'static str)
    where
        R: tokio::io::AsyncRead + Unpin + Send + 'static,
    {
        let manager = Arc::downgrade(self);
        tokio::spawn(async move {
            let mut lines = BufReader::new(reader).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let text = truncate_log_line(line, LOG_LINE_LIMIT);
                if let Some(manager) = manager.upgrade() {
                    manager.append_log(&service_id, stream, text);
                } else {
                    break;
                }
            }
        });
    }

    fn spawn_exit_watcher(
        manager: std::sync::Weak<Self>,
        service_id: String,
        child: Arc<AsyncMutex<Option<Child>>>,
    ) {
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_millis(400)).await;
                let status = {
                    let mut guard = child.lock().await;
                    let Some(child) = guard.as_mut() else {
                        return;
                    };
                    match child.try_wait() {
                        Ok(Some(status)) => Some(status),
                        Ok(None) => None,
                        Err(error) => {
                            tracing::warn!(%error, "managed child wait failed");
                            return;
                        }
                    }
                };
                if let Some(status) = status {
                    if let Some(manager) = manager.upgrade() {
                        manager.on_exit(&service_id, status.code());
                    }
                    let mut guard = child.lock().await;
                    *guard = None;
                    return;
                }
            }
        });
    }

    fn on_exit(self: &Arc<Self>, id: &str, exit_code: Option<i32>) {
        let intentional = self
            .intentional_stops
            .lock()
            .map(|mut stops| stops.remove(id))
            .unwrap_or(false);
        self.set_runtime(id, |runtime| {
            runtime.state = if exit_code == Some(0) {
                ManagedState::Stopped
            } else {
                ManagedState::Failed
            };
            runtime.pid = None;
            runtime.exit_code = exit_code;
            runtime.last_exit_at = Some(now_rfc3339());
            runtime.health = HealthInfo::default();
            if !intentional && exit_code != Some(0) {
                runtime.last_error = Some(format!(
                    "Process exited unexpectedly with code {}.",
                    exit_code
                        .map(|code| code.to_string())
                        .unwrap_or_else(|| "unknown".into())
                ));
            }
        });
        self.append_log(
            id,
            "system",
            format!(
                "Process exited with code {}.",
                exit_code
                    .map(|code| code.to_string())
                    .unwrap_or_else(|| "unknown".into())
            ),
        );
        self.emit_updated();
        let notify = self
            .settings
            .read()
            .map(|settings| settings.notifications_enabled)
            .unwrap_or(false);
        if notify && !intentional {
            let name = self.display_name(id);
            self.host.notify(
                "Managed service stopped",
                &format!(
                    "{name} exited with code {}.",
                    exit_code
                        .map(|code| code.to_string())
                        .unwrap_or_else(|| "unknown".into())
                ),
            );
        }
        self.schedule_restart(id, exit_code, intentional);
    }

    /// Apply the definition's restart policy after an unexpected exit. The delay
    /// grows with each consecutive attempt and the budget is refilled once the
    /// service has been running healthily for a minute.
    fn schedule_restart(self: &Arc<Self>, id: &str, exit_code: Option<i32>, intentional: bool) {
        let definition = match self
            .definitions
            .lock()
            .ok()
            .and_then(|definitions| definitions.get(id).cloned())
        {
            Some(definition) => definition,
            None => return,
        };
        if intentional {
            self.set_runtime(id, |runtime| runtime.restart_attempts = 0);
            return;
        }
        if definition.restart_policy != RestartPolicy::OnFailure {
            self.set_runtime(id, |runtime| runtime.restart_attempts = 0);
            return;
        }
        let runtime = self.runtime_of(id);
        if runtime.state != ManagedState::Failed {
            return;
        }
        let attempts = runtime.restart_attempts;
        let limit = definition.max_restart_attempts.min(10);
        if limit == 0 || attempts >= limit {
            self.append_log(
                id,
                "system",
                format!(
                    "Restart policy on-failure: giving up after {attempts} of {limit} attempts."
                ),
            );
            self.set_runtime(id, |runtime| {
                runtime.last_error = Some(format!(
                    "Exited with code {} and the restart limit ({limit}) was reached.",
                    exit_code
                        .map(|code| code.to_string())
                        .unwrap_or_else(|| "unknown".into())
                ));
            });
            self.emit_updated();
            return;
        }
        let delay = restart_delay_seconds(attempts);
        self.set_runtime(id, |runtime| {
            runtime.restart_attempts = attempts + 1;
            runtime.last_error = Some(format!(
                "Restarting in {delay}s (attempt {} of {limit}).",
                attempts + 1
            ));
        });
        self.append_log(
            id,
            "system",
            format!(
                "Restart policy on-failure: retrying in {delay}s (attempt {} of {limit}).",
                attempts + 1
            ),
        );
        self.emit_updated();

        let manager = self.clone();
        let service_id = id.to_string();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(delay)).await;
            let current = manager.runtime_of(&service_id);
            if current.state != ManagedState::Failed || current.pid.is_some() {
                // The user stopped or restarted the service in the meantime.
                return;
            }
            match manager.start(&service_id).await {
                Ok(service) => {
                    if service.runtime.state != ManagedState::Running {
                        return;
                    }
                    // Refill the restart budget once the service stays up.
                    let started_pid = service.runtime.pid;
                    let manager = manager.clone();
                    let id = service_id.clone();
                    tokio::spawn(async move {
                        tokio::time::sleep(Duration::from_secs(60)).await;
                        let runtime = manager.runtime_of(&id);
                        if runtime.state == ManagedState::Running && runtime.pid == started_pid {
                            manager.set_runtime(&id, |runtime| runtime.restart_attempts = 0);
                        }
                    });
                }
                Err(error) => {
                    tracing::warn!(service = %service_id, %error, "automatic restart failed");
                    manager.schedule_restart(&service_id, None, false);
                }
            }
        });
    }

    fn finish_stop(&self, id: &str, exit_code: Option<i32>) {
        if let Ok(mut stdins) = self.stdins.lock() {
            stdins.remove(id);
        }
        self.set_runtime(id, |runtime| {
            runtime.state = ManagedState::Stopped;
            runtime.pid = None;
            runtime.exit_code = exit_code;
            runtime.last_exit_at = Some(now_rfc3339());
            runtime.health = HealthInfo::default();
            runtime.last_error = None;
        });
        self.append_log(id, "system", "Service stopped.".to_string());
        self.emit_updated();
    }

    fn append_log(&self, id: &str, stream: &str, text: String) {
        let secrets = self
            .redaction_secrets
            .lock()
            .map(|secrets| secrets.get(id).cloned().unwrap_or_default())
            .unwrap_or_default();
        let text = redact_values(&text, &secrets);
        let entry = LogEntry {
            seq: self.sequence.fetch_add(1, Ordering::Relaxed),
            timestamp: now_rfc3339(),
            stream: stream.to_string(),
            text,
        };
        if let Ok(mut logs) = self.logs.lock() {
            let buffer = logs.entry(id.to_string()).or_default();
            buffer.push_back(entry.clone());
            while buffer.len() > LOG_CAPACITY {
                buffer.pop_front();
            }
        }
        self.write_log_file(id, &entry);
        let service_name = self.display_name(id);
        self.host.emit_log(ManagedLogEvent {
            service_id: id.to_string(),
            service_name,
            entry,
        });
    }

    fn log_file_path(&self, id: &str) -> Option<PathBuf> {
        let dir = self.host.log_dir()?;
        let safe_id: String = id
            .chars()
            .filter(|character| character.is_ascii_alphanumeric() || *character == '-')
            .take(80)
            .collect();
        if safe_id.is_empty() {
            return None;
        }
        Some(dir.join(format!("{safe_id}.log")))
    }

    /// Append the redacted entry to `<log_dir>/<id>.log`, rotating once the file
    /// passes `LOG_FILE_LIMIT` so a chatty service cannot grow without bound.
    fn write_log_file(&self, id: &str, entry: &LogEntry) {
        let Some(path) = self.log_file_path(id) else {
            return;
        };
        let Ok(_guard) = self.log_file_lock.lock() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(metadata) = std::fs::metadata(&path) {
            if metadata.len() as usize > LOG_FILE_LIMIT {
                let rotated = path.with_extension("log.1");
                let _ = std::fs::remove_file(&rotated);
                let _ = std::fs::rename(&path, &rotated);
            }
        }
        use std::io::Write;
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
        {
            let _ = writeln!(
                file,
                "{} [{}] {}",
                entry.timestamp, entry.stream, entry.text
            );
        }
    }

    fn set_runtime(&self, id: &str, update: impl FnOnce(&mut ManagedRuntime)) {
        if let Ok(mut runtimes) = self.runtimes.lock() {
            let runtime = runtimes.entry(id.to_string()).or_default();
            update(runtime);
        }
    }

    fn set_intentional_stop(&self, id: &str, value: bool) {
        if let Ok(mut stops) = self.intentional_stops.lock() {
            if value {
                stops.insert(id.to_string());
            } else {
                stops.remove(id);
            }
        }
    }

    fn emit_updated(&self) {
        self.host.emit_updated(self.snapshot());
    }

    fn ensure_not_running(&self, id: &str) -> ApiResult<()> {
        let runtimes = self
            .runtimes
            .lock()
            .map_err(|_| ApiError::internal("Managed state lock poisoned"))?;
        let state = runtimes.get(id).map(|runtime| runtime.state);
        if matches!(
            state,
            Some(ManagedState::Running) | Some(ManagedState::Starting)
        ) {
            return Err(ApiError::new(
                "service_running",
                "Stop the managed service before editing or deleting it.",
            ));
        }
        Ok(())
    }

    fn runtime_of(&self, id: &str) -> ManagedRuntime {
        self.runtimes
            .lock()
            .map(|runtimes| runtimes.get(id).cloned().unwrap_or_default())
            .unwrap_or_default()
    }

    fn display_name(&self, id: &str) -> String {
        self.definitions
            .lock()
            .ok()
            .and_then(|definitions| {
                definitions
                    .get(id)
                    .map(|definition| definition.name.clone())
            })
            .unwrap_or_else(|| id.to_string())
    }
}

struct LaunchSpec {
    program: PathBuf,
    arguments: Vec<String>,
    working_directory: PathBuf,
    environment: Vec<(String, String)>,
    secret_values: Vec<String>,
}

/// Parse a clipboard/JSON import payload with size and version limits.
pub fn parse_import_payload(json: &str) -> ApiResult<ManagedServiceBundle> {
    if json.len() > IMPORT_PAYLOAD_LIMIT {
        return Err(ApiError::validation(
            "The import payload is larger than 1 MB.",
        ));
    }
    let bundle: ManagedServiceBundle = serde_json::from_str(json).map_err(|error| {
        ApiError::validation(format!("This is not a LocalDock export: {error}"))
    })?;
    if bundle.version != 1 {
        return Err(ApiError::validation(format!(
            "Unsupported export version {}. This build understands version 1.",
            bundle.version
        )));
    }
    Ok(bundle)
}

/// Exponential backoff for automatic restarts: 1, 2, 4, 8, 16, then 30 seconds.
fn restart_delay_seconds(attempt: u32) -> u64 {
    1u64.checked_shl(attempt.min(5)).unwrap_or(30).min(30)
}

/// Convert a stored definition back into editor input for import and re-linking.
fn input_from_definition(definition: &ManagedServiceDefinition) -> ManagedServiceInput {
    ManagedServiceInput {
        name: definition.name.clone(),
        project_directory: definition.project_directory.clone(),
        executable: definition.executable.clone(),
        arguments: definition.arguments.clone(),
        environment: definition
            .environment
            .iter()
            .map(|variable| EnvVarInput {
                key: variable.key.clone(),
                // Secret values never travel between machines.
                value: if variable.is_secret {
                    None
                } else {
                    variable.value.clone()
                },
                is_secret: variable.is_secret,
            })
            .collect(),
        working_directory: definition.working_directory.clone(),
        expected_port: definition.expected_port,
        health_check_url: definition.health_check_url.clone(),
        startup_dependencies: definition.startup_dependencies.clone(),
        startup_timeout_secs: definition.startup_timeout_secs,
        shutdown_strategy: definition.shutdown_strategy,
        auto_start: definition.auto_start,
        group: definition.group.clone(),
        restart_policy: definition.restart_policy,
        max_restart_attempts: definition.max_restart_attempts,
    }
}

/// Truncate a captured log line at a UTF-8 character boundary. Slicing by byte
/// length panics when the limit lands inside a multi-byte character, and the
/// release profile aborts the whole application on a panic.
fn truncate_log_line(line: String, limit: usize) -> String {
    if line.len() <= limit {
        return line;
    }
    let mut end = limit;
    while end > 0 && !line.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}… [truncated]", &line[..end])
}

fn normalize_directory(value: Option<&str>, label: &str) -> ApiResult<Option<String>> {
    let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    let path = PathBuf::from(value);
    if !path.is_dir() {
        return Err(ApiError::validation(format!(
            "{label} '{}' does not exist or is not a directory.",
            path.display()
        )));
    }
    let canonical = std::fs::canonicalize(&path).map_err(|error| {
        ApiError::validation(format!(
            "{label} '{}' could not be resolved: {error}",
            path.display()
        ))
    })?;
    Ok(Some(canonical.display().to_string()))
}

fn validate_no_shell(executable: &str) -> ApiResult<()> {
    let lower = executable.trim().trim_matches('"').to_ascii_lowercase();
    let name = lower.rsplit(['\\', '/']).next().unwrap_or(&lower);
    let stem = name.strip_suffix(".exe").unwrap_or(name);
    if matches!(
        stem,
        "cmd"
            | "powershell"
            | "powershell_ise"
            | "pwsh"
            | "wscript"
            | "cscript"
            | "mshta"
            | "bash"
            | "wsl"
            | "sh"
    ) {
        return Err(ApiError::new(
            "unsafe_executable",
            "Command interpreters and script hosts cannot be registered as managed services.",
        ));
    }
    Ok(())
}

fn resolve_program(executable: &str) -> ApiResult<PathBuf> {
    let candidate = PathBuf::from(executable);
    if candidate.is_absolute() || executable.contains(['\\', '/']) {
        if !candidate.is_file() {
            return Err(ApiError::validation(format!(
                "Executable '{}' does not exist.",
                candidate.display()
            )));
        }
        return Ok(candidate);
    }
    crate::providers::find_executable(executable).ok_or_else(|| {
        ApiError::validation(format!(
            "Executable '{}' was not found in PATH. Provide an absolute path.",
            executable
        ))
    })
}

async fn run_taskkill(pid: u32, force: bool) -> Result<(), String> {
    let mut command = Command::new("taskkill.exe");
    command.arg("/PID").arg(pid.to_string()).arg("/T");
    if force {
        command.arg("/F");
    }
    command.stdin(std::process::Stdio::null());
    command.stdout(std::process::Stdio::null());
    command.stderr(std::process::Stdio::piped());
    command.kill_on_drop(true);
    #[cfg(windows)]
    {
        command.creation_flags(WINDOWS_CREATE_NO_WINDOW);
    }
    let output = tokio::time::timeout(Duration::from_secs(10), command.output())
        .await
        .map_err(|_| "taskkill timed out".to_string())?
        .map_err(|error| error.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_hosts_are_rejected() {
        assert!(validate_no_shell("C:\\Windows\\System32\\cmd.exe").is_err());
        assert!(validate_no_shell("powershell").is_err());
        assert!(validate_no_shell("C:\\Program Files\\nodejs\\node.exe").is_ok());
    }

    #[test]
    fn long_log_lines_are_truncated_on_char_boundaries() {
        // "é" is two bytes, so a limit that lands mid-character must not panic.
        let line = "é".repeat(LOG_LINE_LIMIT);
        let truncated = truncate_log_line(line, LOG_LINE_LIMIT);
        assert!(truncated.ends_with("… [truncated]"));
        assert!(truncated.len() <= LOG_LINE_LIMIT + "… [truncated]".len());
        assert_eq!(truncate_log_line("short".into(), LOG_LINE_LIMIT), "short");
    }

    fn definition_with_secrets() -> ManagedServiceDefinition {
        ManagedServiceDefinition {
            id: "svc-1".into(),
            name: "api".into(),
            project_directory: None,
            executable: "C:\\tools\\node.exe".into(),
            arguments: vec!["server.js".into()],
            environment: vec![
                EnvVarInfo {
                    key: "API_KEY".into(),
                    is_secret: true,
                    has_value: true,
                    value: None,
                },
                EnvVarInfo {
                    key: "NODE_ENV".into(),
                    is_secret: false,
                    has_value: true,
                    value: Some("production".into()),
                },
            ],
            working_directory: None,
            expected_port: Some(3000),
            health_check_url: None,
            startup_dependencies: vec!["svc-0".into()],
            startup_timeout_secs: 30,
            shutdown_strategy: ShutdownStrategy::WindowClose,
            auto_start: false,
            group: Some("shop".into()),
            restart_policy: RestartPolicy::OnFailure,
            max_restart_attempts: 4,
            created_at: "2026-01-01T00:00:00Z".into(),
            updated_at: "2026-01-01T00:00:00Z".into(),
        }
    }

    #[test]
    fn restart_backoff_grows_then_caps() {
        assert_eq!(restart_delay_seconds(0), 1);
        assert_eq!(restart_delay_seconds(1), 2);
        assert_eq!(restart_delay_seconds(2), 4);
        assert_eq!(restart_delay_seconds(3), 8);
        assert_eq!(restart_delay_seconds(4), 16);
        assert_eq!(restart_delay_seconds(5), 30);
        assert_eq!(restart_delay_seconds(99), 30);
    }

    #[test]
    fn exported_input_never_carries_secret_values() {
        let input = input_from_definition(&definition_with_secrets());
        let secret = input
            .environment
            .iter()
            .find(|variable| variable.is_secret)
            .unwrap();
        assert!(secret.value.is_none());
        assert_eq!(secret.key, "API_KEY");
        let plain = input
            .environment
            .iter()
            .find(|variable| !variable.is_secret)
            .unwrap();
        assert_eq!(plain.value.as_deref(), Some("production"));
        assert_eq!(input.group.as_deref(), Some("shop"));
        assert_eq!(input.restart_policy, RestartPolicy::OnFailure);
        assert_eq!(input.max_restart_attempts, 4);
        assert_eq!(input.startup_dependencies.len(), 1);
        assert_eq!(input.startup_dependencies[0], "svc-0");
    }

    #[test]
    fn directories_are_canonicalized() {
        let dir = tempfile::tempdir().unwrap();
        let result = normalize_directory(
            Some(dir.path().to_string_lossy().as_ref()),
            "Working directory",
        )
        .unwrap()
        .unwrap();
        assert!(!result.is_empty());
        assert!(Path::new(&result).is_dir());
    }

    #[test]
    fn import_payload_enforces_size_and_version() {
        assert!(parse_import_payload("not json").is_err());
        let oversized = "x".repeat(IMPORT_PAYLOAD_LIMIT + 1);
        let error = parse_import_payload(&oversized).unwrap_err();
        assert!(error.message.contains("larger than 1 MB"));
        let future = r#"{"version":2,"exportedAt":"2026-01-01T00:00:00Z","services":[]}"#;
        let error = parse_import_payload(future).unwrap_err();
        assert!(error.message.contains("Unsupported export version 2"));
        let empty = r#"{"version":1,"exportedAt":"2026-01-01T00:00:00Z","services":[]}"#;
        assert!(parse_import_payload(empty).unwrap().services.is_empty());
    }

    #[test]
    fn export_bundle_never_serializes_secret_values() {
        let bundle = ManagedServiceBundle {
            version: 1,
            exported_at: "2026-01-01T00:00:00Z".into(),
            services: vec![definition_with_secrets()],
        };
        let json = serde_json::to_string(&bundle).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        let first = &parsed["services"][0]["environment"][0];
        assert_eq!(first["key"], "API_KEY");
        assert_eq!(first["isSecret"].as_bool(), Some(true));
        assert!(first["value"].is_null());
        assert!(parse_import_payload(&json).is_ok());
    }

    struct TestHost {
        dir: tempfile::TempDir,
        logs: Mutex<Vec<ManagedLogEvent>>,
    }

    impl TestHost {
        fn new() -> Self {
            Self {
                dir: tempfile::tempdir().unwrap(),
                logs: Mutex::new(Vec::new()),
            }
        }
    }

    impl ManagedHost for TestHost {
        fn emit_updated(&self, _services: Vec<ManagedService>) {}

        fn emit_log(&self, event: ManagedLogEvent) {
            if let Ok(mut logs) = self.logs.lock() {
                logs.push(event);
            }
        }

        fn notify(&self, _title: &str, _body: &str) {}

        fn log_dir(&self) -> Option<PathBuf> {
            Some(self.dir.path().join("managed"))
        }
    }

    fn test_manager() -> (Arc<TestHost>, Arc<ManagedManager>) {
        let host = Arc::new(TestHost::new());
        let store = Arc::new(
            Store::open(&host.dir.path().join("test.sqlite3")).expect("store should open"),
        );
        let settings = Arc::new(RwLock::new(Settings::default()));
        let manager = ManagedManager::new(host.clone(), store, settings);
        (host, manager)
    }

    fn find_node() -> Option<PathBuf> {
        let path = std::env::var_os("PATH")?;
        let exe = if cfg!(windows) { "node.exe" } else { "node" };
        std::env::split_paths(&path)
            .map(|dir| dir.join(exe))
            .find(|candidate| candidate.is_file())
    }

    fn fixture_script() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("tests")
            .join("fixtures")
            .join("managed_server.cjs")
    }

    fn free_port() -> u16 {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    }

    fn fixture_input(node: &Path, port: u16) -> ManagedServiceInput {
        ManagedServiceInput {
            name: "fixture".into(),
            project_directory: None,
            executable: node.to_string_lossy().to_string(),
            arguments: vec![fixture_script().to_string_lossy().to_string()],
            environment: vec![EnvVarInput {
                key: "PORT".into(),
                value: Some(port.to_string()),
                is_secret: false,
            }],
            working_directory: None,
            expected_port: Some(port),
            health_check_url: Some(format!("http://127.0.0.1:{port}/api/health")),
            startup_dependencies: vec![],
            startup_timeout_secs: 20,
            shutdown_strategy: ShutdownStrategy::Taskkill,
            auto_start: false,
            group: None,
            restart_policy: RestartPolicy::Never,
            max_restart_attempts: 0,
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn managed_service_starts_serves_health_and_persists_logs() {
        let Some(node) = find_node() else {
            eprintln!("skipping: node is not on PATH");
            return;
        };
        assert!(fixture_script().is_file(), "managed fixture is missing");
        let (host, manager) = test_manager();
        let port = free_port();
        let created = manager
            .create(fixture_input(&node, port))
            .expect("service should be created");
        let id = created.definition.id.clone();

        let started = manager.start(&id).await.expect("service should start");
        assert_eq!(started.runtime.state, ManagedState::Running);
        assert_eq!(started.runtime.health.status, HealthStatus::Healthy);

        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let exported = manager.export_logs(&id, 200).expect("logs should export");
            if exported.contains("managed fixture listening") {
                break;
            }
            if Instant::now() >= deadline {
                panic!("fixture never logged: {exported}");
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        let captured = host
            .logs
            .lock()
            .unwrap()
            .iter()
            .any(|event| event.entry.text.contains("managed fixture"));
        assert!(captured);

        let stopped = manager.stop(&id, true, true).await.expect("force stop");
        assert_eq!(stopped.runtime.state, ManagedState::Stopped);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn failing_service_restarts_until_the_budget_is_spent() {
        let Some(node) = find_node() else {
            eprintln!("skipping: node is not on PATH");
            return;
        };
        let (_host, manager) = test_manager();
        let mut input = fixture_input(&node, 0);
        input.name = "crashy".into();
        input.arguments = vec!["-e".into(), "process.exit(3)".into()];
        input.environment = vec![];
        input.expected_port = None;
        input.health_check_url = None;
        input.startup_timeout_secs = 5;
        input.shutdown_strategy = ShutdownStrategy::None;
        input.restart_policy = RestartPolicy::OnFailure;
        input.max_restart_attempts = 1;
        let created = manager.create(input).expect("service should be created");
        let id = created.definition.id.clone();
        let _ = manager.start(&id).await;

        let deadline = Instant::now() + Duration::from_secs(25);
        loop {
            let logs = manager.export_logs(&id, 2000).unwrap_or_default();
            if logs.matches("Started 'crashy'").count() >= 2 {
                break;
            }
            assert!(Instant::now() < deadline, "expected one restart: {logs}");
            tokio::time::sleep(Duration::from_millis(150)).await;
        }
        tokio::time::sleep(Duration::from_millis(2500)).await;
        let logs = manager.export_logs(&id, 2000).unwrap_or_default();
        assert_eq!(logs.matches("Started 'crashy'").count(), 2);
        let runtime = manager.get(&id).unwrap().runtime;
        assert_eq!(runtime.restart_attempts, 1);
        assert_eq!(runtime.state, ManagedState::Failed);
        assert_eq!(runtime.exit_code, Some(3));
    }
}
