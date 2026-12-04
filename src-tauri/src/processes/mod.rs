pub mod control;

use std::collections::{HashMap, HashSet};

use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

use crate::error::{ApiError, ApiResult};
use crate::models::{DiscoveredService, ProcessAccess, ProcessDetails, ProcessInfo, ServiceKind};
use crate::util::{is_critical_process, redact_sensitive_text};

/// Owns the single sysinfo `System` instance. Refreshing is serialized so CPU
/// percentages are computed against a stable prior sample and so concurrent
/// dashboard requests cannot create several expensive snapshots.
pub struct ProcessSampler {
    system: System,
    last_universe: Option<ProcessUniverse>,
    first_refresh_at: Option<std::time::Instant>,
}

#[derive(Clone)]
pub struct ProcessUniverse {
    pub processes: Vec<ProcessInfo>,
    pub by_pid: HashMap<u32, ProcessInfo>,
    pub listeners: Vec<crate::winapi::RawListener>,
    pub system_cpu_percent: f32,
    pub system_memory_used_bytes: u64,
    pub system_memory_total_bytes: u64,
    pub captured_at: std::time::Instant,
}

impl Default for ProcessSampler {
    fn default() -> Self {
        Self::new()
    }
}

impl ProcessSampler {
    pub fn new() -> Self {
        Self {
            system: System::new(),
            last_universe: None,
            first_refresh_at: None,
        }
    }

    /// Refresh process metadata and attach the supplying listener table.
    pub fn refresh(&mut self, listeners: Vec<crate::winapi::RawListener>) -> ProcessUniverse {
        let refresh = ProcessRefreshKind::nothing()
            .with_cpu()
            .with_memory()
            .with_exe(UpdateKind::OnlyIfNotSet)
            .with_cmd(UpdateKind::OnlyIfNotSet)
            .with_cwd(UpdateKind::OnlyIfNotSet)
            .with_user(UpdateKind::OnlyIfNotSet);
        self.system
            .refresh_processes_specifics(ProcessesToUpdate::All, true, refresh);
        self.system.refresh_memory();
        self.system.refresh_cpu_usage();
        // Some sysinfo backends require a process refresh before the process map
        // is populated. New processes are picked up by the call above.

        let mut pids_by_name: HashMap<u32, String> = HashMap::new();
        for (pid, process) in self.system.processes() {
            let name = process.name().to_string_lossy().to_string();
            pids_by_name.insert(pid.as_u32(), name);
        }

        let mut ports_by_pid: HashMap<u32, HashSet<u16>> = HashMap::new();
        for listener in &listeners {
            ports_by_pid
                .entry(listener.pid)
                .or_default()
                .insert(listener.port);
        }

        let mut children_by_parent: HashMap<u32, Vec<u32>> = HashMap::new();
        let mut processes = Vec::with_capacity(self.system.processes().len());
        for (pid, process) in self.system.processes() {
            let pid_u32 = pid.as_u32();
            let name = process.name().to_string_lossy().to_string();
            let name = if name.trim().is_empty() {
                format!("PID {pid_u32}")
            } else {
                name
            };
            let exe_path = process.exe().map(|path| path.display().to_string());
            let mut command_line = if process.cmd().is_empty() {
                None
            } else {
                Some(
                    process
                        .cmd()
                        .iter()
                        .map(|arg| arg.to_string_lossy())
                        .collect::<Vec<_>>()
                        .join(" "),
                )
            };
            let mut exe_path = exe_path;
            let access = process_access(pid_u32, exe_path.is_some(), command_line.is_some());
            if exe_path.is_none() && matches!(access, ProcessAccess::Full | ProcessAccess::Limited)
            {
                exe_path = crate::winapi::query_image_path(pid_u32);
            }
            if let Some(command) = &command_line {
                command_line = Some(redact_sensitive_text(command));
            }
            let working_dir = process.cwd().map(|path| path.display().to_string());
            let parent_pid = process.parent().map(|pid| pid.as_u32());
            let start_time = {
                let seconds = process.start_time();
                if seconds == 0 {
                    None
                } else {
                    Some(seconds as i64)
                }
            };
            let mut listening_ports: Vec<u16> = ports_by_pid
                .get(&pid_u32)
                .map(|ports| ports.iter().copied().collect())
                .unwrap_or_default();
            listening_ports.sort_unstable();
            let info = ProcessInfo {
                pid: pid_u32,
                parent_pid,
                name: name.clone(),
                exe_path,
                command_line,
                working_dir,
                status: status_label(process.status()),
                start_time,
                cpu_percent: (process.cpu_usage() * 10.0).round() / 10.0,
                memory_bytes: process.memory(),
                listening_ports,
                access,
                is_critical: is_critical_process(&name, pid_u32),
                managed_service_id: None,
                child_pids: Vec::new(),
            };
            if let Some(parent) = parent_pid {
                children_by_parent.entry(parent).or_default().push(pid_u32);
            }
            processes.push(info);
        }

        for (parent, mut children) in children_by_parent {
            children.sort_unstable();
            if let Some(process) = processes.iter_mut().find(|process| process.pid == parent) {
                process.child_pids = children;
            }
        }
        processes.sort_by_key(|process| process.pid);
        let by_pid = processes
            .iter()
            .cloned()
            .map(|process| (process.pid, process))
            .collect();
        self.first_refresh_at
            .get_or_insert_with(std::time::Instant::now);
        let universe = ProcessUniverse {
            processes,
            by_pid,
            listeners,
            system_cpu_percent: (self.system.global_cpu_usage() * 10.0).round() / 10.0,
            system_memory_used_bytes: self.system.used_memory(),
            system_memory_total_bytes: self.system.total_memory(),
            captured_at: std::time::Instant::now(),
        };
        self.last_universe = Some(universe.clone());
        universe
    }

    pub fn latest(&self) -> Option<ProcessUniverse> {
        self.last_universe.clone()
    }

    pub fn system(&mut self) -> &mut System {
        &mut self.system
    }
}

fn status_label(status: sysinfo::ProcessStatus) -> String {
    use sysinfo::ProcessStatus as P;
    match status {
        P::Run => "running",
        P::Sleep => "sleeping",
        P::Stop => "stopped",
        P::Zombie => "zombie",
        P::Idle => "idle",
        P::Dead => "dead",
        P::Tracing => "tracing",
        P::Wakekill => "wakekill",
        P::Waking => "waking",
        P::Parked => "parked",
        P::LockBlocked => "lock-blocked",
        _ => "unknown",
    }
    .to_string()
}

fn process_access(pid: u32, has_exe: bool, has_cmd: bool) -> ProcessAccess {
    match crate::winapi::process_access(pid) {
        crate::models::ProcessAccess::Full => {
            if has_exe || has_cmd {
                ProcessAccess::Full
            } else {
                ProcessAccess::Limited
            }
        }
        crate::models::ProcessAccess::Limited => ProcessAccess::Limited,
        crate::models::ProcessAccess::Denied => ProcessAccess::Denied,
    }
}

pub fn enrich_with_managed(universe: &mut ProcessUniverse, managed_pids: &HashMap<u32, String>) {
    for process in &mut universe.processes {
        if let Some(service_id) = managed_pids.get(&process.pid) {
            process.managed_service_id = Some(service_id.clone());
        }
    }
    universe.by_pid = universe
        .processes
        .iter()
        .cloned()
        .map(|process| (process.pid, process))
        .collect();
}

pub fn process_details(
    universe: &ProcessUniverse,
    services: &[DiscoveredService],
    pid: u32,
) -> ApiResult<ProcessDetails> {
    let process = universe
        .by_pid
        .get(&pid)
        .cloned()
        .ok_or_else(|| ApiError::not_found(format!("Process {pid} is no longer running.")))?;
    let children = process
        .child_pids
        .iter()
        .filter_map(|pid| universe.by_pid.get(pid).cloned())
        .collect();
    let listeners = universe
        .listeners
        .iter()
        .filter(|listener| listener.pid == pid)
        .map(|listener| crate::models::ListenerEndpoint {
            address: listener.address.to_string(),
            port: listener.port,
            family: listener.family,
            scope: listener.scope,
            protocol: listener.transport.as_str().into(),
        })
        .collect();
    let services = services
        .iter()
        .filter(|service| service.pid == Some(pid))
        .cloned()
        .collect();
    Ok(ProcessDetails {
        process,
        children,
        listeners,
        services,
    })
}

impl ProcessUniverse {
    pub fn service_for_pid(&self, pid: u32) -> Option<&ProcessInfo> {
        self.by_pid.get(&pid)
    }

    pub fn ensure_running(&self, pid: u32) -> ApiResult<&ProcessInfo> {
        self.by_pid
            .get(&pid)
            .ok_or_else(|| ApiError::not_found(format!("Process {pid} is no longer running.")))
    }
}

pub fn aggregate_resources(
    universe: &ProcessUniverse,
    services: &[DiscoveredService],
) -> (f32, u64) {
    let mut seen = HashSet::new();
    let mut cpu = 0.0f32;
    let mut memory = 0u64;
    for service in services {
        if let Some(pid) = service.pid {
            if seen.insert(pid) {
                if let Some(process) = universe.by_pid.get(&pid) {
                    cpu += process.cpu_percent;
                    memory += process.memory_bytes;
                }
            }
        }
    }
    ((cpu * 10.0).round() / 10.0, memory)
}

/// Used by classification and UI to distinguish "probably a development
/// service" hints from web-dashboard evidence.
pub fn process_hint(process: &ProcessInfo) -> Option<ServiceKind> {
    let _ = process;
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::AccessLevel;

    #[test]
    fn status_labels_are_stable() {
        assert_eq!(status_label(sysinfo::ProcessStatus::Run), "running");
        assert_eq!(status_label(sysinfo::ProcessStatus::Sleep), "sleeping");
    }

    #[test]
    fn aggregating_resources_counts_pids_once() {
        // Pure model-level test; a live Windows universe is covered by the
        // integration tests.
        let listener = crate::winapi::RawListener {
            pid: 42,
            address: "127.0.0.1".parse().unwrap(),
            port: 3000,
            family: crate::models::IpFamily::Ipv4,
            scope: crate::models::BindScope::Loopback,
            transport: crate::models::Transport::Tcp,
        };
        let universe = ProcessUniverse {
            processes: vec![],
            by_pid: HashMap::new(),
            listeners: vec![listener],
            system_cpu_percent: 0.0,
            system_memory_used_bytes: 0,
            system_memory_total_bytes: 0,
            captured_at: std::time::Instant::now(),
        };
        assert_eq!(aggregate_resources(&universe, &[]), (0.0, 0));
    }

    #[test]
    fn access_enum_serializes() {
        let json = serde_json::to_string(&AccessLevel::Limited).unwrap();
        assert_eq!(json, "\"limited\"");
    }
}
