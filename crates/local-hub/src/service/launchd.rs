//! launchd, which runs the hub as a launch daemon: in the system's domain, as the hub's user, from boot. Its name, where
//! its property list goes, and what that says.

use std::fmt::Write as _;
use std::io;
use std::path::{Path, PathBuf};

use protocol::paths::ENV_HOME;

use super::{ARGUMENTS, Service};

/// The launch daemon's label, under the app's bundle identifier's domain.
pub const LABEL: &str = "dev.getroundhouse.hub";
/// The system's domain, where a launch daemon runs, and the service's name in it.
pub const TARGET: &str = "system/dev.getroundhouse.hub";
pub const PLIST: &str = "/Library/LaunchDaemons/dev.getroundhouse.hub.plist";

/// The launch daemon's property list. It starts the hub at boot, and again if it exits with a failure, but not when it
/// stops because someone asked, so `roundhouse hub stop` keeps it stopped until the next boot.
pub fn launch_daemon(service: &Service) -> String {
    let mut environment = String::new();
    for (name, value) in &service.environment {
        // Writing to a `String` can't fail.
        let _ = write!(environment, "\n    <key>{}</key>{}", escaped(name), string(value));
    }
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>{label}
  <key>UserName</key>{user}
  <key>ProgramArguments</key>
  <array>{program}{arguments}</array>
  <key>WorkingDirectory</key>{dir}
  <key>EnvironmentVariables</key>
  <dict>{environment}
  </dict>
  <key>StandardOutPath</key>{log}
  <key>StandardErrorPath</key>{log}
  <key>RunAtLoad</key><true/>
  <key>KeepAlive</key>
  <dict>
    <key>SuccessfulExit</key><false/>
  </dict>
</dict>
</plist>
"#,
        label = string(LABEL),
        user = string(&service.user),
        program = path(&service.program),
        arguments = ARGUMENTS.map(string).concat(),
        dir = path(&service.working_dir),
        log = path(&service.log),
    )
}

fn string(text: &str) -> String {
    format!("<string>{}</string>", escaped(text))
}

fn path(path: &Path) -> String {
    string(&path.to_string_lossy())
}

fn escaped(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// The data directory the property list `text` gives its hub in its environment, as [`launch_daemon`] writes it, or
/// in any form launchd reads, such as one `plutil` has rewritten.
pub(super) fn data_dir(text: &[u8]) -> io::Result<Option<PathBuf>> {
    let plist =
        plist::Value::from_reader(io::Cursor::new(text)).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let environment = plist.as_dictionary().and_then(|plist| plist.get("EnvironmentVariables"));
    let data_dir = environment.and_then(plist::Value::as_dictionary).and_then(|vars| vars.get(ENV_HOME));
    Ok(data_dir.and_then(plist::Value::as_string).map(PathBuf::from))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::escaping;

    #[test]
    fn a_launch_daemon_runs_the_hub_as_its_user_and_restarts_it_only_after_a_failure() {
        let plist = launch_daemon(&escaping());

        assert!(plist.contains("<key>Label</key><string>dev.getroundhouse.hub</string>"), "{plist}");
        assert!(plist.contains("<key>UserName</key><string>agent</string>"), "{plist}");
        let program =
            "<string>/Users/a &amp; b/Library/Application Support/roundhouse/service/current/roundhoused</string>";
        assert!(
            plist.contains(&format!("<array>{program}<string>hub</string><string>--service</string></array>")),
            "{plist}"
        );
        assert!(plist.contains("<key>HOME</key><string>/Users/a &amp; b</string>"), "{plist}");
        assert!(plist.contains("<key>SuccessfulExit</key><false/>"), "{plist}");
        assert!(!plist.contains("a & b"), "{plist}");
    }

    /// `plutil`, which every Mac has, reads it as a property list.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_launch_daemon_is_a_property_list_macos_reads() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("hub.plist");
        std::fs::write(&file, launch_daemon(&escaping())).unwrap();

        let linted = std::process::Command::new("/usr/bin/plutil").arg("-lint").arg(&file).output().unwrap();

        assert!(linted.status.success(), "{}", String::from_utf8_lossy(&linted.stdout));
    }
}
