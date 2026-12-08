use std::path::PathBuf;

use protocol::paths::Paths;

pub(crate) struct HubDirs {
    pub(crate) attachments: PathBuf,
    pub(crate) bundles: PathBuf,
    pub(crate) worker_logs: PathBuf,
    pub(crate) cache_file: PathBuf,
    pub(crate) data: PathBuf,
    pub(crate) service_builds: PathBuf,
    pub(crate) browser: PathBuf,
    /// Which relays the endpoint that workers dial uses.
    pub(crate) relays: dialing::Relays,
    pub(crate) endpoint_ports: crate::EndpointPorts,
}

impl HubDirs {
    /// Where `paths` has each.
    pub(crate) fn of(paths: &Paths) -> Self {
        Self {
            attachments: paths.attachments_dir.clone(),
            bundles: paths.bundles_dir.clone(),
            worker_logs: paths.worker_logs_dir.clone(),
            cache_file: paths.github_cache.clone(),
            data: paths.data_dir.clone(),
            service_builds: paths.service_builds_dir(),
            browser: paths.browser_dir.clone(),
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
            browser: dir.join("browser"),
            relays: dialing::Relays::None,
            endpoint_ports: crate::EndpointPorts::PRODUCT,
        }
    }
}
