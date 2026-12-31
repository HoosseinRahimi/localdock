//! Narrow, audited Win32 surface used by LocalDock.
//!
//! Every function here is called by trusted backend code only. No pointer or
//! access-mask value is accepted from the frontend.

#![cfg(windows)]

use std::ffi::c_void;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::time::Duration;

use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, BOOL, HANDLE, HWND, LPARAM};
use windows_sys::Win32::NetworkManagement::IpHelper::{
    GetExtendedTcpTable, GetExtendedUdpTable, TCP_TABLE_OWNER_PID_LISTENER, UDP_TABLE_OWNER_PID,
};
use windows_sys::Win32::Networking::WinSock::{AF_INET, AF_INET6};
use windows_sys::Win32::System::Console::{
    AttachConsole, FreeConsole, GenerateConsoleCtrlEvent, SetConsoleCtrlHandler,
};
use windows_sys::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, TerminateProcess, WaitForSingleObject,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, WM_CLOSE,
};

use crate::models::{BindScope, IpFamily, Transport};

const ERROR_INSUFFICIENT_BUFFER: u32 = 122;
const MIB_TCP_STATE_LISTEN: u32 = 2;
const SYNCHRONIZE: u32 = 0x0010_0000;
const WAIT_OBJECT_0: u32 = 0;
const CTRL_BREAK_EVENT: u32 = 1;

#[derive(Debug, Clone)]
pub struct RawListener {
    pub pid: u32,
    pub address: IpAddr,
    pub port: u16,
    pub family: IpFamily,
    pub scope: BindScope,
    pub transport: Transport,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Tcp4Row {
    state: u32,
    local_addr: u32,
    local_port: u32,
    remote_addr: u32,
    remote_port: u32,
    pid: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Tcp6Row {
    local_addr: [u8; 16],
    local_scope: u32,
    local_port: u32,
    remote_addr: [u8; 16],
    remote_scope: u32,
    remote_port: u32,
    state: u32,
    pid: u32,
}

/// UDP tables carry no connection state: every row is a bound endpoint.
#[repr(C)]
#[derive(Clone, Copy)]
struct Udp4Row {
    local_addr: u32,
    local_port: u32,
    pid: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Udp6Row {
    local_addr: [u8; 16],
    local_scope: u32,
    local_port: u32,
    pid: u32,
}

fn scope_for(address: IpAddr) -> BindScope {
    if address.is_loopback() {
        BindScope::Loopback
    } else if address.is_unspecified() {
        BindScope::AnyInterface
    } else {
        BindScope::Interface
    }
}

unsafe fn tcp_table(family: u32, table_class: i32) -> Result<Vec<u8>, u32> {
    let mut size: u32 = 0;
    let mut result =
        GetExtendedTcpTable(std::ptr::null_mut(), &mut size, 0, family, table_class, 0);
    if result != ERROR_INSUFFICIENT_BUFFER && result != 0 {
        return Err(result);
    }
    if size == 0 {
        return Ok(Vec::new());
    }
    // A listener table can change between the size query and the read. Retry a
    // few times on ERROR_INSUFFICIENT_BUFFER rather than returning partial data.
    for _ in 0..3 {
        let mut buffer = vec![0u8; size as usize];
        result = GetExtendedTcpTable(
            buffer.as_mut_ptr() as *mut c_void,
            &mut size,
            0,
            family,
            table_class,
            0,
        );
        if result == 0 {
            buffer.truncate(size as usize);
            return Ok(buffer);
        }
        if result != ERROR_INSUFFICIENT_BUFFER {
            return Err(result);
        }
    }
    Err(result)
}

unsafe fn udp_table(family: u32, table_class: i32) -> Result<Vec<u8>, u32> {
    let mut size: u32 = 0;
    let mut result =
        GetExtendedUdpTable(std::ptr::null_mut(), &mut size, 0, family, table_class, 0);
    if result != ERROR_INSUFFICIENT_BUFFER && result != 0 {
        return Err(result);
    }
    if size == 0 {
        return Ok(Vec::new());
    }
    for _ in 0..3 {
        let mut buffer = vec![0u8; size as usize];
        result = GetExtendedUdpTable(
            buffer.as_mut_ptr() as *mut c_void,
            &mut size,
            0,
            family,
            table_class,
            0,
        );
        if result == 0 {
            buffer.truncate(size as usize);
            return Ok(buffer);
        }
        if result != ERROR_INSUFFICIENT_BUFFER {
            return Err(result);
        }
    }
    Err(result)
}

/// Every listening endpoint LocalDock can attribute: TCP first (authoritative),
/// then UDP. A UDP failure degrades to TCP-only discovery instead of hiding it.
pub fn enumerate_listeners() -> Result<Vec<RawListener>, String> {
    let mut listeners = enumerate_tcp_listeners()?;
    match enumerate_udp_listeners() {
        Ok(mut udp) => listeners.append(&mut udp),
        Err(error) => {
            tracing::debug!(%error, "UDP endpoint enumeration failed; continuing with TCP only");
        }
    }
    Ok(listeners)
}

/// Enumerate TCP LISTEN sockets using the Windows IP Helper API. This is the
/// authoritative source: there is no port scan.
pub fn enumerate_tcp_listeners() -> Result<Vec<RawListener>, String> {
    let mut listeners = Vec::new();
    let v4 = unsafe { tcp_table(AF_INET as u32, TCP_TABLE_OWNER_PID_LISTENER) }
        .map_err(|code| format!("GetExtendedTcpTable(AF_INET) failed with Win32 error {code}"))?;
    if v4.len() >= 4 {
        let count = u32::from_ne_bytes([v4[0], v4[1], v4[2], v4[3]]) as usize;
        let row_size = std::mem::size_of::<Tcp4Row>();
        if count <= 1_000_000 && 4 + count.saturating_mul(row_size) <= v4.len() {
            for index in 0..count {
                let row = unsafe {
                    std::ptr::read_unaligned(v4.as_ptr().add(4 + index * row_size) as *const Tcp4Row)
                };
                if row.state != MIB_TCP_STATE_LISTEN {
                    continue;
                }
                let port = u16::from_be((row.local_port & 0xffff) as u16);
                if port == 0 {
                    continue;
                }
                let address = IpAddr::V4(Ipv4Addr::from(u32::from_be(row.local_addr)));
                listeners.push(RawListener {
                    pid: row.pid,
                    address,
                    port,
                    family: IpFamily::Ipv4,
                    scope: scope_for(address),
                    transport: Transport::Tcp,
                });
            }
        }
    }

    let v6 = unsafe { tcp_table(AF_INET6 as u32, TCP_TABLE_OWNER_PID_LISTENER) }
        .map_err(|code| format!("GetExtendedTcpTable(AF_INET6) failed with Win32 error {code}"))?;
    if v6.len() >= 4 {
        let count = u32::from_ne_bytes([v6[0], v6[1], v6[2], v6[3]]) as usize;
        let row_size = std::mem::size_of::<Tcp6Row>();
        if count <= 1_000_000 && 4 + count.saturating_mul(row_size) <= v6.len() {
            for index in 0..count {
                let row = unsafe {
                    std::ptr::read_unaligned(v6.as_ptr().add(4 + index * row_size) as *const Tcp6Row)
                };
                if row.state != MIB_TCP_STATE_LISTEN {
                    continue;
                }
                let port = u16::from_be((row.local_port & 0xffff) as u16);
                if port == 0 {
                    continue;
                }
                let address = IpAddr::V6(Ipv6Addr::from(row.local_addr));
                listeners.push(RawListener {
                    pid: row.pid,
                    address,
                    port,
                    family: IpFamily::Ipv6,
                    scope: scope_for(address),
                    transport: Transport::Tcp,
                });
            }
        }
    }

    // The tables may contain duplicated bindings (for example dual-stack
    // sockets); de-duplicate exact entries while preserving first-seen order.
    let mut seen = std::collections::HashSet::new();
    listeners.retain(|listener| {
        seen.insert((
            listener.pid,
            listener.port,
            listener.address,
            listener.family == IpFamily::Ipv6,
            listener.transport,
        ))
    });
    Ok(listeners)
}

/// Enumerate bound UDP endpoints. UDP has no connection state, so every row of
/// the owner table is an endpoint; system-owned rows (PID 0) are dropped because
/// they cannot be attributed to an executable.
pub fn enumerate_udp_listeners() -> Result<Vec<RawListener>, String> {
    let mut listeners = Vec::new();
    let v4 = unsafe { udp_table(AF_INET as u32, UDP_TABLE_OWNER_PID) }
        .map_err(|code| format!("GetExtendedUdpTable(AF_INET) failed: {code}"))?;
    if v4.len() >= 4 {
        let count = u32::from_ne_bytes([v4[0], v4[1], v4[2], v4[3]]) as usize;
        let row_size = std::mem::size_of::<Udp4Row>();
        if count <= 1_000_000 && 4 + count.saturating_mul(row_size) <= v4.len() {
            for index in 0..count {
                let row = unsafe {
                    let offset = 4 + index * row_size;
                    let ptr = v4.as_ptr().add(offset) as *const Udp4Row;
                    std::ptr::read_unaligned(ptr)
                };
                let port = u16::from_be((row.local_port & 0xffff) as u16);
                if port == 0 || row.pid == 0 {
                    continue;
                }
                let address = IpAddr::V4(Ipv4Addr::from(u32::from_be(row.local_addr)));
                listeners.push(RawListener {
                    pid: row.pid,
                    address,
                    port,
                    family: IpFamily::Ipv4,
                    scope: scope_for(address),
                    transport: Transport::Udp,
                });
            }
        }
    }

    let v6 = unsafe { udp_table(AF_INET6 as u32, UDP_TABLE_OWNER_PID) }
        .map_err(|code| format!("GetExtendedUdpTable(AF_INET6) failed: {code}"))?;
    if v6.len() >= 4 {
        let count = u32::from_ne_bytes([v6[0], v6[1], v6[2], v6[3]]) as usize;
        let row_size = std::mem::size_of::<Udp6Row>();
        if count <= 1_000_000 && 4 + count.saturating_mul(row_size) <= v6.len() {
            for index in 0..count {
                let row = unsafe {
                    let offset = 4 + index * row_size;
                    let ptr = v6.as_ptr().add(offset) as *const Udp6Row;
                    std::ptr::read_unaligned(ptr)
                };
                let port = u16::from_be((row.local_port & 0xffff) as u16);
                if port == 0 || row.pid == 0 {
                    continue;
                }
                let address = IpAddr::V6(Ipv6Addr::from(row.local_addr));
                listeners.push(RawListener {
                    pid: row.pid,
                    address,
                    port,
                    family: IpFamily::Ipv6,
                    scope: scope_for(address),
                    transport: Transport::Udp,
                });
            }
        }
    }

    let mut seen = std::collections::HashSet::new();
    listeners.retain(|listener| {
        seen.insert((
            listener.pid,
            listener.port,
            listener.address,
            listener.family == IpFamily::Ipv6,
        ))
    });
    Ok(listeners)
}

pub enum AccessHandle {
    Opened(HANDLE),
    Denied(u32),
}

pub fn open_query_handle(pid: u32) -> AccessHandle {
    if pid == 0 {
        return AccessHandle::Denied(87);
    }
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if handle.is_null() {
        AccessHandle::Denied(unsafe { GetLastError() })
    } else {
        AccessHandle::Opened(handle)
    }
}

/// `handle` must be an open process handle with query access; passing a closed
/// or unrelated handle is undefined behaviour.
///
/// # Safety
///
/// The caller must keep the handle alive for the duration of the call.
pub unsafe fn query_image_path_handle(handle: HANDLE) -> Option<String> {
    let mut buffer = vec![0u16; 32_768];
    let mut size = buffer.len() as u32;
    let ok = unsafe { QueryFullProcessImageNameW(handle, 0, buffer.as_mut_ptr(), &mut size) };
    if ok != 0 && size > 0 {
        Some(String::from_utf16_lossy(&buffer[..size as usize]))
    } else {
        None
    }
}

pub fn query_image_path(pid: u32) -> Option<String> {
    match open_query_handle(pid) {
        AccessHandle::Opened(handle) => {
            let path = unsafe { query_image_path_handle(handle) };
            unsafe { CloseHandle(handle) };
            path
        }
        AccessHandle::Denied(_) => None,
    }
}

pub fn process_access(pid: u32) -> crate::models::ProcessAccess {
    match open_query_handle(pid) {
        AccessHandle::Opened(handle) => {
            let path = unsafe { query_image_path_handle(handle) };
            unsafe { CloseHandle(handle) };
            if path.is_some() {
                crate::models::ProcessAccess::Full
            } else {
                crate::models::ProcessAccess::Limited
            }
        }
        AccessHandle::Denied(_) => crate::models::ProcessAccess::Denied,
    }
}

pub fn is_process_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    let handle = unsafe { OpenProcess(SYNCHRONIZE, 0, pid) };
    if handle.is_null() {
        return false;
    }
    let result = unsafe { WaitForSingleObject(handle, 0) };
    unsafe { CloseHandle(handle) };
    result != WAIT_OBJECT_0
}

pub fn wait_for_exit(pid: u32, timeout: Duration) -> bool {
    let handle = unsafe { OpenProcess(SYNCHRONIZE, 0, pid) };
    if handle.is_null() {
        // Cannot observe it; treat an access denial as "not confirmed exited".
        return false;
    }
    let millis = timeout.as_millis().min(u32::MAX as u128) as u32;
    let result = unsafe { WaitForSingleObject(handle, millis) };
    unsafe { CloseHandle(handle) };
    result == WAIT_OBJECT_0
}

struct CloseWindowData {
    pid: u32,
    posted: usize,
}

unsafe extern "system" fn enum_close_window(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let data = &mut *(lparam as *mut CloseWindowData);
    let mut window_pid = 0u32;
    GetWindowThreadProcessId(hwnd, &mut window_pid);
    if window_pid == data.pid
        && IsWindowVisible(hwnd) != 0
        && PostMessageW(hwnd, WM_CLOSE, 0, 0) != 0
    {
        data.posted += 1;
    }
    1
}

/// Asks every visible top-level window owned by `pid` to close. This is the
/// graceful Windows-specific mechanism used for discovered processes.
pub fn request_window_close(pid: u32) -> usize {
    let mut data = CloseWindowData { pid, posted: 0 };
    unsafe {
        EnumWindows(
            Some(enum_close_window),
            &mut data as *mut CloseWindowData as LPARAM,
        );
    }
    data.posted
}

/// Sends CTRL_BREAK to the target process group. Only processes created with
/// CREATE_NEW_PROCESS_GROUP form a group with the group id equal to their PID,
/// so this cannot broadcast a break to an unrelated terminal's children.
pub fn request_console_break(pid: u32) -> bool {
    unsafe {
        FreeConsole();
        if AttachConsole(pid) == 0 {
            return false;
        }
        // Ignore Ctrl+C in LocalDock itself while we are attached.
        SetConsoleCtrlHandler(None, 1);
        let sent = GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, pid) != 0;
        FreeConsole();
        sent
    }
}

pub fn force_terminate(pid: u32) -> Result<(), String> {
    let handle = unsafe { OpenProcess(PROCESS_TERMINATE, 0, pid) };
    if handle.is_null() {
        return Err(format!(
            "Access denied opening PID {pid} for termination (Win32 error {})",
            unsafe { GetLastError() }
        ));
    }
    let ok = unsafe { TerminateProcess(handle, 1) };
    unsafe { CloseHandle(handle) };
    if ok == 0 {
        Err(format!(
            "TerminateProcess failed for PID {pid} (Win32 error {})",
            unsafe { GetLastError() }
        ))
    } else {
        Ok(())
    }
}

/// Terminate a process together with every descendant it started.
///
/// `taskkill /T` is used instead of walking the tree with the Win32 API: a
/// by-hand walk races with children that are spawned while the walk runs, so a
/// newly created grandchild would survive the kill.
pub fn force_terminate_tree(pid: u32) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let output = std::process::Command::new("taskkill.exe")
        .arg("/PID")
        .arg(pid.to_string())
        .arg("/T")
        .arg("/F")
        .creation_flags(0x0800_0000)
        .output()
        .map_err(|error| format!("Unable to run taskkill for PID {pid}: {error}"))?;
    if output.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    Err(if stderr.is_empty() {
        format!("taskkill exited with {} for PID {pid}", output.status)
    } else {
        stderr
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enumerates_listeners_and_never_scans() {
        let listeners = enumerate_tcp_listeners().expect("IP Helper enumeration should work");
        // This test process is a console app and may have no listeners, but the
        // call must succeed. Every returned item is a real listening socket.
        for listener in listeners {
            assert_ne!(listener.port, 0);
            assert!(listener.pid > 0);
            assert_eq!(listener.transport, Transport::Tcp);
        }
    }

    #[test]
    fn udp_endpoints_are_attributed_and_typed() {
        // The UDP table may only contain system-owned rows on a CI runner, so this
        // asserts the parse path is sound rather than a specific endpoint count.
        let listeners = enumerate_udp_listeners().expect("UDP enumeration should work");
        for listener in listeners {
            assert_ne!(listener.port, 0);
            assert!(listener.pid > 0);
            assert_eq!(listener.transport, Transport::Udp);
        }
        assert!(enumerate_listeners().is_ok());
    }

    #[test]
    fn current_process_is_alive() {
        assert!(is_process_alive(std::process::id()));
    }
}
