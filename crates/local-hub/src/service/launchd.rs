use std::fmt::Write as _;
use std::io;
use std::path::{Path, PathBuf};

use protocol::paths::ENV_HOME;

use super::{ARGUMENTS, Served, Service};

pub const LABEL: &str = "dev.getroundhouse.hub";
pub const TARGET: &str = "system/dev.getroundhouse.hub";
pub const PLIST: &str = "/Library/LaunchDaemons/dev.getroundhouse.hub.plist";

/// Restarts the hub only after a failure, so `roundhouse hub stop` keeps it stopped until the next boot.
/// `ProcessType` is `Interactive`, since launchd's default clamps the hub and every process it starts to
/// `THREAD_QOS_UTILITY` and `THROTTLE_LEVEL_TIER1`, as `docs/reference/launchd.md` says.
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
  <key>ProcessType</key><string>Interactive</string>
  <key>ProgramArguments</key>
  <array>{launcher}{program}{arguments}</array>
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
        launcher = service.launcher.as_deref().map_or_default(path),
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

/// Reads any form launchd reads, such as one `plutil` has rewritten.
pub(super) fn served(text: &[u8]) -> io::Result<Option<Served>> {
    let plist =
        plist::Value::from_reader(io::Cursor::new(text)).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let Some(job) = plist.as_dictionary() else { return Ok(None) };
    let text_at = |key: &str, of: &plist::Dictionary| of.get(key).and_then(plist::Value::as_string).map(str::to_owned);
    let environment = job.get("EnvironmentVariables").and_then(plist::Value::as_dictionary);
    let data_dir = environment.and_then(|vars| text_at(ENV_HOME, vars));
    Ok(data_dir.map(|data_dir| Served { data_dir: PathBuf::from(data_dir), user: text_at("UserName", job) }))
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
        assert!(plist.contains("<key>ProcessType</key><string>Interactive</string>"), "{plist}");
        let program =
            "<string>/Users/a &amp; b/Library/Application Support/roundhouse/service/current/roundhoused</string>";
        let launcher = "<string>/usr/local/lib/a &amp; b/launcher</string>";
        let hub = format!("{program}<string>hub</string><string>--service</string>");
        assert!(plist.contains(&format!("<array>{launcher}{hub}</array>")), "{plist}");
        let without = launch_daemon(&Service { launcher: None, ..escaping() });
        assert!(without.contains(&format!("<array>{hub}</array>")), "{without}");
        assert!(plist.contains("<key>HOME</key><string>/Users/a &amp; b</string>"), "{plist}");
        assert!(plist.contains("<key>SuccessfulExit</key><false/>"), "{plist}");
        assert!(!plist.contains("a & b"), "{plist}");
    }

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
