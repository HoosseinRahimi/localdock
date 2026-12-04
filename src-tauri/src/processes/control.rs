use std::time::Duration;

use crate::error::{ApiError, ApiResult};
use crate::models::{ActionResult, ForceStopRequest, ProcessInfo, StopProcessRequest};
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
    crate::winapi::force_terminate(process.pid).map_err(|error| {
        ApiError::new(
            "termination_failed",
            format!("Unable to force-stop '{}': {error}", process.name),
        )
    })?;
    let exited = crate::winapi::wait_for_exit(process.pid, Duration::from_millis(2500));
    if exited {
        tracing::warn!(pid = process.pid, name = %process.name, "process force-stopped after explicit user confirmation");
        Ok(ActionResult {
            ok: true,
            message: format!("'{}' (PID {}) was terminated.", process.name, process.pid),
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
            confirm: false,
        };
        assert_eq!(
            force_stop(&universe, &request).unwrap_err().code,
            "confirmation_required"
        );
    }
}
