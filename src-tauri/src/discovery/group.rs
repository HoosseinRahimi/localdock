use std::collections::{BTreeMap, HashMap, HashSet};

use crate::models::{
    BindScope, ConflictHolder, IpFamily, ListenerEndpoint, PortConflict, ProcessInfo, Transport,
};
use crate::util::stable_hash;
use crate::winapi::RawListener;

#[derive(Debug, Clone)]
pub struct ServiceDraft {
    pub pid: u32,
    pub port: u16,
    pub transport: Transport,
    pub raw: Vec<RawListener>,
    pub listeners: Vec<ListenerEndpoint>,
}

/// Group listeners by owning PID, port and transport. IPv4 + IPv6 rows for the
/// same service become one logical service while keeping every bind endpoint for
/// display; a TCP and a UDP socket on one port stay separate.
pub fn group_windows_listeners(listeners: Vec<RawListener>) -> Vec<ServiceDraft> {
    let mut grouped: BTreeMap<(u32, u16, Transport), Vec<RawListener>> = BTreeMap::new();
    for listener in listeners {
        grouped
            .entry((listener.pid, listener.port, listener.transport))
            .or_default()
            .push(listener);
    }
    let mut drafts = grouped
        .into_iter()
        .map(|((pid, port, transport), raw)| {
            let mut endpoints = raw
                .iter()
                .map(|listener| ListenerEndpoint {
                    address: listener.address.to_string(),
                    port: listener.port,
                    family: listener.family,
                    scope: listener.scope,
                    protocol: listener.transport.as_str().to_string(),
                })
                .collect::<Vec<_>>();
            sort_listeners(&mut endpoints);
            ServiceDraft {
                pid,
                port,
                transport,
                raw,
                listeners: endpoints,
            }
        })
        .collect::<Vec<_>>();
    drafts.sort_by_key(|draft| (draft.port, transport_rank(draft.transport), draft.pid));
    drafts
}

fn transport_rank(transport: Transport) -> u8 {
    match transport {
        Transport::Tcp => 0,
        Transport::Udp => 1,
    }
}

pub fn sort_listeners(listeners: &mut Vec<ListenerEndpoint>) {
    listeners.sort_by(|a, b| {
        (a.port, family_rank(a.family), &a.address).cmp(&(
            b.port,
            family_rank(b.family),
            &b.address,
        ))
    });
    listeners.dedup_by(|a, b| a.address == b.address && a.port == b.port && a.family == b.family);
}

fn family_rank(family: IpFamily) -> u8 {
    match family {
        IpFamily::Ipv4 => 0,
        IpFamily::Ipv6 => 1,
    }
}

pub fn scope_rank(scope: BindScope) -> u8 {
    match scope {
        BindScope::Loopback => 0,
        BindScope::AnyInterface => 1,
        BindScope::Interface => 2,
    }
}

pub fn windows_fingerprint(
    process: Option<&ProcessInfo>,
    pid: u32,
    port: u16,
    transport: Transport,
) -> String {
    let identity = process
        .map(|process| {
            process
                .exe_path
                .as_deref()
                .or(Some(process.name.as_str()))
                .unwrap_or("unknown")
                .to_ascii_lowercase()
        })
        .unwrap_or_else(|| format!("pid-{pid}-unknown"));
    format!(
        "windows:{}",
        stable_hash(&format!("{identity}|{port}|{}", transport.as_str()))
    )
}

pub fn provider_fingerprint(stable_key: &str) -> String {
    format!("provider:{}", stable_hash(stable_key))
}

pub fn windows_service_id(fingerprint: &str, pid: u32, start_time: Option<i64>) -> String {
    format!("{fingerprint}:{pid}:{}", start_time.unwrap_or(0))
}

/// Detect listener conflicts and expected-port conflicts for managed services.
pub fn build_conflicts(
    services: &[crate::models::DiscoveredService],
    expected_ports: &[(String, u16)],
) -> Vec<PortConflict> {
    let mut by_port: BTreeMap<(u16, String), Vec<&crate::models::DiscoveredService>> =
        BTreeMap::new();
    for service in services {
        for listener in &service.listeners {
            by_port
                .entry((listener.port, listener.protocol.clone()))
                .or_default()
                .push(service);
        }
    }
    let mut conflicts = Vec::new();
    for ((port, protocol), holders) in &by_port {
        let distinct: HashSet<&str> = holders.iter().map(|service| service.id.as_str()).collect();
        if distinct.len() > 1 {
            let mut seen = HashSet::new();
            let conflict_holders = holders
                .iter()
                .filter(|service| seen.insert(service.id.clone()))
                .map(|service| ConflictHolder {
                    pid: service.pid,
                    process_name: service.process_name.clone(),
                    service_id: Some(service.id.clone()),
                    provider: service.provider.clone(),
                })
                .collect::<Vec<_>>();
            conflicts.push(PortConflict {
                id: format!("port-{port}-{protocol}"),
                port: *port,
                protocol: protocol.clone(),
                holders: conflict_holders,
                related_managed_service_ids: Vec::new(),
                severity: "error".into(),
                message: format!(
                    "Port {port}/{protocol} has {} independent listeners. Services may be unreachable or unstable.",
                    distinct.len()
                ),
            });
        }
    }
    for (managed_id, port) in expected_ports {
        // Managed services are TCP executables; a UDP socket on the same number
        // is a different endpoint and not a conflict.
        let holders = by_port.get(&(*port, "tcp".to_string()));
        let Some(holders) = holders else {
            continue;
        };
        let conflict = holders
            .iter()
            .any(|service| service.managed_service_id.as_deref() != Some(managed_id.as_str()));
        if !conflict {
            continue;
        }
        let conflict_holders = holders
            .iter()
            .map(|service| ConflictHolder {
                pid: service.pid,
                process_name: service.process_name.clone(),
                service_id: Some(service.id.clone()),
                provider: service.provider.clone(),
            })
            .collect::<Vec<_>>();
        conflicts.push(PortConflict {
            id: format!("managed-{managed_id}-port-{port}"),
            port: *port,
            protocol: "tcp".into(),
            holders: conflict_holders,
            related_managed_service_ids: vec![managed_id.clone()],
            severity: "warning".into(),
            message: format!(
                "A managed service expects port {port}, but another process is already listening there."
            ),
        });
    }
    // Ensure deterministic ordering, error before warning.
    conflicts.sort_by(|a, b| {
        (
            a.port,
            a.protocol.as_str(),
            a.severity != "error",
            &a.related_managed_service_ids,
        )
            .cmp(&(
                b.port,
                b.protocol.as_str(),
                b.severity != "error",
                &b.related_managed_service_ids,
            ))
    });
    conflicts
}

/// Provider services can replace a Windows relay listener that represents the
/// same endpoint. This never hides an unrelated process.
pub fn is_docker_relay(process_name: &str) -> bool {
    let name = process_name.to_ascii_lowercase();
    name.contains("com.docker.backend")
        || name.contains("docker-proxy")
        || name.contains("dockerd")
        || name.contains("vpnkit")
        || name.contains("docker desktop")
}

pub fn is_wsl_relay(process_name: &str) -> bool {
    let name = process_name.to_ascii_lowercase();
    name.contains("wslrelay")
        || name.contains("wslhost")
        || name.contains("wslservice")
        || name.contains("vmmem")
}

pub fn fingerprint_metadata_map(
    metadata: &[crate::models::ServiceMetadata],
) -> HashMap<String, crate::models::ServiceMetadata> {
    metadata
        .iter()
        .cloned()
        .map(|meta| (meta.fingerprint.clone(), meta))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{AccessLevel, DiscoveredService, HealthInfo, ProcessInfo, ServiceKind};

    fn raw(pid: u32, address: &str, port: u16, family: IpFamily) -> RawListener {
        RawListener {
            pid,
            address: address.parse().unwrap(),
            port,
            family,
            scope: BindScope::Loopback,
            transport: Transport::Tcp,
        }
    }

    fn raw_udp(pid: u32, address: &str, port: u16, family: IpFamily) -> RawListener {
        RawListener {
            transport: Transport::Udp,
            ..raw(pid, address, port, family)
        }
    }

    fn service(id: &str, port: u16, pid: u32) -> DiscoveredService {
        DiscoveredService {
            id: id.into(),
            fingerprint: id.into(),
            name: id.into(),
            kind: ServiceKind::UnknownTcp,
            framework: None,
            confidence: 0.3,
            evidence: vec![],
            provider: "windows".into(),
            source_details: Default::default(),
            pid: Some(pid),
            process_name: Some("node.exe".into()),
            process_path: None,
            command_line: None,
            working_dir: None,
            listeners: vec![ListenerEndpoint {
                address: "127.0.0.1".into(),
                port,
                family: IpFamily::Ipv4,
                scope: BindScope::Loopback,
                protocol: "tcp".into(),
            }],
            ports: vec![port],
            primary_port: port,
            url: None,
            protocol: None,
            title: None,
            http_status: None,
            health: HealthInfo::default(),
            history: vec![],
            resources: None,
            start_time: None,
            access: AccessLevel::Full,
            is_critical: false,
            managed_service_id: None,
            favorite: false,
            custom_label: None,
            warnings: vec![],
            first_seen: 0,
            last_seen: 0,
        }
    }

    #[test]
    fn groups_ipv4_and_ipv6_for_same_pid_port() {
        let drafts = group_windows_listeners(vec![
            raw(10, "127.0.0.1", 5173, IpFamily::Ipv4),
            raw(10, "::1", 5173, IpFamily::Ipv6),
            raw(10, "0.0.0.0", 5174, IpFamily::Ipv4),
        ]);
        assert_eq!(drafts.len(), 2);
        assert_eq!(drafts[0].listeners.len(), 2);
        assert_eq!(drafts[0].port, 5173);
    }

    #[test]
    fn keeps_distinct_pids_on_same_port_separate() {
        let drafts = group_windows_listeners(vec![
            raw(1, "127.0.0.1", 3000, IpFamily::Ipv4),
            raw(2, "127.0.0.2", 3000, IpFamily::Ipv4),
        ]);
        assert_eq!(drafts.len(), 2);
    }

    #[test]
    fn keeps_tcp_and_udp_on_one_port_separate() {
        let drafts = group_windows_listeners(vec![
            raw(10, "0.0.0.0", 5353, IpFamily::Ipv4),
            raw_udp(10, "0.0.0.0", 5353, IpFamily::Ipv4),
        ]);
        assert_eq!(drafts.len(), 2);
        assert_eq!(drafts[0].transport, Transport::Tcp);
        assert_eq!(drafts[1].transport, Transport::Udp);
        assert_eq!(drafts[1].listeners[0].protocol, "udp");
    }

    #[test]
    fn tcp_and_udp_on_one_port_are_not_a_conflict() {
        let mut udp = service("b", 3000, 2);
        udp.listeners[0].protocol = "udp".into();
        let conflicts = build_conflicts(&[service("a", 3000, 1), udp], &[]);
        assert!(conflicts.is_empty());
    }

    #[test]
    fn detects_port_conflict() {
        let conflicts = build_conflicts(&[service("a", 3000, 1), service("b", 3000, 2)], &[]);
        assert_eq!(conflicts.len(), 1);
        assert_eq!(conflicts[0].severity, "error");
        assert_eq!(conflicts[0].holders.len(), 2);
    }

    #[test]
    fn managed_expected_port_conflict() {
        let conflicts = build_conflicts(&[service("a", 3000, 1)], &[("managed".into(), 3000)]);
        assert_eq!(conflicts.len(), 1);
        assert_eq!(conflicts[0].related_managed_service_ids, vec!["managed"]);
    }

    #[test]
    fn managed_service_owning_port_is_not_a_conflict() {
        let mut svc = service("a", 3000, 1);
        svc.managed_service_id = Some("managed".into());
        let conflicts = build_conflicts(&[svc], &[("managed".into(), 3000)]);
        assert!(conflicts.is_empty());
    }

    #[test]
    fn relay_detection_is_narrow() {
        assert!(is_docker_relay("com.docker.backend"));
        assert!(!is_docker_relay("node.exe"));
        assert!(is_wsl_relay("wslrelay.exe"));
        assert!(!is_wsl_relay("node.exe"));
    }

    #[test]
    fn fingerprints_are_stable_across_pid_changes() {
        let process = ProcessInfo {
            pid: 1,
            parent_pid: None,
            name: "node.exe".into(),
            exe_path: Some("C:\\nodejs\\node.exe".into()),
            command_line: Some("node server.js".into()),
            working_dir: None,
            status: "running".into(),
            start_time: None,
            cpu_percent: 0.0,
            memory_bytes: 0,
            listening_ports: vec![3000],
            access: crate::models::ProcessAccess::Full,
            is_critical: false,
            managed_service_id: None,
            child_pids: vec![],
        };
        let one = windows_fingerprint(Some(&process), 1, 3000, Transport::Tcp);
        let mut other = process;
        other.pid = 2;
        let tcp = windows_fingerprint(Some(&other), 2, 3000, Transport::Tcp);
        let udp = windows_fingerprint(Some(&other), 2, 3000, Transport::Udp);
        assert_eq!(one, tcp);
        assert_ne!(one, udp);
    }
}
