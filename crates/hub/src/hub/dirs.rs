use std::path::PathBuf;

use protocol::paths::Paths;

pub(crate) struct HubDirs {
    pub(crate) attachments: PathBuf,
    pub(crate) bundles: PathBuf,
    pub(crate) worker_logs: PathBuf,
    pub(crate) cache_file: PathBuf,
    pub(crate) data: PathBuf,
    pub(crate) service_builds: PathBuf,
    pub(crate) network_address: std::net::SocketAddr,
    pub(crate) relays: dialing::Relays,
    pub(crate) endpoint_ports: crate::EndpointPorts,
}

impl HubDirs {
    pub(crate) fn remote(&self) -> crate::remote::RemoteConfig {
        crate::remote::RemoteConfig {
            address: self.network_address,
            certificate: self.data.join("hub-cert.der"),
            certificate_key: self.data.join("hub-key.der"),
        }
    }

    pub(crate) fn of(paths: &Paths) -> Self {
        Self {
            attachments: paths.attachments_dir.clone(),
            bundles: paths.bundles_dir.clone(),
            worker_logs: paths.worker_logs_dir.clone(),
            cache_file: paths.github_cache.clone(),
            data: paths.data_dir.clone(),
            service_builds: paths.service_builds_dir(),
            network_address: std::net::SocketAddr::from(([127, 0, 0, 1], 0)),
            relays: dialing::Relays::Roundhouse,
            endpoint_ports: crate::EndpointPorts::PRODUCT,
        }
    }

    #[cfg(test)]
    pub(crate) fn in_dir(dir: &std::path::Path) -> Self {
        Self {
            attachments: dir.join("attachments"),
            bundles: dir.join("bundles"),
            worker_logs: dir.join("worker-logs"),
            cache_file: dir.join("github-cache.db"),
            data: dir.to_path_buf(),
            service_builds: dir.join("service"),
            network_address: std::net::SocketAddr::from(([127, 0, 0, 1], 0)),
            relays: dialing::Relays::None,
            endpoint_ports: crate::EndpointPorts::PRODUCT,
        }
    }
}
