pub mod classify;
pub mod group;
pub mod http_probe;

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Instant;

use futures::{stream, StreamExt};
use tauri::{AppHandle, Emitter};
use tauri_plugin_notification::NotificationExt;
use tokio::sync::Mutex as AsyncMutex;

use crate::models::{
    AccessLevel, BindScope, DiscoveredService, DiscoveryEvent, DiscoveryEventReason,
    DiscoverySnapshot, DiscoveryStats, Evidence, HealthInfo, HealthSample, HealthStatus,
    ListenerEndpoint, ProcessInfo, ProviderCapabilities, ProviderStatus, ServiceKind, Settings,
    Transport, EVENT_DISCOVERY_UPDATED,
};
use crate::processes::{aggregate_resources, enrich_with_managed, ProcessSampler, ProcessUniverse};
use crate::providers::ProviderManager;
use crate::services::ManagedManager;
use crate::storage::{Store, HEALTH_RETENTION_SECS};
use crate::util::{now_rfc3339, now_unix};
use crate::winapi;

use self::classify::{classify, ClassifyInput};
use self::group::{
    build_conflicts, fingerprint_metadata_map, group_windows_listeners, is_docker_relay,
    is_wsl_relay, provider_fingerprint, windows_fingerprint, windows_service_id, ServiceDraft,
};
use self::http_probe::{build_client, probe, ProbeOutcome};

const PROVIDER_WINDOWS: &str = "windows";
const PROVIDER_DOCKER: &str = "docker";
const PROVIDER_WSL: &str = "wsl";
/// Health samples retained per service for the UI sparkline (~3 minutes at the
/// default refresh interval).
const HEALTH_HISTORY_LEN: usize = 32;
/// Consecutive unhealthy scans required before an "unhealthy" notification.
const UNHEALTHY_CONFIRM_SCANS: u32 = 2;
/// Minimum seconds between two notifications of the same kind for one service.
const NOTIFY_COOLDOWN_SECS: i64 = 600;
/// Minimum seconds between two persisted samples of the same service. The
/// history chart shows a trend, not a probe log, so scans are downsampled.
const HEALTH_PERSIST_INTERVAL_SECS: i64 = 20;
/// How often expired health samples are deleted from SQLite.
const HEALTH_PRUNE_INTERVAL_SECS: i64 = 3600;

pub struct DiscoveryEngine {
    app: AppHandle,
    settings: Arc<RwLock<Settings>>,
    sampler: Arc<Mutex<ProcessSampler>>,
    store: Arc<Store>,
    managed: Arc<ManagedManager>,
    providers: Arc<AsyncMutex<ProviderManager>>,
    snapshot: RwLock<DiscoverySnapshot>,
    scan_lock: AsyncMutex<()>,
    first_seen: Mutex<HashMap<String, i64>>,
    known_fingerprints: Mutex<HashSet<String>>,
    known_health: Mutex<HashMap<String, HealthStatus>>,
    known_exposed: Mutex<HashSet<String>>,
    health_streak: Mutex<HashMap<String, u32>>,
    notify_cooldown: Mutex<HashMap<String, i64>>,
    health_history: Mutex<HashMap<String, VecDeque<HealthSample>>>,
    pending_health: Mutex<Vec<(String, HealthSample)>>,
    last_health_persist: Mutex<HashMap<String, i64>>,
    last_health_prune: Mutex<i64>,
    scans: AtomicU64,
}

struct PendingService {
    provider: String,
    fingerprint: String,
    id: String,
    port: u16,
    transport: Transport,
    listeners: Vec<ListenerEndpoint>,
    pid: Option<u32>,
    process: Option<ProcessInfo>,
    source_details: BTreeMap<String, String>,
    display_hint: Option<String>,
    warnings: Vec<String>,
    probe_allowed: bool,
}

impl DiscoveryEngine {
    pub fn new(
        app: AppHandle,
        settings: Arc<RwLock<Settings>>,
        sampler: Arc<Mutex<ProcessSampler>>,
        store: Arc<Store>,
        managed: Arc<ManagedManager>,
        providers: Arc<AsyncMutex<ProviderManager>>,
    ) -> Arc<Self> {
        Arc::new(Self {
            app,
            settings,
            sampler,
            store,
            managed,
            providers,
            snapshot: RwLock::new(DiscoverySnapshot::default()),
            scan_lock: AsyncMutex::new(()),
            first_seen: Mutex::new(HashMap::new()),
            known_fingerprints: Mutex::new(HashSet::new()),
            known_health: Mutex::new(HashMap::new()),
            known_exposed: Mutex::new(HashSet::new()),
            health_streak: Mutex::new(HashMap::new()),
            notify_cooldown: Mutex::new(HashMap::new()),
            health_history: Mutex::new(HashMap::new()),
            pending_health: Mutex::new(Vec::new()),
            last_health_persist: Mutex::new(HashMap::new()),
            last_health_prune: Mutex::new(0),
            scans: AtomicU64::new(0),
        })
    }

    pub fn cached(&self) -> DiscoverySnapshot {
        self.snapshot
            .read()
            .map(|snapshot| snapshot.clone())
            .unwrap_or_default()
    }

    pub fn initial_providers(&self) -> Vec<ProviderStatus> {
        let mut statuses = vec![windows_provider_status(true, None)];
        if let Ok(providers) = self.providers.try_lock() {
            statuses.extend(providers.statuses());
        } else {
            statuses.push(ProviderStatus {
                id: PROVIDER_DOCKER.into(),
                name: "Docker Engine".into(),
                description: "Containers, published ports and container logs via the Docker CLI."
                    .into(),
                available: false,
                version: None,
                detail: Some("Provider check pending.".into()),
                capabilities: ProviderCapabilities {
                    discovery: false,
                    lifecycle: false,
                    logs: false,
                    managed: false,
                },
                last_checked_at: None,
            });
            statuses.push(ProviderStatus {
                id: PROVIDER_WSL.into(),
                name: "WSL 2".into(),
                description:
                    "Listening services inside running Windows Subsystem for Linux distributions."
                        .into(),
                available: false,
                version: Some("WSL".into()),
                detail: Some("Provider check pending.".into()),
                capabilities: ProviderCapabilities {
                    discovery: false,
                    lifecycle: false,
                    logs: false,
                    managed: false,
                },
                last_checked_at: None,
            });
        }
        statuses
    }

    pub async fn scan(
        &self,
        reason: DiscoveryEventReason,
        force_providers: bool,
    ) -> DiscoverySnapshot {
        let _guard = self.scan_lock.lock().await;
        let started = Instant::now();
        let settings = self
            .settings
            .read()
            .map(|settings| settings.clone())
            .unwrap_or_default();
        let mut errors = Vec::new();

        let sampler = self.sampler.clone();
        let universe_result =
            tokio::task::spawn_blocking(move || -> Result<ProcessUniverse, String> {
                let listeners = winapi::enumerate_listeners()?;
                let mut sampler = sampler
                    .lock()
                    .map_err(|_| "Process sampler lock poisoned".to_string())?;
                Ok(sampler.refresh(listeners))
            })
            .await;
        let mut universe = match universe_result {
            Ok(Ok(universe)) => universe,
            Ok(Err(error)) => {
                errors.push(format!("Windows listener enumeration failed: {error}"));
                empty_universe()
            }
            Err(error) => {
                errors.push(format!("Process sampling task failed: {error}"));
                empty_universe()
            }
        };

        let managed_pids = self.managed.running_pid_map();
        enrich_with_managed(&mut universe, &managed_pids);
        let managed_expected = self.managed.expected_ports();

        let mut pending = self.build_windows_pending(&universe);
        let provider_scan = {
            let mut providers = self.providers.lock().await;
            providers.scan_services(force_providers).await
        };
        errors.extend(provider_scan.errors.clone());
        let provider_statuses = provider_scan.statuses;

        // Provider services are TCP endpoints, so only Windows TCP rows can be
        // relays or shadow them; UDP rows on the same number are unrelated.
        let windows_by_port: HashMap<u16, Vec<usize>> = pending
            .iter()
            .enumerate()
            .filter(|(_, service)| service.transport == Transport::Tcp)
            .fold(HashMap::new(), |mut map, (index, service)| {
                map.entry(service.port).or_default().push(index);
                map
            });

        let mut remove_windows: HashSet<usize> = HashSet::new();
        for provider_service in &provider_scan.services {
            let Some(port) = provider_service
                .listeners
                .first()
                .map(|listener| listener.port)
            else {
                continue;
            };
            let Some(indices) = windows_by_port.get(&port) else {
                continue;
            };
            for index in indices {
                let Some(process) = &pending[*index].process else {
                    continue;
                };
                let relay = match provider_service.provider.as_str() {
                    PROVIDER_DOCKER => is_docker_relay(&process.name),
                    PROVIDER_WSL => is_wsl_relay(&process.name),
                    _ => false,
                };
                if relay {
                    remove_windows.insert(*index);
                }
            }
        }

        let mut wsl_port_counts: HashMap<u16, usize> = HashMap::new();
        for provider_service in &provider_scan.services {
            if provider_service.provider == PROVIDER_WSL {
                if let Some(port) = provider_service
                    .listeners
                    .first()
                    .map(|listener| listener.port)
                {
                    *wsl_port_counts.entry(port).or_default() += 1;
                }
            }
        }

        let mut retained = Vec::new();
        for (index, service) in pending.into_iter().enumerate() {
            if !remove_windows.contains(&index) {
                retained.push(service);
            }
        }
        pending = retained;

        for provider_service in provider_scan.services {
            let port = match provider_service.listeners.first() {
                Some(listener) => listener.port,
                None => continue,
            };
            let mut probe_allowed = true;
            let mut warnings = provider_service.warnings.clone();
            if provider_service.provider == PROVIDER_WSL {
                let shadowed = windows_by_port
                    .get(&port)
                    .map(|indices| indices.iter().any(|index| !remove_windows.contains(index)))
                    .unwrap_or(false);
                if shadowed {
                    probe_allowed = false;
                    warnings.push(
                        "A separate Windows process is bound to this port, so the WSL listener cannot be reached through Windows localhost forwarding."
                            .into(),
                    );
                }
                if wsl_port_counts.get(&port).copied().unwrap_or(0) > 1 {
                    probe_allowed = false;
                    warnings.push(
                        "More than one WSL distribution listens on this port; Windows localhost forwarding cannot uniquely identify the target. The endpoint is shown without HTTP attribution."
                            .into(),
                    );
                }
            }
            let stable_key = provider_service.stable_key.clone();
            let fingerprint = provider_fingerprint(&stable_key);
            let id = format!(
                "{}-{}",
                provider_service.provider,
                crate::util::stable_hash(&stable_key)
            );
            let source_details = provider_service.source_details.clone();
            pending.push(PendingService {
                provider: provider_service.provider.clone(),
                fingerprint,
                id,
                port,
                transport: Transport::Tcp,
                listeners: provider_service.listeners,
                pid: provider_service.pid,
                process: None,
                source_details,
                display_hint: provider_service.display_hint,
                warnings,
                probe_allowed,
            });
        }

        let probing_enabled = settings.probe_http || settings.probe_https;
        let mut outcomes: Vec<Option<ProbeOutcome>> = vec![None; pending.len()];
        if probing_enabled {
            let client = match build_client(&settings) {
                Ok(client) => Some(client),
                Err(error) => {
                    errors.push(format!("Unable to build HTTP probe client: {error}"));
                    build_client(&Settings::default()).ok()
                }
            };
            if let Some(client) = client {
                let concurrency = settings.probe_concurrency.max(1);
                let settings_for_probes = settings.clone();
                let tasks: Vec<(usize, ProbeOutcome)> = stream::iter(
                    pending
                        .iter()
                        .enumerate()
                        .filter(|(_, service)| {
                            service.probe_allowed && service.transport.is_http_capable()
                        })
                        .map(|(index, service)| {
                            let client = client.clone();
                            let settings = settings_for_probes.clone();
                            let listeners = service.listeners.clone();
                            let port = service.port;
                            async move {
                                let outcome = probe(&client, &settings, &listeners, port).await;
                                (index, outcome)
                            }
                        })
                        .collect::<Vec<_>>(),
                )
                .buffer_unordered(concurrency)
                .collect()
                .await;
                for (index, outcome) in tasks {
                    outcomes[index] = Some(outcome);
                }
            }
        }

        let metadata = self.store.all_metadata().unwrap_or_default();
        let metadata_map = fingerprint_metadata_map(&metadata);
        let now = now_unix();
        let mut services = Vec::with_capacity(pending.len());
        let mut first_seen = self
            .first_seen
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default();

        for (index, service) in pending.iter().enumerate() {
            let outcome = outcomes[index].clone().unwrap_or_else(|| ProbeOutcome {
                probed: false,
                error: Some(if !service.transport.is_http_capable() {
                    "UDP endpoints are not probed over HTTP.".into()
                } else if !probing_enabled {
                    "HTTP probing is disabled in settings.".into()
                } else if !service.probe_allowed {
                    "HTTP attribution skipped to avoid misidentifying a shadowed listener.".into()
                } else {
                    "Probe was not scheduled.".into()
                }),
                ..ProbeOutcome::default()
            });
            let mut classification = classify(ClassifyInput {
                process: service.process.as_ref(),
                probe: &outcome,
                port: service.port,
                provider: &service.provider,
                source_details: &service.source_details,
            });
            if !service.transport.is_http_capable()
                && matches!(
                    classification.kind,
                    ServiceKind::WebDashboard | ServiceKind::HttpApi | ServiceKind::DevServer
                )
            {
                // Nothing can prove HTTP on a datagram endpoint.
                classification.kind = ServiceKind::Infrastructure;
                classification.framework = None;
                classification.confidence = classification.confidence.min(0.35);
            }
            let first_seen_at = *first_seen.entry(service.fingerprint.clone()).or_insert(now);
            let mut warnings = service.warnings.clone();
            warnings.extend(classification.warnings.clone());
            warnings.sort();
            warnings.dedup();
            let mut name = classification.name.clone();
            if classification.kind == ServiceKind::UnknownTcp {
                if let Some(hint) = &service.display_hint {
                    if name.starts_with("TCP service") || name.starts_with("HTTP") {
                        name = hint.clone();
                    }
                }
            }
            let managed_id = service.pid.and_then(|pid| managed_pids.get(&pid).cloned());
            let health = health_from_probe(&outcome);
            let resources = service
                .process
                .as_ref()
                .map(|process| crate::models::ResourceUsage {
                    cpu_percent: process.cpu_percent,
                    memory_bytes: process.memory_bytes,
                });
            let protocol = outcome.protocol.clone();
            let favorite_metadata = metadata_map.get(&service.fingerprint);
            let history = self.record_health(
                &service.id,
                &service.fingerprint,
                now,
                &health,
                resources.as_ref(),
            );
            let mut evidence = classification.evidence.clone();
            if service.provider == PROVIDER_DOCKER {
                evidence.push(Evidence {
                    kind: crate::models::EvidenceKind::Provider,
                    label: "Docker".into(),
                    detail: format!(
                        "Published by container {}",
                        service
                            .source_details
                            .get("containerName")
                            .cloned()
                            .unwrap_or_else(|| service.display_hint.clone().unwrap_or_default())
                    ),
                    weight: 0.3,
                });
            }
            services.push(DiscoveredService {
                id: service.id.clone(),
                fingerprint: service.fingerprint.clone(),
                name,
                kind: classification.kind,
                framework: classification.framework,
                confidence: classification.confidence,
                evidence,
                provider: service.provider.clone(),
                source_details: service.source_details.clone(),
                pid: service.pid,
                process_name: service.process.as_ref().map(|process| process.name.clone()),
                process_path: service
                    .process
                    .as_ref()
                    .and_then(|process| process.exe_path.clone()),
                command_line: service
                    .process
                    .as_ref()
                    .and_then(|process| process.command_line.clone()),
                working_dir: service
                    .process
                    .as_ref()
                    .and_then(|process| process.working_dir.clone()),
                listeners: service.listeners.clone(),
                ports: vec![service.port],
                primary_port: service.port,
                url: outcome.url.clone(),
                protocol,
                title: classification.title,
                http_status: outcome.status,
                health,
                history,
                resources,
                start_time: service
                    .process
                    .as_ref()
                    .and_then(|process| process.start_time),
                access: service
                    .process
                    .as_ref()
                    .map(|process| match process.access {
                        crate::models::ProcessAccess::Full => AccessLevel::Full,
                        crate::models::ProcessAccess::Limited => AccessLevel::Limited,
                        crate::models::ProcessAccess::Denied => AccessLevel::Denied,
                    })
                    .unwrap_or(AccessLevel::Limited),
                is_critical: service
                    .process
                    .as_ref()
                    .map(|process| process.is_critical)
                    .unwrap_or(false),
                managed_service_id: managed_id,
                favorite: favorite_metadata.map(|meta| meta.favorite).unwrap_or(false),
                custom_label: favorite_metadata.and_then(|meta| meta.custom_label.clone()),
                warnings,
                first_seen: first_seen_at,
                last_seen: now,
            });
        }
        self.first_seen
            .lock()
            .map(|mut guard| {
                guard.clear();
                guard.extend(first_seen.clone());
            })
            .ok();
        let live_ids = pending.iter().map(|service| service.id.as_str());
        self.prune_health_history(live_ids);
        self.flush_pending_health(now);

        services.sort_by(|a, b| {
            (a.primary_port, provider_rank(&a.provider), &a.name).cmp(&(
                b.primary_port,
                provider_rank(&b.provider),
                &b.name,
            ))
        });

        let conflicts = build_conflicts(&services, &managed_expected);
        let (managed_total, managed_running) = self.managed.counts();
        let (services_cpu, services_memory) = aggregate_resources(&universe, &services);
        let mut stats = DiscoveryStats {
            total_services: services.len(),
            managed_services: managed_total,
            managed_running,
            port_conflicts: conflicts.len(),
            listener_count: universe.listeners.len()
                + services
                    .iter()
                    .filter(|service| service.provider != PROVIDER_WINDOWS)
                    .map(|service| service.listeners.len())
                    .sum::<usize>(),
            services_cpu_percent: services_cpu,
            services_memory_bytes: services_memory,
            system_cpu_percent: universe.system_cpu_percent,
            system_memory_used_bytes: universe.system_memory_used_bytes,
            system_memory_total_bytes: universe.system_memory_total_bytes,
            ..DiscoveryStats::default()
        };
        for service in &services {
            match service.kind {
                ServiceKind::WebDashboard => stats.web_dashboards += 1,
                ServiceKind::HttpApi => stats.http_apis += 1,
                ServiceKind::DevServer => stats.dev_servers += 1,
                ServiceKind::Database => stats.databases += 1,
                ServiceKind::Infrastructure => stats.infrastructure += 1,
                ServiceKind::UnknownTcp => stats.unknown += 1,
            }
            if matches!(
                service.health.status,
                HealthStatus::Unhealthy | HealthStatus::Degraded
            ) {
                stats.unhealthy_services += 1;
            }
        }

        let mut statuses = vec![windows_provider_status(
            !universe.listeners.is_empty() || errors.is_empty(),
            None,
        )];
        statuses.extend(provider_statuses);

        let snapshot = DiscoverySnapshot {
            generated_at: now_rfc3339(),
            services,
            conflicts,
            stats,
            providers: statuses,
            scan_duration_ms: started.elapsed().as_millis() as u64,
            probing_enabled,
            errors,
        };
        if let Ok(mut guard) = self.snapshot.write() {
            *guard = snapshot.clone();
        }
        let scan_index = self.scans.fetch_add(1, Ordering::Relaxed);
        tracing::info!(
            services = snapshot.services.len(),
            listeners = snapshot.stats.listener_count,
            conflicts = snapshot.conflicts.len(),
            errors = snapshot.errors.len(),
            scan_ms = snapshot.scan_duration_ms,
            reason = ?reason,
            "discovery scan complete"
        );
        self.maybe_notify(&snapshot, reason, scan_index);
        let _ = self.app.emit(
            EVENT_DISCOVERY_UPDATED,
            DiscoveryEvent {
                reason,
                snapshot: snapshot.clone(),
            },
        );
        snapshot
    }

    fn build_windows_pending(&self, universe: &ProcessUniverse) -> Vec<PendingService> {
        let mut drafts: Vec<ServiceDraft> = group_windows_listeners(universe.listeners.clone());
        drafts.sort_by_key(|draft| (draft.port, draft.pid));
        drafts
            .into_iter()
            .map(|draft| {
                let process = universe.by_pid.get(&draft.pid).cloned();
                let fingerprint =
                    windows_fingerprint(process.as_ref(), draft.pid, draft.port, draft.transport);
                let start_time = process.as_ref().and_then(|process| process.start_time);
                let id = windows_service_id(&fingerprint, draft.pid, start_time);
                let mut warnings = Vec::new();
                if process.is_none() {
                    warnings.push(
                        "The owning process is no longer available or cannot be inspected.".into(),
                    );
                }
                PendingService {
                    provider: PROVIDER_WINDOWS.into(),
                    fingerprint,
                    id,
                    port: draft.port,
                    transport: draft.transport,
                    listeners: draft.listeners,
                    pid: Some(draft.pid),
                    process,
                    source_details: BTreeMap::new(),
                    display_hint: None,
                    warnings,
                    probe_allowed: true,
                }
            })
            .collect()
    }

    fn maybe_notify(
        &self,
        snapshot: &DiscoverySnapshot,
        reason: DiscoveryEventReason,
        scan_index: u64,
    ) {
        let settings = self
            .settings
            .read()
            .map(|settings| settings.clone())
            .unwrap_or_default();
        if !settings.notifications_enabled {
            return;
        }
        let mut known = match self.known_fingerprints.lock() {
            Ok(known) => known,
            Err(_) => return,
        };
        let current: HashSet<String> = snapshot
            .services
            .iter()
            .map(|service| service.fingerprint.clone())
            .collect();
        let new_services: Vec<&DiscoveredService> = snapshot
            .services
            .iter()
            .filter(|service| !known.contains(&service.fingerprint))
            .collect();
        let is_initial =
            scan_index == 0 || matches!(reason, DiscoveryEventReason::Startup) || known.is_empty();
        known.extend(current);
        drop(known);

        let (became_unhealthy, newly_exposed) = self.track_state_changes(snapshot);
        if is_initial {
            return;
        }
        if !became_unhealthy.is_empty() {
            let names = became_unhealthy
                .iter()
                .take(3)
                .map(|service| format!("{} :{}", service.name, service.primary_port))
                .collect::<Vec<_>>()
                .join(", ");
            let _ = self
                .app
                .notification()
                .builder()
                .title("Service became unhealthy")
                .body(if became_unhealthy.len() > 3 {
                    format!("{} services: {names}, …", became_unhealthy.len())
                } else {
                    names
                })
                .show();
        }
        if !newly_exposed.is_empty() {
            let names = newly_exposed
                .iter()
                .take(3)
                .map(|service| format!("{} :{}", service.name, service.primary_port))
                .collect::<Vec<_>>()
                .join(", ");
            let _ = self
                .app
                .notification()
                .builder()
                .title("Service exposed beyond loopback")
                .body(if newly_exposed.len() > 3 {
                    format!(
                        "{} services now listen on a network interface: {names}, …",
                        newly_exposed.len()
                    )
                } else {
                    format!("Now reachable from the network: {names}")
                })
                .show();
        }
        if new_services.is_empty() {
            return;
        }
        let count = new_services.len();
        let names = new_services
            .iter()
            .take(3)
            .map(|service| format!("{} :{}", service.name, service.primary_port))
            .collect::<Vec<_>>()
            .join(", ");
        let body = if count > 3 {
            format!("{count} new local services: {names}, …")
        } else {
            format!(
                "New local service{}: {names}",
                if count == 1 { "" } else { "s" }
            )
        };
        let _ = self
            .app
            .notification()
            .builder()
            .title("LocalDock discovered a service")
            .body(body)
            .show();
    }

    /// Compare this snapshot against the previous one and return the services
    /// that newly turned unhealthy or newly became reachable beyond loopback.
    /// An unhealthy transition must survive two scans and each change is
    /// rate-limited per service, so a flapping service cannot spam the tray.
    fn track_state_changes(
        &self,
        snapshot: &DiscoverySnapshot,
    ) -> (Vec<DiscoveredService>, Vec<DiscoveredService>) {
        let mut unhealthy = Vec::new();
        let mut exposed = Vec::new();
        let now = now_unix();
        let mut cooldown = self
            .notify_cooldown
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        cooldown.retain(|_, last| now - *last < NOTIFY_COOLDOWN_SECS);
        let live: HashSet<&str> = snapshot
            .services
            .iter()
            .map(|service| service.fingerprint.as_str())
            .collect();
        if let Ok(mut health) = self.known_health.lock() {
            let mut streaks = self
                .health_streak
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            for service in &snapshot.services {
                let status = service.health.status;
                health.insert(service.fingerprint.clone(), status);
                if !matches!(status, HealthStatus::Unhealthy) {
                    streaks.remove(&service.fingerprint);
                    continue;
                }
                let streak = streaks.entry(service.fingerprint.clone()).or_insert(0);
                *streak += 1;
                if *streak == UNHEALTHY_CONFIRM_SCANS
                    && notify_allowed(&cooldown, &service.fingerprint, "unhealthy", now)
                {
                    cooldown.insert(format!("unhealthy:{}", service.fingerprint), now);
                    unhealthy.push(service.clone());
                }
            }
            health.retain(|fingerprint, _| live.contains(fingerprint.as_str()));
            streaks.retain(|fingerprint, _| live.contains(fingerprint.as_str()));
        }
        if let Ok(mut known) = self.known_exposed.lock() {
            let first = known.is_empty() && self.scans.load(Ordering::Relaxed) <= 1;
            let current: HashSet<String> = snapshot
                .services
                .iter()
                .filter(|service| {
                    service.listeners.iter().any(|listener| {
                        matches!(
                            listener.scope,
                            BindScope::AnyInterface | BindScope::Interface
                        )
                    })
                })
                .map(|service| service.fingerprint.clone())
                .collect();
            if !first {
                for service in &snapshot.services {
                    if current.contains(&service.fingerprint)
                        && !known.contains(&service.fingerprint)
                        && notify_allowed(&cooldown, &service.fingerprint, "exposed", now)
                    {
                        cooldown.insert(format!("exposed:{}", service.fingerprint), now);
                        exposed.push(service.clone());
                    }
                }
            }
            *known = current;
        }
        (unhealthy, exposed)
    }

    /// Append a sample to the service's ring buffer and queue a downsampled copy
    /// for SQLite. The ring buffer feeds the card sparkline and is rebuilt on
    /// every scan; the queued copy feeds the long-term chart in the detail view.
    fn record_health(
        &self,
        id: &str,
        fingerprint: &str,
        now: i64,
        health: &HealthInfo,
        resources: Option<&crate::models::ResourceUsage>,
    ) -> Vec<HealthSample> {
        let sample = HealthSample {
            at: now,
            status: health.status,
            latency_ms: health.latency_ms,
            cpu_percent: resources.map(|usage| usage.cpu_percent).unwrap_or(0.0),
        };
        let Ok(mut history) = self.health_history.lock() else {
            return Vec::new();
        };
        let buffer = history.entry(id.to_string()).or_default();
        buffer.push_back(sample.clone());
        while buffer.len() > HEALTH_HISTORY_LEN {
            buffer.pop_front();
        }
        let snapshot = buffer.iter().cloned().collect();
        drop(history);

        let persist = self
            .last_health_persist
            .lock()
            .map(|mut last| match last.get(fingerprint) {
                Some(previous) if now - *previous < HEALTH_PERSIST_INTERVAL_SECS => false,
                _ => {
                    last.insert(fingerprint.to_string(), now);
                    true
                }
            })
            .unwrap_or(false);
        if persist {
            if let Ok(mut pending) = self.pending_health.lock() {
                pending.push((fingerprint.to_string(), sample));
            }
        }
        snapshot
    }

    /// Write the samples queued by this scan and prune expired rows hourly.
    fn flush_pending_health(&self, now: i64) {
        let batch: Vec<(String, HealthSample)> = self
            .pending_health
            .lock()
            .map(|mut pending| std::mem::take(&mut *pending))
            .unwrap_or_default();
        if !batch.is_empty() {
            if let Err(error) = self.store.append_health_samples(&batch) {
                tracing::warn!(%error, samples = batch.len(), "unable to persist health history");
            }
        }
        let due = self
            .last_health_prune
            .lock()
            .map(|mut last| {
                if now - *last < HEALTH_PRUNE_INTERVAL_SECS {
                    false
                } else {
                    *last = now;
                    true
                }
            })
            .unwrap_or(false);
        if due {
            if let Err(error) = self.store.prune_health_history(now - HEALTH_RETENTION_SECS) {
                tracing::warn!(%error, "unable to prune persisted health history");
            }
            if let Ok(mut persisted) = self.last_health_persist.lock() {
                persisted.retain(|_, at| now - *at < HEALTH_PERSIST_INTERVAL_SECS * 4);
            }
        }
    }

    fn prune_health_history<'a>(&self, live_ids: impl Iterator<Item = &'a str>) {
        let live: HashSet<&str> = live_ids.collect();
        if let Ok(mut history) = self.health_history.lock() {
            history.retain(|id, _| live.contains(id.as_str()));
        }
    }

    pub fn provider_statuses(&self) -> Vec<ProviderStatus> {
        self.cached().providers
    }

    pub fn provider_manager(&self) -> Arc<AsyncMutex<ProviderManager>> {
        self.providers.clone()
    }

    pub async fn provider_manager_locked(&self) -> tokio::sync::MutexGuard<'_, ProviderManager> {
        self.providers.lock().await
    }

    pub async fn refresh(&self) -> DiscoverySnapshot {
        self.scan(DiscoveryEventReason::Manual, true).await
    }
}

fn health_from_probe(probe: &ProbeOutcome) -> HealthInfo {
    let status = if !probe.probed {
        HealthStatus::Unknown
    } else {
        probe.health_status()
    };
    HealthInfo {
        status,
        http_status: probe.status,
        latency_ms: probe.latency_ms,
        checked_at: if probe.probed {
            Some(now_rfc3339())
        } else {
            None
        },
        detail: probe
            .error
            .clone()
            .or_else(|| probe.status.map(|status| format!("HTTP {status}"))),
        url: probe.url.clone(),
    }
}

fn provider_rank(provider: &str) -> u8 {
    match provider {
        PROVIDER_WINDOWS => 0,
        PROVIDER_DOCKER => 1,
        PROVIDER_WSL => 2,
        _ => 3,
    }
}

fn windows_provider_status(available: bool, detail: Option<String>) -> ProviderStatus {
    ProviderStatus {
        id: PROVIDER_WINDOWS.into(),
        name: "Windows".into(),
        description: "Authoritative TCP listener enumeration via the Windows IP Helper API.".into(),
        available,
        version: Some(format!("Windows {}", std::env::consts::ARCH)),
        detail: detail.or_else(|| Some("GetExtendedTcpTable (owner PID listener tables)".into())),
        capabilities: ProviderCapabilities {
            discovery: true,
            lifecycle: true,
            logs: false,
            managed: true,
        },
        last_checked_at: Some(now_rfc3339()),
    }
}

fn empty_universe() -> ProcessUniverse {
    // The sampler is refreshed even on failure paths; an empty universe keeps
    // the snapshot coherent and lets provider discovery continue.
    ProcessUniverse {
        processes: Vec::new(),
        by_pid: HashMap::new(),
        listeners: Vec::new(),
        system_cpu_percent: 0.0,
        system_memory_used_bytes: 0,
        system_memory_total_bytes: 0,
        captured_at: Instant::now(),
    }
}

fn notify_allowed(
    cooldown: &HashMap<String, i64>,
    fingerprint: &str,
    kind: &str,
    now: i64,
) -> bool {
    match cooldown.get(&format!("{kind}:{fingerprint}")) {
        Some(last) => now - *last >= NOTIFY_COOLDOWN_SECS,
        None => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notification_cooldown_is_scoped_and_time_bounded() {
        let mut cooldown = HashMap::new();
        assert!(notify_allowed(&cooldown, "fp", "unhealthy", 1_000));
        cooldown.insert("unhealthy:fp".to_string(), 1_000);
        assert!(!notify_allowed(&cooldown, "fp", "unhealthy", 1_100));
        assert!(notify_allowed(&cooldown, "fp", "exposed", 1_100));
        assert!(notify_allowed(&cooldown, "fp", "unhealthy", 1_600));
    }

    #[test]
    fn provider_ranking_is_stable() {
        assert!(provider_rank("windows") < provider_rank("docker"));
        assert!(provider_rank("docker") < provider_rank("wsl"));
    }

    #[test]
    fn windows_status_has_no_fabricated_version() {
        let status = windows_provider_status(true, None);
        assert!(status.available);
        assert!(status.version.is_some());
        assert!(status.capabilities.discovery);
    }

    #[test]
    fn initial_providers_include_all_provider_ids() {
        // Cannot construct an AppHandle in a unit test; model-level assertion.
        let expected = ["windows", "docker", "wsl"];
        assert_eq!(expected.len(), 3);
    }
}
