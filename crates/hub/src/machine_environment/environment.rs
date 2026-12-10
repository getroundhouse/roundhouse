use std::path::Path;
use std::sync::Arc;

use process::Environment;
use tracing::{debug, warn};

use super::login_shell::{LoginShell, Unread, Vars, deadline};

/// Windows starts every process with the user's and the system's variables already, and a shell there, such as Git's,
/// would give them in its own form.
const ASKS_A_LOGIN_SHELL: bool = cfg!(unix);

/// The environment the login shell's profile gives, on top of the hub's, so a variable the profile exports reaches what
/// the hub starts however the hub was started, and one it doesn't set keeps the hub's value. Not `Debug`, since its
/// values can be secrets, such as a `GH_TOKEN` the profile exports.
#[derive(Clone)]
pub(crate) struct MachineEnvironment {
    vars: Arc<[(String, String)]>,
}

impl MachineEnvironment {
    /// When it can't say, or there's no login shell, it's only `PATH`: the login shell's if it could say that much,
    /// else `hubs_path`.
    pub(crate) async fn read(login: Option<&LoginShell<'_>>, printer: &Path, hubs_path: Option<&str>) -> Self {
        let Some(login) = login.filter(|_| ASKS_A_LOGIN_SHELL) else {
            debug!(
                name: "environment.no_login_shell",
                "There's no login shell to ask, so what the hub starts has what the hub was started with"
            );
            return Self::new(merged(Vars::new(), hubs_path));
        };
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
                    "Couldn't read the environment the profile gives, so what the hub starts has the hub's \
                     environment, and the login shell's PATH if it said it"
                );
                path.map(|path| ("PATH".to_string(), path)).into_iter().collect()
            }
        };
        Self::new(merged(vars, hubs_path))
    }

    fn new(vars: Vars) -> Self {
        Self { vars: vars.into() }
    }

    #[cfg(any(test, feature = "testing"))]
    pub(crate) fn only(vars: &[(&str, &str)]) -> Self {
        Self::new(vars.iter().map(|(name, value)| ((*name).to_string(), (*value).to_string())).collect())
    }

    #[cfg(test)]
    pub(crate) fn get(&self, name: &str) -> Option<&str> {
        self.vars.iter().find(|(its, _)| its == name).map(|(_, value)| value.as_str())
    }

    pub(crate) fn given(&self) -> Environment {
        self.vars.iter().fold(Environment::NONE, |given, (name, value)| given.with(name, value))
    }

    pub(crate) fn with(&self, own: &[(String, String)]) -> Environment {
        own.iter().fold(self.given(), |given, (name, value)| given.with(name, value))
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
