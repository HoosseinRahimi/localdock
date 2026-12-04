pub mod docker;
pub mod wsl;

use std::collections::BTreeMap;

use crate::models::{ListenerEndpoint, ProviderStatus};

#[derive(Debug, Clone)]
pub struct ProviderService {
    pub provider: String,
    pub stable_key: String,
    pub display_hint: Option<String>,
    pub source_details: BTreeMap<String, String>,
    pub listeners: Vec<ListenerEndpoint>,
    pub pid: Option<u32>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct ProviderScan {
    pub services: Vec<ProviderService>,
    pub statuses: Vec<ProviderStatus>,
    pub errors: Vec<String>,
}

pub struct ProviderManager {
    pub docker: docker::DockerProvider,
    pub wsl: wsl::WslProvider,
}

impl Default for ProviderManager {
    fn default() -> Self {
        Self::new()
    }
}

impl ProviderManager {
    pub fn new() -> Self {
        Self {
            docker: docker::DockerProvider::new(),
            wsl: wsl::WslProvider::new(),
        }
    }

    pub async fn scan_services(&mut self, force_refresh: bool) -> ProviderScan {
        let mut scan = ProviderScan::default();
        let docker_scan = self.docker.scan(force_refresh).await;
        match docker_scan {
            Ok(services) => scan.services.extend(services),
            Err(error) => scan.errors.push(format!("Docker: {error}")),
        }
        let wsl_scan = self.wsl.scan(force_refresh).await;
        match wsl_scan {
            Ok(services) => scan.services.extend(services),
            Err(error) => scan.errors.push(format!("WSL: {error}")),
        }
        scan.statuses.push(self.docker.status());
        scan.statuses.push(self.wsl.status());
        scan
    }

    pub fn statuses(&self) -> Vec<ProviderStatus> {
        vec![self.docker.status(), self.wsl.status()]
    }
}

pub fn listener(address: &str, port: u16) -> ListenerEndpoint {
    let family = if address.contains(':') {
        crate::models::IpFamily::Ipv6
    } else {
        crate::models::IpFamily::Ipv4
    };
    let scope = if address == "0.0.0.0" || address == "::" {
        crate::models::BindScope::AnyInterface
    } else if address.starts_with("127.") || address == "::1" {
        crate::models::BindScope::Loopback
    } else {
        crate::models::BindScope::Interface
    };
    ListenerEndpoint {
        address: address.to_string(),
        port,
        family,
        scope,
        protocol: "tcp".into(),
    }
}

pub fn find_executable(name: &str) -> Option<std::path::PathBuf> {
    let path = std::env::var_os("PATH")?;
    let extensions = std::env::var_os("PATHEXT")
        .map(|value| {
            value
                .to_string_lossy()
                .split(';')
                .map(|ext| ext.trim().to_ascii_lowercase())
                .collect::<Vec<_>>()
        })
        .unwrap_or_else(|| vec![".exe".into(), ".cmd".into(), ".bat".into()]);
    for directory in std::env::split_paths(&path) {
        let direct = directory.join(name);
        if direct.is_file() {
            return Some(direct);
        }
        if !name.contains('.') {
            for extension in &extensions {
                let candidate = directory.join(format!("{name}{extension}"));
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    None
}
