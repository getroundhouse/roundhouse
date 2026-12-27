//! Takes the environment as a function, to stay free of IO.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::client::{ApiError, ErrorCode};
pub use crate::client_key_files::{ENV_CLIENT_KEYS, client_key_file};
pub use crate::hub_copies::{DaemonFiles, LauncherFiles, hub_copy_files, linking_hub_prefix};
pub use crate::service_builds::{SERVICE_UPDATE_DIR, cli_file, service_programs};

/// A debug build keeps its data apart from a release build's, so one run from a checkout can't reach the
/// installed app's hub, or migrate its database.
pub const DIR_NAME: &str = dir_name(cfg!(debug_assertions));
pub const ENV_HOME: &str = "ROUNDHOUSE_HOME";
pub const ENV_WORKSPACES: &str = "ROUNDHOUSE_WORKSPACES";
pub const ENV_CLAUDE_BIN: &str = "ROUNDHOUSE_CLAUDE_BIN";
pub const ENV_CODEX_BIN: &str = "ROUNDHOUSE_CODEX_BIN";
pub const ENV_ANTIGRAVITY_BIN: &str = "ROUNDHOUSE_ANTIGRAVITY_BIN";
pub const ENV_LOG: &str = "ROUNDHOUSE_LOG";

pub const DAEMON_NAME: &str = "roundhoused";

pub const WORKER_NAME: &str = "roundhouse-worker";

/// An on-demand hub follows the update channel the desktop saves here.
pub const DESKTOP_SETTINGS_FILE: &str = "settings.json";

pub fn worker_file() -> String {
    program_file(WORKER_NAME)
}

pub fn worker_version_line(version: &str) -> String {
    format!("{WORKER_NAME} {version}")
}

/// What each build's copy of the hub is called.
pub(crate) const HUB_COPY_NAME: &str = "Roundhouse Hub";

pub const LOGINS_DIR: &str = "logins";

/// Apart from agents' logins, so tidying one kind's files never removes another's.
pub const GITHUB_LOGINS_DIR: &str = "github-logins";

/// Apart from every login, for the same reason.
pub const TOOL_SERVERS_DIR: &str = "tool-servers";

/// Locked by an instance's worker, so an instance has one worker at a time.
pub const WORKER_LOCK_FILE: &str = "worker.lock";
pub const WORKER_RECORD_FILE: &str = "worker.pid";
/// Where a worker records each process it runs that would outlive it, beside that run's other files. Everything in it
/// is a run's, so the provider stops what's recorded and removes all of it after a killed worker.
pub const AGENTS_DIR: &str = "agents";
/// Where a local worker of an earlier build, which listened rather than dialed, listens. It's named relative to the
/// state directory, since the whole path can be longer than a socket's may be. Goes at worker protocol 7: every worker
/// of a build since dials its hub.
pub const WORKER_SOCKET_FILE: &str = "worker.sock";
/// The key and port of the hub's loopback endpoint, which the workers on its own machine dial.
pub const LOOPBACK_WORKER_ENDPOINT_FILE: &str = "loopback-worker-endpoint.json";
/// Written each time the hub binds it, so a local worker whose dial fails finds a hub that came back on another port.
/// Apart from the key's file, since a worker reads it, and it holds no secret.
pub const LOOPBACK_WORKER_ADDRESS_FILE: &str = "loopback-worker-address.json";
/// One public key a line. A client adds its key, so the hub admits only clients of the user who can write there, as
/// SSH's `authorized_keys` does.
pub const AUTHORIZED_CLIENTS_FILE: &str = "authorized-clients";
/// What [`LOOPBACK_WORKER_ENDPOINT_FILE`] holds, for the hub's endpoint on its relays, which other machines' workers
/// dial.
pub const WORKER_ENDPOINT_FILE: &str = "worker-endpoint.json";

/// The launcher that a Mac's hub installed as a service runs through, which macOS holds its agents' permissions for.
/// The command line puts it there, and an app gives it to someone who has to find it.
pub const MAC_SERVICE_LAUNCHER: &str = "/usr/local/lib/roundhouse/Roundhouse Hub.app";

pub fn worker_log(worker_logs_dir: &Path, instance_id: &crate::model::InstanceId) -> PathBuf {
    worker_logs_dir.join(format!("{instance_id}.log"))
}

/// Longer than any ID a client or worker makes, which is a UUID.
const MAX_FILE_NAME_ID_CHARS: usize = 64;

/// Whether `id` can name a file: not empty, not too long, and only lowercase letters, digits, `-` and `_`, so no ID can
/// climb out of the directory, and no two name one file on a disk that ignores case. It lets through a name Windows
/// keeps for a device, such as `nul`, so a file named only by an ID can be one there.
pub fn can_name_a_file(id: &str) -> bool {
    let allowed = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_';
    !id.is_empty() && id.len() <= MAX_FILE_NAME_ID_CHARS && id.chars().all(allowed)
}

/// `whose` is such as "a terminal's".
pub fn file_name_id<'a>(whose: &str, id: &'a str) -> Result<&'a str, ApiError> {
    if can_name_a_file(id) {
        return Ok(id);
    }
    let why = format!("{whose} ID can only be lowercase letters, digits, - and _");
    Err(ApiError::new(ErrorCode::InvalidRequest, why))
}

/// A hub updating to a newer release checks it's that build by this line, so every release has to print it the same
/// way.
pub fn daemon_version_line(version: &str) -> String {
    format!("{DAEMON_NAME} {version}")
}

pub fn daemon_file() -> String {
    program_file(DAEMON_NAME)
}

pub(crate) fn program_file(name: &str) -> String {
    format!("{name}{}", std::env::consts::EXE_SUFFIX)
}

pub const HOME_VAR: &str = if cfg!(windows) { "USERPROFILE" } else { "HOME" };

/// Nothing a worker starts in a workspace gets these, because the code there can be another build of Roundhouse, and
/// its commands would otherwise reach this hub.
pub const HUB_ONLY_ENV: [&str; 7] =
    [ENV_HOME, ENV_WORKSPACES, ENV_CLAUDE_BIN, ENV_CODEX_BIN, ENV_ANTIGRAVITY_BIN, ENV_LOG, ENV_RELAYS];

const fn dir_name(debug_build: bool) -> &'static str {
    if debug_build { "roundhouse-dev" } else { "roundhouse" }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paths {
    pub data_dir: PathBuf,
    pub lock: PathBuf,
    pub database: PathBuf,
    /// Copies of the database from before each migration, so an older build has one it can open.
    pub backups_dir: PathBuf,
    /// What the hub last read from GitHub, a cache apart from the database, which the hub empties rather than
    /// migrates.
    pub github_cache: PathBuf,
    /// The files prompts carry, one directory per session, kept out of the database so it stays small to copy.
    pub attachments_dir: PathBuf,
    /// The git bundles of archived workspaces whose provider doesn't keep repository clones across archiving, one file
    /// per workspace, kept out of the database.
    pub bundles_dir: PathBuf,
    /// The keys of the clients on this machine the hub admits over iroh, as [`AUTHORIZED_CLIENTS_FILE`] says.
    pub authorized_clients: PathBuf,
    pub log: PathBuf,
    pub app_log: PathBuf,
    pub instances_dir: PathBuf,
    /// Shared by every local worker, and outlives any instance. The hub only names it to its workers, since a clone is
    /// theirs.
    pub clones_dir: PathBuf,
    pub worker_logs_dir: PathBuf,
    pub logins_dir: PathBuf,
    /// The providers this hub runs workspaces on, besides the local one. *Not built:* naming them in the hub's
    /// settings.
    pub providers: PathBuf,
    /// The program of each provider an entry names a published one for, as the hub last fetched it.
    pub providers_dir: PathBuf,
    /// A copy of the daemon for each stamped build that has started a hub here. See [`Paths::hub_copy`].
    pub daemons_dir: PathBuf,
    /// The hub's browser: its builds of Chrome, the profile of the one that runs, and its log.
    pub browser_dir: PathBuf,
    pub workspaces_root: PathBuf,
}

/// Managed CLIs are shared by the user's workers, even across different hub homes.
pub fn agent_cache(env: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let root = if cfg!(windows) {
        let local = env("LOCALAPPDATA").filter(|v| !v.is_empty())?;
        windows_data_dir(Path::new(&local))
    } else {
        let folder = if cfg!(target_os = "macos") { "Library/Caches" } else { ".cache" };
        PathBuf::from(env(HOME_VAR)?).join(folder).join(DIR_NAME)
    };
    Some(root.join(AGENTS_DIR))
}

// Velopack stops every process running from its install folder before updating.
// Windows treats `roundhouse` and `Roundhouse` as the same folder.
fn windows_data_dir(local: &Path) -> PathBuf {
    local.join(format!("{DIR_NAME}-data"))
}

pub fn resolve(env: impl Fn(&str) -> Option<String>) -> Result<Paths, String> {
    let home = env(HOME_VAR).filter(|h| !h.is_empty()).map(PathBuf::from);
    let no_home = || format!("{HOME_VAR} is not set");
    let data_dir = if let Some(dir) = env(ENV_HOME).filter(|v| !v.is_empty()) {
        PathBuf::from(dir)
    } else if cfg!(windows) {
        let local = env("LOCALAPPDATA").filter(|v| !v.is_empty()).ok_or("LOCALAPPDATA is not set")?;
        windows_data_dir(Path::new(&local))
    } else {
        let home = home.clone().ok_or_else(no_home)?;
        if cfg!(target_os = "macos") {
            home.join("Library/Application Support").join(DIR_NAME)
        } else {
            match env("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
                Some(dir) => PathBuf::from(dir).join(DIR_NAME),
                None => home.join(".local/share").join(DIR_NAME),
            }
        }
    };
    let workspaces_root = match env(ENV_WORKSPACES).filter(|v| !v.is_empty()) {
        Some(dir) => PathBuf::from(dir),
        None => home.ok_or_else(no_home)?.join(DIR_NAME).join("workspaces"),
    };
    Ok(Paths {
        lock: data_dir.join("hub.lock"),
        database: data_dir.join("hub.db"),
        backups_dir: data_dir.join("backups"),
        github_cache: data_dir.join("github-cache.db"),
        attachments_dir: data_dir.join("attachments"),
        bundles_dir: data_dir.join("bundles"),
        authorized_clients: data_dir.join(AUTHORIZED_CLIENTS_FILE),
        log: data_dir.join("hub.log"),
        app_log: data_dir.join("app.log"),
        instances_dir: data_dir.join("instances"),
        clones_dir: data_dir.join("clones"),
        worker_logs_dir: data_dir.join("worker-logs"),
        logins_dir: data_dir.join(LOGINS_DIR),
        providers: data_dir.join("providers.json"),
        providers_dir: data_dir.join("providers"),
        daemons_dir: data_dir.join("daemons"),
        browser_dir: data_dir.join("browser"),
        workspaces_root,
        data_dir,
    })
}

/// Comma-separated URLs the hub's endpoint uses in place of Roundhouse's relays for remote workers.
pub const ENV_RELAYS: &str = "ROUNDHOUSE_RELAYS";
#[cfg(test)]
mod tests {
    use super::*;

    fn env_of<'a>(vars: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |name| vars.iter().find(|(k, _)| *k == name).map(|(_, v)| v.to_string())
    }

    fn whole(path: &str) -> String {
        if cfg!(windows) { format!("C:{path}") } else { path.to_string() }
    }

    #[test]
    fn only_an_id_that_stays_in_its_directory_and_has_one_case_can_name_a_file() {
        assert!(can_name_a_file("0b9c5f3e-5d1a-4c47-9b1e-2f8e6a7d4c10"));
        assert!(can_name_a_file(&"a_".repeat(32)));
        for refused in ["", "../x", "a/b", "a.b", "A", "a\\b", &"a".repeat(65)] {
            assert!(!can_name_a_file(refused), "{refused:?}");
        }
    }

    #[test]
    fn overrides_win_over_defaults() {
        let (home, data, workspaces) = (whole("/h"), whole("/d"), whole("/w"));

        let paths = resolve(env_of(&[(HOME_VAR, &home), (ENV_HOME, &data), (ENV_WORKSPACES, &workspaces)])).unwrap();

        assert_eq!(paths.data_dir, PathBuf::from(data));
        assert_eq!(paths.workspaces_root, PathBuf::from(workspaces));
    }

    #[test]
    fn workspaces_default_to_a_visible_folder_in_home() {
        let (home, local) = (whole("/h"), whole("/l"));

        let paths = resolve(env_of(&[(HOME_VAR, &home), ("LOCALAPPDATA", &local)])).unwrap();

        assert_eq!(paths.workspaces_root, Path::new(&home).join(DIR_NAME).join("workspaces"));
    }

    #[test]
    fn managed_agents_run_outside_the_windows_installation_and_ignore_hub_overrides() {
        let home = whole("/home");
        let local = whole("/local");
        let vars = [(HOME_VAR, home.as_str()), ("LOCALAPPDATA", local.as_str()), (ENV_HOME, "/other")];
        let env = env_of(&vars);
        let cache = agent_cache(|name| env(name).map(OsString::from)).unwrap();

        let expected = if cfg!(windows) {
            Path::new(&local).join(format!("{DIR_NAME}-data"))
        } else if cfg!(target_os = "macos") {
            Path::new(&home).join("Library/Caches").join(DIR_NAME)
        } else {
            Path::new(&home).join(".cache").join(DIR_NAME)
        };
        assert_eq!(cache, expected.join("agents"));
    }

    #[test]
    fn only_a_release_build_defaults_to_the_real_data() {
        assert_eq!(dir_name(false), "roundhouse");
        assert_eq!(dir_name(true), "roundhouse-dev");
        assert_eq!(DIR_NAME, dir_name(cfg!(debug_assertions)));
    }
}
