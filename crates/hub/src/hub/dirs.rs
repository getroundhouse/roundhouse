use std::path::PathBuf;

use protocol::paths::Paths;

pub(crate) struct HubDirs {
    pub(crate) attachments: PathBuf,
    pub(crate) bundles: PathBuf,
    pub(crate) worker_logs: PathBuf,
    /// `None` keeps observations and GitHub cache strictly in memory, with no cache file on disk.
    pub(crate) cache_file: Option<PathBuf>,
    pub(crate) data: PathBuf,
    pub(crate) service_builds: PathBuf,
    pub(crate) browser: PathBuf,
    /// Where the browser's builds come from: Google's listing for this machine, or `None` where Chrome for Testing has
    /// no build for it.
    pub(crate) browser_builds: Option<browser::Source>,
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
            cache_file: Some(paths.github_cache.clone()),
            data: paths.data_dir.clone(),
            service_builds: paths.service_builds_dir(),
            browser: paths.browser_dir.clone(),
            browser_builds: browser::Source::googles(),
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
            cache_file: Some(dir.join("github-cache.db")),
            data: dir.to_path_buf(),
            service_builds: dir.join("service"),
            browser: dir.join("browser"),
            // Nothing listens there, so a test's hub with the browser on asks nobody for a build.
            browser_builds: browser::Platform::of_this_machine().map(|platform| browser::Source {
                listing: format!("{}/listing.json", fetching::serving::NOWHERE),
                platform,
            }),
            relays: dialing::Relays::None,
            endpoint_ports: crate::EndpointPorts::PRODUCT,
        }
    }

    #[cfg(test)]
    pub(crate) fn in_memory() -> Self {
        let nowhere = PathBuf::from("/nonexistent/in-memory-hub");
        Self {
            attachments: nowhere.join("attachments"),
            bundles: nowhere.join("bundles"),
            worker_logs: nowhere.join("worker-logs"),
            cache_file: None,
            data: nowhere.clone(),
            service_builds: nowhere.join("service"),
            browser: nowhere.join("browser"),
            browser_builds: None,
            relays: dialing::Relays::None,
            endpoint_ports: crate::EndpointPorts::PRODUCT,
        }
    }
}
