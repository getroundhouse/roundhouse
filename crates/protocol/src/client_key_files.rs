//! Where a client on the hub's machine that keeps its secret key in a file keeps it: outside every hub's data
//! directory, in the user's config, since a key is its client's, not a hub's.

use std::path::PathBuf;

use crate::paths::HOME_VAR;

/// Where the secret keys of clients that keep them in files are, which are outside every hub's data directory, since a
/// key is its client's, not a hub's, and which a test points elsewhere with this.
pub const ENV_CLIENT_KEYS: &str = "ROUNDHOUSE_CLIENT_KEYS";

/// The file where the client called `name` keeps its secret key, which only its user can read: the command line's, `cli`,
/// is one for the user, whichever hub it reaches, since each hub lists the keys it admits itself. In `$XDG_CONFIG_HOME/
/// roundhouse`, or `~/.config/roundhouse`, on macOS and Linux, and on Windows in `%LOCALAPPDATA%\roundhouse-config`, local
/// rather than roaming so the secret stays on its machine. [`ENV_CLIENT_KEYS`] names another directory.
pub fn client_key_file(env: impl Fn(&str) -> Option<String>, name: &str) -> Result<PathBuf, String> {
    let set = |var: &str| env(var).filter(|v| !v.is_empty());
    let dir = if let Some(dir) = set(ENV_CLIENT_KEYS) {
        PathBuf::from(dir)
    } else if cfg!(windows) {
        PathBuf::from(set("LOCALAPPDATA").ok_or("LOCALAPPDATA is not set")?).join("roundhouse-config")
    } else if let Some(dir) = set("XDG_CONFIG_HOME") {
        PathBuf::from(dir).join("roundhouse")
    } else {
        PathBuf::from(set(HOME_VAR).ok_or_else(|| format!("{HOME_VAR} is not set"))?).join(".config/roundhouse")
    };
    Ok(dir.join(format!("{name}.key")))
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    /// A client's key is its user's, outside every hub's data directory, where each system keeps a user's config, and a
    /// test can point it elsewhere.
    #[test]
    fn a_clients_key_is_kept_in_its_users_config_and_not_in_a_hubs_data_directory() {
        let env = |vars: &'static [(&'static str, &'static str)]| {
            move |name: &str| vars.iter().find(|(var, _)| *var == name).map(|(_, value)| (*value).to_string())
        };
        let key = |vars| client_key_file(env(vars), "cli");
        if cfg!(windows) {
            assert_eq!(key(&[("LOCALAPPDATA", r"C:\L")]).unwrap(), Path::new(r"C:\L\roundhouse-config\cli.key"));
        } else {
            assert_eq!(key(&[(HOME_VAR, "/h")]).unwrap(), Path::new("/h/.config/roundhouse/cli.key"));
            assert_eq!(
                key(&[(HOME_VAR, "/h"), ("XDG_CONFIG_HOME", "/x")]).unwrap(),
                Path::new("/x/roundhouse/cli.key")
            );
        }
        assert_eq!(key(&[(ENV_CLIENT_KEYS, "/k")]).unwrap(), Path::new("/k/cli.key"));
        assert!(key(&[]).is_err());
    }
}
