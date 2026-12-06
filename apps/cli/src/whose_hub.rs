//! Refusing a hub that isn't the caller's, and saying whose it is and what to type. A command acts on the hub of
//! whoever runs it, so `sudo roundhouse …` would act as root on the administrator's hub, and leave root's files in its
//! data directory, and a command run by anyone but the user a machine's hub is installed for would start a second hub.

use std::ffi::{OsStr, OsString};
use std::io;
#[cfg(any(unix, test))]
use std::path::Path;

use local_hub::service::{self, Definition, Served};
use protocol::paths::{ENV_HOME, Paths};

/// The command as it was typed, to say how to run it as someone else.
pub(crate) struct Typed(Vec<OsString>);

impl Typed {
    pub(crate) fn here() -> Self {
        Self(std::env::args_os().collect())
    }

    /// A command to tell someone to type.
    pub(crate) fn of(words: &[&str]) -> Self {
        Self(words.iter().map(OsString::from).collect())
    }

    /// As the caller types it themselves.
    pub(crate) fn as_typed(&self) -> String {
        self.0.iter().map(|argument| word(argument)).collect::<Vec<_>>().join(" ")
    }

    /// With `-H`, since a Mac's `sudo` otherwise leaves the caller's home, where the command looks for its hub.
    pub(crate) fn as_user(&self, user: &str) -> String {
        format!("sudo -u {} -H {}", word(OsStr::new(user)), self.as_typed())
    }
}

/// As a shell reads one word.
fn word(argument: &OsStr) -> String {
    let text = argument.to_string_lossy();
    let plain = |c: char| c.is_ascii_alphanumeric() || "_@%+=:,./-".contains(c);
    if !text.is_empty() && text.chars().all(plain) {
        return text.into_owned();
    }
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// A user by the ID a file or a process has, and their name where the machine knows one.
#[cfg(any(unix, test))]
struct Who {
    id: u32,
    name: Option<String>,
}

#[cfg(any(unix, test))]
impl Who {
    #[cfg(unix)]
    fn with_id(id: u32) -> Self {
        let name = process::OsUser::with_id(id).ok().flatten().map(|user| user.name).filter(|name| !name.is_empty());
        Self { id, name }
    }

    fn says(&self) -> String {
        self.name.clone().unwrap_or_else(|| format!("user {}", self.id))
    }

    /// As `sudo -u` takes them, which is by `#` and their ID where they have no name.
    fn to_sudo(&self) -> String {
        self.name.clone().unwrap_or_else(|| format!("#{}", self.id))
    }
}

/// The ID of the user this runs as.
#[cfg(unix)]
pub(crate) fn caller_id() -> u32 {
    // SAFETY: geteuid takes nothing and can't fail.
    unsafe { libc::geteuid() }
}

/// Refuses a data directory that's another user's, as an administrator's is to root under `sudo`. A client lists
/// its key there before it connects, and a hub it starts keeps everything there, so either would leave files the
/// directory's own user can't open. One that isn't made yet is made as the caller's.
#[cfg(unix)]
pub(crate) fn check_owner(paths: &Paths, typed: &Typed) -> anyhow::Result<()> {
    use std::os::unix::fs::MetadataExt as _;

    use anyhow::Context as _;

    let owner = match std::fs::metadata(&paths.data_dir) {
        Ok(directory) => directory.uid(),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e).with_context(|| format!("reading {}", paths.data_dir.display())),
    };
    let caller = caller_id();
    let by_sudo = std::env::var("SUDO_UID").ok().and_then(|id| id.parse().ok());
    match anothers_directory(&paths.data_dir, &Who::with_id(owner), &Who::with_id(caller), by_sudo, typed) {
        Some(refusal) => Err(anyhow::anyhow!(refusal)),
        None => Ok(()),
    }
}

/// Windows has no `sudo`, and no hub installed for another user.
#[cfg(windows)]
#[expect(clippy::unnecessary_wraps, reason = "it takes the place of Unix's, which can refuse")]
pub(crate) fn check_owner(_paths: &Paths, _typed: &Typed) -> anyhow::Result<()> {
    Ok(())
}

/// `by_sudo` is the user `sudo` ran this for, when it did.
#[cfg(any(unix, test))]
fn anothers_directory(
    data_dir: &Path,
    owner: &Who,
    caller: &Who,
    by_sudo: Option<u32>,
    typed: &Typed,
) -> Option<String> {
    if owner.id == caller.id {
        return None;
    }
    let whose = format!("{} is {}'s data directory", data_dir.display(), owner.says());
    if caller.id == 0 && by_sudo == Some(owner.id) {
        return Some(format!(
            "{whose}, and sudo runs this as root, which would leave root's files there. Run it without sudo"
        ));
    }
    let as_them = typed.as_user(&owner.to_sudo());
    Some(format!("{whose}, and this is running as {}. Run it as {}: {as_them}", caller.says(), owner.says()))
}

/// The hub a service runs on this machine for someone else, where the caller's hub would be the one in a release's
/// default data directory, where a service's hub is. A directory the caller named is theirs to run a hub in, as a
/// checkout's commands do, and a debug build's default is no release's.
pub(crate) fn anothers_service(paths: &Paths) -> io::Result<Option<Served>> {
    let named = std::env::var_os(ENV_HOME).is_some_and(|named| !named.is_empty());
    if named || cfg!(debug_assertions) {
        return Ok(None);
    }
    service::installed_for_another(Definition::of_this_machine().as_ref(), &paths.data_dir)
}

/// Who `sudo` ran this for, when it did.
pub(crate) fn by_sudo() -> Option<String> {
    std::env::var("SUDO_USER").ok()
}

/// What a command says in place of starting a hub for its caller, or of saying only that none is running. `by_sudo` is
/// who `sudo` ran it for: where that's the hub's own user, as on Linux, whose `sudo` gives root's home, they only
/// have to leave `sudo` out.
pub(crate) fn anothers_hub(served: &Served, typed: &Typed, by_sudo: Option<&str>) -> String {
    match &served.user {
        Some(user) if by_sudo == Some(user) => format!(
            "no hub is running for root, and this machine's hub is installed as a service that runs as {user}. To use \
             that hub, run this without sudo"
        ),
        Some(user) => format!(
            "no hub is running for you, and this machine's hub is installed as a service that runs as {user}. To use \
             that hub, run this as {user}: {}",
            typed.as_user(user)
        ),
        None => format!(
            "no hub is running for you, and this machine's hub is installed as a service for another user, whose data \
             directory is {}. To use that hub, run this as them",
            served.data_dir.display()
        ),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn who(id: u32, name: &str) -> Who {
        Who { id, name: Some(name.to_owned()) }
    }

    #[spec_link::spec(
        "updates/typing-roundhouse.md",
        "on-a-machine-whose-hub-is-installed-as-a-service-a-command-typed-by-another-user-starts-no-hub-and-says-who-the-hub-runs-as"
    )]
    #[test]
    fn a_command_is_said_as_a_shell_takes_it_to_run_as_another_user() {
        let sent = Typed::of(&["roundhouse", "send", "euston", "Fix the login's redirect", ""]);

        assert_eq!(sent.as_user("agent"), r"sudo -u agent -H roundhouse send euston 'Fix the login'\''s redirect' ''");
        let from_a_folder = Typed::of(&["/Users/a b/roundhouse-hub/roundhouse", "device", "pair"]);
        assert_eq!(
            from_a_folder.as_user("agent"),
            "sudo -u agent -H '/Users/a b/roundhouse-hub/roundhouse' device pair"
        );
    }

    #[spec_link::spec(
        "updates/typing-roundhouse.md",
        "a-command-that-would-use-another-user-s-data-directory-is-refused"
    )]
    #[test]
    fn a_data_directory_is_refused_only_to_someone_who_does_not_own_it() {
        let dir = Path::new("/Users/ada/Library/Application Support/roundhouse");
        let pair = Typed::of(&["roundhouse", "device", "pair"]);
        let (ada, root, zach) = (who(502, "ada"), who(0, "root"), who(501, "zach"));
        let refused = |caller: &Who, by_sudo| anothers_directory(dir, &ada, caller, by_sudo, &pair);

        assert_eq!(refused(&ada, None), None);
        assert_eq!(
            refused(&root, Some(502)).unwrap(),
            "/Users/ada/Library/Application Support/roundhouse is ada's data directory, and sudo runs this as root, \
             which would leave root's files there. Run it without sudo"
        );
        let as_ada = "Run it as ada: sudo -u ada -H roundhouse device pair";
        let for_root = refused(&root, Some(501)).unwrap();
        assert!(for_root.ends_with(&format!("and this is running as root. {as_ada}")), "{for_root}");
        let for_zach = refused(&zach, None).unwrap();
        assert!(for_zach.ends_with(&format!("and this is running as zach. {as_ada}")), "{for_zach}");
    }

    #[spec_link::spec(
        "updates/typing-roundhouse.md",
        "a-command-that-would-use-another-user-s-data-directory-is-refused"
    )]
    #[test]
    fn a_user_the_machine_has_no_name_for_is_said_by_their_id() {
        let dir = Path::new("/data");
        let nameless = Who { id: 1234, name: None };

        let refused =
            anothers_directory(dir, &nameless, &who(501, "zach"), None, &Typed::of(&["roundhouse", "agents"]));

        assert_eq!(
            refused.unwrap(),
            "/data is user 1234's data directory, and this is running as zach. Run it as user 1234: sudo -u '#1234' -H \
             roundhouse agents"
        );
    }

    #[spec_link::spec(
        "updates/typing-roundhouse.md",
        "a-command-that-would-use-another-user-s-data-directory-is-refused"
    )]
    #[cfg(unix)]
    #[test]
    fn the_caller_s_own_data_directory_is_taken_and_so_is_one_not_made_yet() {
        let dir = tempfile::tempdir().unwrap();
        let paths_in = |data: &Path| {
            let (home, data) = (dir.path().display().to_string(), data.display().to_string());
            protocol::paths::resolve(|name| match name {
                protocol::paths::HOME_VAR => Some(home.clone()),
                ENV_HOME => Some(data.clone()),
                _ => None,
            })
            .unwrap()
        };
        let nothing = Typed::of(&["roundhouse"]);

        assert!(check_owner(&paths_in(dir.path()), &nothing).is_ok());
        assert!(check_owner(&paths_in(&dir.path().join("not made")), &nothing).is_ok());
    }

    #[spec_link::spec(
        "updates/typing-roundhouse.md",
        "on-a-machine-whose-hub-is-installed-as-a-service-a-command-typed-by-another-user-starts-no-hub-and-says-who-the-hub-runs-as"
    )]
    #[test]
    fn someone_a_machine_s_hub_is_not_installed_for_is_told_who_it_runs_as() {
        let data_dir = PathBuf::from("/Users/agent/Library/Application Support/roundhouse");
        let pair = Typed::of(&["roundhouse", "device", "pair"]);
        let named = Served { data_dir: data_dir.clone(), user: Some("agent".to_owned()) };

        let for_someone_else = "no hub is running for you, and this machine's hub is installed as a service that runs \
                                as agent. To use that hub, run this as agent: sudo -u agent -H roundhouse device pair";
        assert_eq!(anothers_hub(&named, &pair, None), for_someone_else);
        assert_eq!(anothers_hub(&named, &pair, Some("ada")), for_someone_else, "under sudo, for someone else");
        assert_eq!(
            anothers_hub(&named, &pair, Some("agent")),
            "no hub is running for root, and this machine's hub is installed as a service that runs as agent. To use \
             that hub, run this without sudo"
        );
        let unnamed = anothers_hub(&Served { data_dir, user: None }, &pair, None);
        assert!(unnamed.contains("for another user, whose data directory is /Users/agent/Library"), "{unnamed}");
    }
}
