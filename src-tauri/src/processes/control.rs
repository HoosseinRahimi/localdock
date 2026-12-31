use std::collections::{HashMap, HashSet};
use std::time::Duration;

use crate::error::{ApiError, ApiResult};
use crate::models::{
    ActionResult, ForceStopRequest, ProcessAccess, ProcessInfo, StopProcessRequest,
};
use crate::processes::ProcessUniverse;

fn validate_target<'a>(
    universe: &'a ProcessUniverse,
    pid: u32,
    expected_name: &str,
    expected_start_time: Option<i64>,
) -> ApiResult<&'a ProcessInfo> {
    let process = universe.ensure_running(pid)?;
    if process.is_critical {
        return Err(ApiError::unsafe_operation(format!(
            "'{}' (PID {pid}) is a protected Windows process and cannot be managed by LocalDock.",
            process.name
        )));
    }
    if process.access == crate::models::ProcessAccess::Denied {
        return Err(ApiError::permission(format!(
            "Windows denied access to PID {pid} ('{}'). LocalDock does not elevate privileges implicitly.",
            process.name
        )));
    }
    if process.name.eq_ignore_ascii_case(expected_name.trim()) {
        // match
    } else if let Some(expected_start) = expected_start_time {
        if let Some(actual_start) = process.start_time {
            if (actual_start - expected_start).abs() > 5 {
                return Err(ApiError::new(
                    "pid_reused",
                    "The PID now refers to a different process. Refresh the service list and try again.",
                ));
            }
        }
        // The name mismatch is not conclusive when Windows exposes a renamed
        // image name; with a matching start time we can proceed.
    } else {
        return Err(ApiError::new(
            "process_mismatch",
            "The process name no longer matches the discovered service. Refresh before acting.",
        ));
    }
    if let (Some(expected), Some(actual)) = (expected_start_time, process.start_time) {
        if (expected - actual).abs() > 5 {
            return Err(ApiError::new(
                "pid_reused",
                "The PID now refers to a different process. Refresh the service list and try again.",
            ));
        }
    }
    Ok(process)
}

/// Every process reachable from `root` through its parent link, nearest first.
/// Only processes still present in the snapshot are returned, so a PID that
/// vanished cannot be killed by mistake.
fn collect_descendants(universe: &ProcessUniverse, root: u32) -> Vec<ProcessInfo> {
    let mut children_by_parent: HashMap<u32, Vec<u32>> = HashMap::new();
    for process in &universe.processes {
        if let Some(parent) = process.parent_pid {
            children_by_parent
                .entry(parent)
                .or_default()
                .push(process.pid);
        }
    }
    let mut found = Vec::new();
    let mut seen: HashSet<u32> = HashSet::from([root]);
    let mut queue = vec![root];
    while let Some(current) = queue.pop() {
        let mut children = children_by_parent
            .get(&current)
            .cloned()
            .unwrap_or_default();
        if let Some(recorded) = universe.by_pid.get(&current) {
            for pid in &recorded.child_pids {
                if !children.contains(pid) {
                    children.push(*pid);
                }
            }
        }
        for child in children {
            if !seen.insert(child) {
                continue;
            }
            if let Some(process) = universe.by_pid.get(&child) {
                found.push(process.clone());
                queue.push(child);
            }
        }
    }
    found
}

/// Refuse a tree termination before anything dies: protected Windows processes
/// and processes Windows denies access to must never be caught by a tree kill.
fn validate_tree(universe: &ProcessUniverse, root: u32) -> ApiResult<Vec<ProcessInfo>> {
    let descendants = collect_descendants(universe, root);
    let protected: Vec<&ProcessInfo> = descendants
        .iter()
        .filter(|process| process.is_critical)
        .collect();
    if !protected.is_empty() {
        return Err(ApiError::unsafe_operation(format!(
            "The process tree includes protected Windows process(es) ({}). LocalDock does not terminate them, so nothing was stopped.",
            describe(&protected)
        )));
    }
    let denied: Vec<&ProcessInfo> = descendants
        .iter()
        .filter(|process| process.access == ProcessAccess::Denied)
        .collect();
    if !denied.is_empty() {
        return Err(ApiError::permission(format!(
            "Windows denied access to child process(es) ({}). LocalDock does not elevate privileges implicitly, so nothing was stopped. Stop the parent without the tree option, or use the app that started them.",
            describe(&denied)
        )));
    }
    Ok(descendants)
}

fn describe(processes: &[&ProcessInfo]) -> String {
    let mut names = processes
        .iter()
        .take(3)
        .map(|process| format!("{} (PID {})", process.name, process.pid))
        .collect::<Vec<_>>()
        .join(", ");
    if processes.len() > 3 {
        names.push_str(&format!(", … {} more", processes.len() - 3));
    }
    names
}

pub fn graceful_stop(
    universe: &ProcessUniverse,
    request: &StopProcessRequest,
) -> ApiResult<ActionResult> {
    let process = validate_target(
        universe,
        request.pid,
        &request.expected_name,
        request.expected_start_time,
    )?;
    let windows = crate::winapi::request_window_close(process.pid);
    let console = if windows == 0 {
        crate::winapi::request_console_break(process.pid)
    } else {
        false
    };
    if windows == 0 && !console {
        return Err(ApiError::new(
            "graceful_stop_unsupported",
            format!(
                "'{}' (PID {}) exposes no visible window and has no addressable console process group. A graceful stop is not supported for this process; use Force Stop only after verifying it is safe.",
                process.name, process.pid
            ),
        ));
    }
    let exited = crate::winapi::wait_for_exit(process.pid, Duration::from_millis(2000));
    if exited {
        Ok(ActionResult {
            ok: true,
            message: format!("'{}' exited gracefully.", process.name),
            process_exited: Some(true),
        })
    } else {
        Err(ApiError::new(
            "graceful_stop_timeout",
            format!(
                "A graceful stop request was sent to '{}', but it did not exit within 2 seconds. LocalDock did not force termination.",
                process.name
            ),
        ))
    }
}

pub fn force_stop(
    universe: &ProcessUniverse,
    request: &ForceStopRequest,
) -> ApiResult<ActionResult> {
    if !request.confirm {
        return Err(ApiError::new(
            "confirmation_required",
            "Force Stop requires explicit confirmation in the UI.",
        ));
    }
    let process = validate_target(
        universe,
        request.pid,
        &request.expected_name,
        request.expected_start_time,
    )?;
    let descendants = if request.include_children {
        validate_tree(universe, process.pid)?
    } else {
        Vec::new()
    };
    let termination = if request.include_children {
        crate::winapi::force_terminate_tree(process.pid)
    } else {
        crate::winapi::force_terminate(process.pid)
    };
    termination.map_err(|error| {
        ApiError::new(
            "termination_failed",
            format!("Unable to force-stop '{}': {error}", process.name),
        )
    })?;
    let exited = crate::winapi::wait_for_exit(process.pid, Duration::from_millis(2500));
    if exited {
        tracing::warn!(
            pid = process.pid,
            name = %process.name,
            children = descendants.len(),
            "process force-stopped after explicit user confirmation"
        );
        let message = if descendants.is_empty() {
            format!("'{}' (PID {}) was terminated.", process.name, process.pid)
        } else {
            format!(
                "'{}' (PID {}) and {} child process{} were terminated.",
                process.name,
                process.pid,
                descendants.len(),
                if descendants.len() == 1 { "" } else { "es" }
            )
        };
        Ok(ActionResult {
            ok: true,
            message,
            process_exited: Some(true),
        })
    } else {
        Err(ApiError::new(
            "termination_timeout",
            format!(
                "TerminateProcess was issued for '{}', but Windows has not reported exit yet.",
                process.name
            ),
        ))
    }
}

pub fn open_process_location(universe: &ProcessUniverse, pid: u32) -> ApiResult<ActionResult> {
    let process = universe.ensure_running(pid)?;
    let path = process.exe_path.as_deref().ok_or_else(|| {
        ApiError::permission("The executable path is unavailable for this process.")
    })?;
    let path_buf = std::path::PathBuf::from(path);
    if !path_buf.exists() {
        return Err(ApiError::not_found(
            "The executable path no longer exists on disk.",
        ));
    }
    let mut command = std::process::Command::new("explorer.exe");
    command.arg(format!("/select,{}", path_buf.display()));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    command.spawn().map_err(|error| {
        ApiError::new(
            "explorer_error",
            format!("Unable to open File Explorer: {error}"),
        )
    })?;
    Ok(ActionResult {
        ok: true,
        message: "Opened executable location in File Explorer.".into(),
        process_exited: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{ProcessAccess, ProcessInfo};

    fn process(pid: u32, name: &str, start: Option<i64>) -> ProcessInfo {
        ProcessInfo {
            pid,
            parent_pid: None,
            name: name.into(),
            exe_path: None,
            command_line: None,
            working_dir: None,
            status: "running".into(),
            start_time: start,
            cpu_percent: 0.0,
            memory_bytes: 0,
            listening_ports: vec![],
            access: ProcessAccess::Full,
            is_critical: false,
            managed_service_id: None,
            child_pids: vec![],
        }
    }

    fn child(pid: u32, parent: u32, name: &str) -> ProcessInfo {
        let mut info = process(pid, name, Some(1));
        info.parent_pid = Some(parent);
        info
    }

    fn universe(processes: Vec<ProcessInfo>) -> ProcessUniverse {
        ProcessUniverse {
            by_pid: processes
                .iter()
                .cloned()
                .map(|process| (process.pid, process))
                .collect(),
            processes,
            listeners: vec![],
            system_cpu_percent: 0.0,
            system_memory_used_bytes: 0,
            system_memory_total_bytes: 0,
            captured_at: std::time::Instant::now(),
        }
    }

    #[test]
    fn critical_process_cannot_be_stopped() {
        let mut target = process(100, "lsass.exe", Some(1));
        target.is_critical = true;
        let universe = universe(vec![target]);
        let request = StopProcessRequest {
            pid: 100,
            expected_name: "lsass.exe".into(),
            expected_start_time: Some(1),
        };
        let error = graceful_stop(&universe, &request).unwrap_err();
        assert_eq!(error.code, "unsafe_operation_blocked");
    }

    #[test]
    fn pid_reuse_is_rejected() {
        let universe = universe(vec![process(100, "node.exe", Some(500))]);
        let request = StopProcessRequest {
            pid: 100,
            expected_name: "node.exe".into(),
            expected_start_time: Some(50),
        };
        let error = graceful_stop(&universe, &request).unwrap_err();
        assert_eq!(error.code, "pid_reused");
    }

    #[test]
    fn denied_process_cannot_be_managed() {
        let mut target = process(100, "other.exe", Some(1));
        target.access = ProcessAccess::Denied;
        let universe = universe(vec![target]);
        let request = StopProcessRequest {
            pid: 100,
            expected_name: "other.exe".into(),
            expected_start_time: Some(1),
        };
        assert_eq!(
            graceful_stop(&universe, &request).unwrap_err().code,
            "permission_denied"
        );
    }

    #[test]
    fn wrong_name_without_start_time_is_rejected() {
        let universe = universe(vec![process(100, "node.exe", None)]);
        let request = StopProcessRequest {
            pid: 100,
            expected_name: "python.exe".into(),
            expected_start_time: None,
        };
        assert!(graceful_stop(&universe, &request).is_err());
    }

    #[test]
    fn force_stop_requires_confirmation() {
        let universe = universe(vec![process(100, "node.exe", Some(1))]);
        let request = ForceStopRequest {
            pid: 100,
            expected_name: "node.exe".into(),
            expected_start_time: Some(1),
            include_children: false,
            confirm: false,
        };
        assert_eq!(
            force_stop(&universe, &request).unwrap_err().code,
            "confirmation_required"
        );
    }

    #[test]
    fn tree_walk_collects_every_generation() {
        let universe = universe(vec![
            process(100, "node.exe", Some(1)),
            child(101, 100, "cmd.exe"),
            child(102, 101, "python.exe"),
            child(103, 100, "node.exe"),
            // Unrelated branch: must never be collected.
            process(200, "explorer.exe", Some(1)),
            child(201, 200, "shell.exe"),
        ]);
        let descendants = collect_descendants(&universe, 100);
        let pids: Vec<u32> = descendants.iter().map(|process| process.pid).collect();
        assert_eq!(pids.len(), 3);
        for pid in [101, 102, 103] {
            assert!(pids.contains(&pid), "PID {pid} should be part of the tree");
        }
        assert!(!pids.contains(&200));
        assert!(!pids.contains(&201));
    }

    #[test]
    fn tree_kill_refuses_a_protected_child() {
        let mut protected = child(101, 100, "services.exe");
        protected.is_critical = true;
        let universe = universe(vec![process(100, "node.exe", Some(1)), protected]);
        let error = validate_tree(&universe, 100).unwrap_err();
        assert_eq!(error.code, "unsafe_operation_blocked");
        assert!(error.message.contains("services.exe"));
    }

    #[test]
    fn tree_kill_refuses_a_child_windows_denies() {
        let mut denied = child(101, 100, "other.exe");
        denied.access = ProcessAccess::Denied;
        let universe = universe(vec![process(100, "node.exe", Some(1)), denied]);
        let error = validate_tree(&universe, 100).unwrap_err();
        assert_eq!(error.code, "permission_denied");
    }

    #[test]
    fn leaf_process_has_an_empty_tree() {
        let universe = universe(vec![
            process(100, "node.exe", Some(1)),
            child(101, 100, "cmd.exe"),
        ]);
        assert!(collect_descendants(&universe, 101).is_empty());
    }
}
