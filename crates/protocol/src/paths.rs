//! Where a hub keeps its files. Takes the environment as a function, to stay free of IO.

use std::path::{Path, PathBuf};

use crate::client::{ApiError, ErrorCode};
pub use crate::client_key_files::{ENV_CLIENT_KEYS, client_key_file};
pub use crate::hub_copies::{hub_copy_files, linking_hub_prefix};
pub use crate::service_builds::{SERVICE_UPDATE_DIR, cli_file, service_programs};

/// A debug build keeps its data apart from a release build's, so one run from a checkout can't reach the
/// installed app's hub, or migrate its database.
pub const DIR_NAME: &str = dir_name(cfg!(debug_assertions));
pub const ENV_HOME: &str = "ROUNDHOUSE_HOME";
pub const ENV_WORKSPACES: &str = "ROUNDHOUSE_WORKSPACES";
pub const ENV_DAEMON_BIN: &str = "ROUNDHOUSE_DAEMON_BIN";
pub const ENV_CLAUDE_BIN: &str = "ROUNDHOUSE_CLAUDE_BIN";
pub const ENV_CODEX_BIN: &str = "ROUNDHOUSE_CODEX_BIN";
pub const ENV_ANTIGRAVITY_BIN: &str = "ROUNDHOUSE_ANTIGRAVITY_BIN";
pub const ENV_LOG: &str = "ROUNDHOUSE_LOG";

/// The binary that runs as a hub or a worker. It gives this name in `--version` too.
pub const DAEMON_NAME: &str = "roundhoused";

/// What a stamped build's copy of the daemon is called, and so what its hub and the workers that hub starts are called
/// wherever a process is named for its file. `docs/decisions/hub-runs-from-its-own-copy.md` says why it's a plain file.
pub(crate) const HUB_COPY_NAME: &str = "Roundhouse Hub";

/// The directory in the data directory where the hub keeps the token of each login it holds for an agent's account,
/// as [`Paths::logins_dir`].
pub const LOGINS_DIR: &str = "logins";

/// The directory in the data directory where the hub keeps the token of each login it holds for a GitHub account, apart
/// from agents' logins, so tidying one kind's files never removes another's.
pub const GITHUB_LOGINS_DIR: &str = "github-logins";

/// The directory in the data directory where the hub keeps what each tool server of its own knows the person by, such as
/// a key, apart from every login, for the same reason.
pub const TOOL_SERVERS_DIR: &str = "tool-servers";

/// What a worker locks in its state directory while it serves the instance, so the instance has one worker at a time.
pub const WORKER_LOCK_FILE: &str = "worker.lock";
/// Where a worker records itself in its state directory, so its provider can tell whether one runs there.
pub const WORKER_RECORD_FILE: &str = "worker.pid";
/// The folder in a worker's state directory where it records each process it runs that would outlive it, such as an
/// agent, or a terminal's shell and the job it runs in front, beside that run's other files, such as the one that tells
/// the agent's CLI where the worker's tools are. Everything in it is a run's, so the provider stops what's recorded and
/// removes all of it after a killed worker.
pub const AGENTS_DIR: &str = "agents";
/// Where a local worker of an earlier build, which outlived its hub by listening rather than dialing, listens for it, in
/// its state directory. That worker ran in that directory, and what connects to it names the socket relative to it,
/// since the whole path can be longer than a socket's may be, which is 103 bytes on macOS. It goes at the next break of
/// the worker protocol, as `docs/decisions/hub-speaks-previous-version.md` says.
pub const WORKER_SOCKET_FILE: &str = "worker.sock";
/// The key of the hub's endpoint that the workers on its own machine dial, on loopback, and the port it keeps, in its
/// data directory.
pub const LOOPBACK_WORKER_ENDPOINT_FILE: &str = "loopback-worker-endpoint.json";
/// Where that endpoint is now, which the hub writes each time it binds it, so a local worker whose dial fails finds a
/// hub that came back on another port. Apart from the key's file, since it's what a worker reads, and holds no secret.
pub const LOOPBACK_WORKER_ADDRESS_FILE: &str = "loopback-worker-address.json";
/// The public keys of the clients on the hub's machine that the hub admits when they dial its loopback endpoint, one on
/// each line, in its data directory. A client adds its own, so the hub admits only clients of the user who can write
/// there, as SSH's `authorized_keys` does.
pub const AUTHORIZED_CLIENTS_FILE: &str = "authorized-clients";
/// The same of its endpoint on its relays, which the workers on other machines dial.
pub const WORKER_ENDPOINT_FILE: &str = "worker-endpoint.json";

/// The log of the instance's worker in `worker_logs_dir`, which is [`Paths::worker_logs_dir`]: what it writes to
/// stderr when the hub reaches it by a command, and what it writes with `--log` when the local provider starts it.
pub fn worker_log(worker_logs_dir: &Path, instance_id: &crate::model::InstanceId) -> PathBuf {
    worker_logs_dir.join(format!("{instance_id}.log"))
}

/// Longer than any ID a client or worker makes, which is a UUID.
const MAX_FILE_NAME_ID_CHARS: usize = 64;

/// Whether an ID can name a file, as an attachment's does, and a terminal's its process records: only lowercase
/// letters, digits, `-` and `_`, which a UUID is, so no ID can climb out of the directory, and no two name one file on a
/// disk that ignores case, as a Mac's does. It lets through a name Windows keeps for a device, such as `nul`, so a file
/// named by an ID alone can be one there.
pub fn can_name_a_file(id: &str) -> bool {
    let allowed = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_';
    !id.is_empty() && id.len() <= MAX_FILE_NAME_ID_CHARS && id.chars().all(allowed)
}

/// `id`, if it can name a file, as [`can_name_a_file`] says, and otherwise a refusal, saying it's `whose` ID, such as
/// "a terminal's".
pub fn file_name_id<'a>(whose: &str, id: &'a str) -> Result<&'a str, ApiError> {
    if can_name_a_file(id) {
        return Ok(id);
    }
    let why = format!("{whose} ID can only be lowercase letters, digits, - and _");
    Err(ApiError::new(ErrorCode::InvalidRequest, why))
}

/// What the daemon of `version` prints for `--version`, by which whatever is about to run it checks it's that build. A
/// hub updating to a newer release reads it from that release, so every release has to print it the same way.
pub fn daemon_version_line(version: &str) -> String {
    format!("{DAEMON_NAME} {version}")
}

/// The daemon's file.
pub fn daemon_file() -> String {
    program_file(DAEMON_NAME)
}

/// A program's file, which on Windows has the extension a program there needs.
pub(crate) fn program_file(name: &str) -> String {
    format!("{name}{}", std::env::consts::EXE_SUFFIX)
}

/// The variable that names the user's home directory.
pub const HOME_VAR: &str = if cfg!(windows) { "USERPROFILE" } else { "HOME" };

/// Which hub this is, and what it runs. Nothing a worker starts in a workspace gets these, because the code there can
/// be another build of Roundhouse, and its commands would otherwise reach this hub.
pub const HUB_ONLY_ENV: [&str; 9] = [
    ENV_HOME,
    ENV_WORKSPACES,
    ENV_DAEMON_BIN,
    ENV_CLAUDE_BIN,
    ENV_CODEX_BIN,
    ENV_ANTIGRAVITY_BIN,
    ENV_LOG,
    ENV_LISTEN,
    ENV_RELAYS,
];

const fn dir_name(debug_build: bool) -> &'static str {
    if debug_build { "roundhouse-dev" } else { "roundhouse" }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paths {
    pub data_dir: PathBuf,
    /// Where clients reach the hub: a Unix socket in the data directory, or on Windows a named pipe named for it.
    pub socket: PathBuf,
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
    /// What the desktop app logs.
    pub app_log: PathBuf,
    pub instances_dir: PathBuf,
    /// Where the local provider's workers keep their clones of the repositories they're told of by their address, one
    /// for each address, which every one of them shares, and which outlives any instance. The hub only names it to its
    /// workers, since a clone is theirs.
    pub clones_dir: PathBuf,
    /// What each workspace's worker writes to stderr, a file per instance, whichever provider runs it.
    pub worker_logs_dir: PathBuf,
    /// The token of each login the hub holds for an agent's account, a file each, out of the database.
    pub logins_dir: PathBuf,
    /// The providers this hub runs workspaces on, besides the local one. *Not built:* naming them in the hub's settings.
    pub providers: PathBuf,
    /// A copy of the daemon for each stamped build that has started a hub here. See [`Paths::hub_copy`].
    pub daemons_dir: PathBuf,
    pub workspaces_root: PathBuf,
}

/// macOS limits a socket path to 103 bytes.
pub const MAX_SOCKET_PATH_BYTES: usize = 103;

pub fn resolve(env: impl Fn(&str) -> Option<String>) -> Result<Paths, String> {
    let home = env(HOME_VAR).filter(|h| !h.is_empty()).map(PathBuf::from);
    let no_home = || format!("{HOME_VAR} is not set");
    let data_dir = if let Some(dir) = env(ENV_HOME).filter(|v| !v.is_empty()) {
        PathBuf::from(dir)
    } else if cfg!(windows) {
        let local = env("LOCALAPPDATA").filter(|v| !v.is_empty()).ok_or("LOCALAPPDATA is not set")?;
        // Not the bare name. Velopack installs an app in a directory named for it there, with its updater and
        // packages, and Windows would take that one for this, since it ignores case.
        PathBuf::from(local).join(format!("{DIR_NAME}-data"))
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
    if cfg!(windows) {
        // The pipe is named for the path as it's spelled, and a client hands the hub it starts a whole one, so from a
        // relative one the two would make different pipes.
        absolute(&data_dir)?;
        absolute(&workspaces_root)?;
    }
    let socket = if cfg!(windows) { pipe(&data_dir) } else { socket_in(&data_dir)? };
    Ok(Paths {
        socket,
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
        daemons_dir: data_dir.join("daemons"),
        workspaces_root,
        data_dir,
    })
}

fn absolute(path: &Path) -> Result<(), String> {
    if path.is_absolute() {
        return Ok(());
    }
    Err(format!(
        "{} isn't a whole path, from the drive down, which Windows needs. Set {ENV_HOME} and {ENV_WORKSPACES} to ones \
         that are",
        path.display()
    ))
}

fn socket_in(data_dir: &Path) -> Result<PathBuf, String> {
    let socket = data_dir.join("hub.sock");
    if socket.as_os_str().len() > MAX_SOCKET_PATH_BYTES {
        return Err(format!(
            "socket path {} is longer than the {MAX_SOCKET_PATH_BYTES} bytes the OS allows. Set {ENV_HOME} to a shorter path",
            socket.display()
        ));
    }
    Ok(socket)
}

/// The named pipe of the hub that keeps its files in `data_dir`. A pipe has no place in a directory, so its name is
/// made from the directory's, one pipe for each as there's one socket in each elsewhere, and a checkout's hub is
/// still out of an installed app's reach. Windows ignores case in a path and takes either slash, so those don't
/// change the name. Any other two spellings of one directory do, such as one that goes through `..`. *Unconfirmed.*
fn pipe(data_dir: &Path) -> PathBuf {
    let spelled = data_dir.to_string_lossy().to_lowercase().replace('/', "\\");
    PathBuf::from(format!(r"\\.\pipe\{DIR_NAME}-{:016x}", fnv1a(spelled.trim_end_matches('\\').as_bytes())))
}

/// 64-bit FNV-1a. Written out, because a client only finds a hub from another build if both make the same name, and
/// std doesn't promise its own hash stays the same from one release of Rust to the next.
fn fnv1a(bytes: &[u8]) -> u64 {
    const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0100_0000_01b3;
    bytes.iter().fold(OFFSET, |hash, byte| (hash ^ u64::from(*byte)).wrapping_mul(PRIME))
}

/// The optional `ip:port` or port for connections from paired devices.
pub const ENV_LISTEN: &str = "ROUNDHOUSE_LISTEN";

/// The optional relays the hub's endpoint for other machines' workers uses, as comma-separated URLs, which `dialing`
/// reads, in place of Roundhouse's own.
pub const ENV_RELAYS: &str = "ROUNDHOUSE_RELAYS";
pub fn listen_address(env: impl Fn(&str) -> Option<String>) -> Result<std::net::SocketAddr, String> {
    let port = if cfg!(debug_assertions) { 7868 } else { 7867 };
    let every = |port| std::net::SocketAddr::from(([0, 0, 0, 0], port));
    let Some(value) = env(ENV_LISTEN).filter(|v| !v.is_empty()) else { return Ok(every(port)) };
    value.parse().or_else(|_| value.parse().map(every)).map_err(|_| format!("{ENV_LISTEN} must be a port or IP:port"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env_of<'a>(vars: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |name| vars.iter().find(|(k, _)| *k == name).map(|(_, v)| v.to_string())
    }

    /// A whole path on the platform the test runs on.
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

        let socket = if cfg!(windows) { pipe(Path::new(&data)) } else { PathBuf::from("/d/hub.sock") };
        assert_eq!(paths.data_dir, PathBuf::from(data));
        assert_eq!(paths.socket, socket);
        assert_eq!(paths.workspaces_root, PathBuf::from(workspaces));
    }

    #[test]
    fn workspaces_default_to_a_visible_folder_in_home() {
        let (home, local) = (whole("/h"), whole("/l"));

        let paths = resolve(env_of(&[(HOME_VAR, &home), ("LOCALAPPDATA", &local)])).unwrap();

        assert_eq!(paths.workspaces_root, Path::new(&home).join(DIR_NAME).join("workspaces"));
    }

    #[test]
    fn only_a_whole_path_counts_as_absolute() {
        assert_eq!(absolute(Path::new(&whole("/d"))), Ok(()));
        assert!(absolute(Path::new("d")).is_err());
        assert!(absolute(Path::new("../d")).is_err());
    }

    /// On Windows, where the pipe is named for the directory as it's spelled.
    #[cfg(windows)]
    #[test]
    fn a_relative_data_directory_or_workspaces_folder_is_refused() {
        let (home, data) = (whole("/h"), whole("/d"));

        assert!(resolve(env_of(&[(HOME_VAR, &home), (ENV_HOME, "d")])).is_err());
        assert!(resolve(env_of(&[(HOME_VAR, &home), (ENV_HOME, &data), (ENV_WORKSPACES, "w")])).is_err());
    }

    #[test]
    fn a_pipe_is_named_for_its_data_directory_however_the_directory_is_spelled() {
        let named = pipe(Path::new(r"C:\Users\Someone\AppData\Local\roundhouse-data"));

        // Pinned, since a build that named it differently couldn't find a hub that another build started.
        assert_eq!(named, PathBuf::from(format!(r"\\.\pipe\{DIR_NAME}-aa12b68e414427bf")));
        assert_eq!(pipe(Path::new("c:/users/someone/appdata/local/roundhouse-data/")), named);
        assert_ne!(pipe(Path::new(r"C:\Users\Someone\AppData\Local\roundhouse-dev-data")), named);
    }

    #[test]
    fn the_hash_is_fnv1a() {
        // The reference values for it.
        assert_eq!(fnv1a(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a(b"a"), 0xaf63_dc4c_8601_ec8c);
        assert_eq!(fnv1a(b"foobar"), 0x8594_4171_f739_67e8);
    }

    #[test]
    fn only_a_release_build_defaults_to_the_real_data() {
        assert_eq!(dir_name(false), "roundhouse");
        assert_eq!(dir_name(true), "roundhouse-dev");
        assert_eq!(DIR_NAME, dir_name(cfg!(debug_assertions)));
    }

    /// Only where the hub is on a socket, which has a path.
    #[cfg(unix)]
    #[test]
    fn a_socket_path_the_os_would_reject_is_an_error_up_front() {
        let long = format!("/{}", "x".repeat(120));
        assert!(resolve(env_of(&[("HOME", "/h"), (ENV_HOME, &long)])).is_err());
    }
}
