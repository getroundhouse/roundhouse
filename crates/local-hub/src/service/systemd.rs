//! systemd, which runs the hub as a system service, as the hub's user, from boot. The unit's name, where it goes, and
//! what it says.

use std::fmt::Write as _;
use std::io;
use std::path::PathBuf;

use protocol::paths::ENV_HOME;

use super::{ARGUMENTS, Service};

pub const UNIT: &str = "roundhouse-hub.service";
pub const UNIT_FILE: &str = "/etc/systemd/system/roundhouse-hub.service";

/// The systemd unit. It starts the hub at boot, and again if it exits with a failure, but not when it stops because
/// someone asked. `KillMode=process` stops only the hub with the service, since systemd otherwise stops every process
/// the service started, its workers and their agents too.
pub fn systemd_unit(service: &Service) -> String {
    let mut environment = String::new();
    for (name, value) in &service.environment {
        // Writing to a `String` can't fail.
        let _ = writeln!(environment, "Environment={}", quoted(&format!("{name}={value}")));
    }
    format!(
        "[Unit]
Description=Roundhouse hub
Wants=network-online.target
After=network-online.target

[Service]
User={user}
ExecStart={program} {arguments}
WorkingDirectory={dir}
{environment}StandardOutput=append:{log}
StandardError=append:{log}
Restart=on-failure
KillMode=process

[Install]
WantedBy=multi-user.target
",
        user = unquoted(&service.user),
        program = quoted(&service.program.to_string_lossy()),
        arguments = ARGUMENTS.map(quoted).join(" "),
        dir = unquoted(&service.working_dir.to_string_lossy()),
        log = unquoted(&service.log.to_string_lossy()),
    )
}

/// A value systemd takes whole, with its specifiers' `%` doubled, and in quotes, for a setting that splits at spaces.
fn quoted(text: &str) -> String {
    format!("\"{}\"", unquoted(text).replace('\\', "\\\\").replace('"', "\\\""))
}

/// A value systemd takes as it is to the end of its line, but for its specifiers, which start with `%`.
fn unquoted(text: &str) -> String {
    text.replace('%', "%%")
}

/// The data directory the unit `text` gives its hub in its environment, as [`systemd_unit`] writes it. A later
/// assignment of it counts over an earlier one, as with systemd.
pub(super) fn data_dir(text: &[u8]) -> io::Result<Option<PathBuf>> {
    let text = std::str::from_utf8(text).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let assignments = text.lines().filter_map(|line| line.trim().strip_prefix("Environment=")).flat_map(words);
    let mut data_dir = assignments.filter_map(|word| word.strip_prefix(ENV_HOME)?.strip_prefix('=').map(str::to_owned));
    Ok(data_dir.next_back().map(PathBuf::from))
}

/// What an `Environment=` line assigns, each apart at spaces and in quotes or not, as [`quoted`] writes it, with its
/// specifiers' `%` no longer doubled.
fn words(line: &str) -> Vec<String> {
    let (mut words, mut word, mut in_word) = (Vec::new(), String::new(), false);
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                in_word = true;
                while let Some(c) = chars.next() {
                    match c {
                        '"' => break,
                        '\\' => word.extend(chars.next()),
                        c => word.push(c),
                    }
                }
            }
            c if c.is_whitespace() => {
                if std::mem::take(&mut in_word) {
                    words.push(std::mem::take(&mut word));
                }
            }
            c => {
                in_word = true;
                word.push(c);
            }
        }
    }
    if in_word {
        words.push(word);
    }
    words.into_iter().map(|word| word.replace("%%", "%")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::escaping;

    #[test]
    fn a_systemd_unit_runs_the_hub_as_its_user_and_stops_only_the_hub() {
        let unit = systemd_unit(&escaping());

        assert!(unit.contains("\nUser=agent\n"), "{unit}");
        let program = "\"/Users/a & b/Library/Application Support/roundhouse/service/current/roundhoused\"";
        assert!(unit.contains(&format!("\nExecStart={program} \"hub\" \"--service\"\n")), "{unit}");
        assert!(unit.contains("\nEnvironment=\"PATH=/usr/bin:/opt/100%%\\\"x\\\"\"\n"), "{unit}");
        assert!(unit.contains("\nRestart=on-failure\n"), "{unit}");
        assert!(unit.contains("\nKillMode=process\n"), "{unit}");
    }

    /// As systemd reads it, from a line that assigns several, with its value in quotes or not.
    #[test]
    fn a_unit_gives_its_hub_the_data_directory_it_assigns_last() {
        let unit =
            "[Service]\nEnvironment=HOME=/h ROUNDHOUSE_HOME=/first\nEnvironment=\"ROUNDHOUSE_HOME=/a b/100%%\"\n";

        let data_dir = data_dir(unit.as_bytes()).unwrap();

        assert_eq!(data_dir, Some(PathBuf::from("/a b/100%")));
        assert_eq!(super::data_dir(b"[Service]\nEnvironment=\"HOME=/h\"\n").unwrap(), None);
    }
}
