use std::path::PathBuf;

use crate::paths::HOME_VAR;

/// Keys are outside every hub's data directory, since a key is its client's, not a hub's. A test points it elsewhere.
pub const ENV_CLIENT_KEYS: &str = "ROUNDHOUSE_CLIENT_KEYS";

/// The command line's, `cli`, is one for the user, whichever hub it reaches, since each hub lists the keys it admits
/// itself. On Windows it's local rather than roaming, so the secret stays on its machine.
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
