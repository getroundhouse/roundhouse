use std::path::PathBuf;

use protocol::paths::Paths;

use crate::browser_sessions::{BrowserBuilds, HubChrome};

pub(crate) struct HubDirs {
    pub(crate) attachments: PathBuf,
    pub(crate) bundles: PathBuf,
    pub(crate) worker_logs: PathBuf,
    pub(crate) cache_file: PathBuf,
    pub(crate) data: PathBuf,
    /// The clients the hub admits by their keys, as `hub_endpoint::client_list` says.
    pub(crate) client_list: PathBuf,
    pub(crate) browser: Option<HubChrome>,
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
            client_list: paths.authorized_clients.clone(),
            browser: BrowserBuilds::googles().kept_in(paths.browser_dir.clone()),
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
            client_list: dir.join(protocol::paths::AUTHORIZED_CLIENTS_FILE),
            browser: HubChrome::of_a_test_in(dir),
        }
    }
}
