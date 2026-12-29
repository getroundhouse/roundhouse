use std::path::{Path, PathBuf};
use std::sync::Arc;

use parking_lot::Mutex;
use process::Environment;
use tracing::{debug, warn};

use super::login_shell::{LoginShell, Unread, Vars, deadline};

/// Windows starts every process with the user's and the system's variables already, and a shell there, such as Git's,
/// would give them in its own form.
const ASKS_A_LOGIN_SHELL: bool = cfg!(unix);

/// The environment the login shell's profile gives, on top of the hub's, so a variable the profile exports reaches what
/// the hub starts however the hub was started, and one it doesn't set keeps the hub's value. Every clone has the latest
/// reading. Not `Debug`, since its values can be secrets, such as a `GH_TOKEN` the profile exports.
#[derive(Clone)]
pub(crate) struct MachineEnvironment {
    latest: Arc<Mutex<Vars>>,
    /// `None` where there's no login shell to ask.
    profile: Option<Arc<Profile>>,
}

struct Profile {
    login: LoginShell,
    printer: PathBuf,
    hubs_path: Option<String>,
}

impl MachineEnvironment {
    /// When it can't say, or there's no login shell, it's only `PATH`: the login shell's if it could say that much,
    /// else `hubs_path`.
    pub(crate) async fn read(login: Option<LoginShell>, printer: &Path, hubs_path: Option<&str>) -> Self {
        let hubs = merged(Vars::new(), hubs_path);
        let Some(login) = login.filter(|_| ASKS_A_LOGIN_SHELL) else {
            debug!(
                name: "environment.no_login_shell",
                "There's no login shell to ask, so what the hub starts has what the hub was started with"
            );
            return Self::new(hubs, None);
        };
        let profile = Profile { login, printer: printer.to_owned(), hubs_path: hubs_path.map(str::to_owned) };
        let machine = Self::new(hubs, Some(profile));
        machine.read_again().await;
        machine
    }

    /// Takes in what the profile gives now. What the login shell can't say stays as it was last read, so breaking a
    /// profile takes nothing from the next workspace.
    pub(crate) async fn read_again(&self) {
        let Some(Profile { login, printer, hubs_path }) = self.profile.as_deref() else { return };
        let until = deadline();
        let vars = match login.environment(printer, until).await {
            Ok(vars) => {
                debug!(name: "environment.read", shell = login.shell, "Read the environment the profile gives");
                vars
            }
            Err(why) => {
                let path = match why {
                    // A shell that couldn't run the printer, as one whose language isn't the POSIX shell's may not, can
                    // still say its `PATH`. One that couldn't start, or took too long, would do the same again.
                    Unread::Unsaid => login.path(until).await.ok(),
                    Unread::Unstarted(_) | Unread::TimedOut => None,
                };
                warn!(
                    name: "environment.unread",
                    shell = login.shell,
                    has_its_path = path.is_some(),
                    why = %why,
                    "Couldn't read the environment the profile gives, so what the hub starts has what was last read, or \
                     the hub's environment if nothing was, and the login shell's PATH if it said it"
                );
                let Some(path) = path else { return };
                let mut vars = self.latest.lock().clone();
                vars.retain(|(name, _)| name != "PATH");
                vars.push(("PATH".to_string(), path));
                vars
            }
        };
        *self.latest.lock() = merged(vars, hubs_path.as_deref());
    }

    fn new(vars: Vars, profile: Option<Profile>) -> Self {
        Self { latest: Arc::new(Mutex::new(vars)), profile: profile.map(Arc::new) }
    }

    pub(crate) fn only(vars: &[(&str, &str)]) -> Self {
        Self::new(vars.iter().map(|(name, value)| ((*name).to_string(), (*value).to_string())).collect(), None)
    }

    #[cfg(test)]
    pub(crate) fn get(&self, name: &str) -> Option<String> {
        self.latest.lock().iter().find(|(its, _)| its == name).map(|(_, value)| value.clone())
    }

    pub(crate) fn given(&self) -> Environment {
        self.latest.lock().iter().fold(Environment::NONE, |given, (name, value)| given.with(name, value))
    }
}

/// A profile can set `PATH` outright, as Debian's `/etc/profile` does, and the hub's can hold tools added for this
/// launch.
pub(super) fn merged(mut vars: Vars, hubs_path: Option<&str>) -> Vars {
    let login = vars.iter().position(|(name, _)| name == "PATH").map(|at| vars.remove(at).1);
    vars.extend(merge_paths(login.as_deref(), hubs_path).map(|path| ("PATH".to_string(), path)));
    vars
}

fn merge_paths(login: Option<&str>, own: Option<&str>) -> Option<String> {
    let mut seen = Vec::new();
    for entry in login.into_iter().chain(own).flat_map(std::env::split_paths) {
        if !entry.as_os_str().is_empty() && !seen.contains(&entry) {
            seen.push(entry);
        }
    }
    if seen.is_empty() {
        return None;
    }
    // Both came in as text and were split where a `PATH` is, so the entries join again, and into text.
    std::env::join_paths(seen).ok()?.into_string().ok()
}
