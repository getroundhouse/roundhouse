use std::fmt::Write as _;
use std::io;
use std::path::PathBuf;

use protocol::paths::ENV_HOME;

use super::{ARGUMENTS, Served, Service};

pub const UNIT: &str = "roundhouse-hub.service";
pub const UNIT_FILE: &str = "/etc/systemd/system/roundhouse-hub.service";

/// `KillMode=process` stops only the hub with the service, since systemd otherwise stops every process the service
/// started, its workers and their agents too.
pub fn systemd_unit(service: &Service) -> String {
    let mut environment = String::new();
    for (name, value) in &service.environment {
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

/// For a setting systemd splits at spaces.
fn quoted(text: &str) -> String {
    format!("\"{}\"", unquoted(text).replace('\\', "\\\\").replace('"', "\\\""))
}

/// systemd takes a value as it is to the end of its line, but for its specifiers, which start with `%`.
fn unquoted(text: &str) -> String {
    text.replace('%', "%%")
}

/// A later assignment counts over an earlier one, as with systemd.
pub(super) fn served(text: &[u8]) -> io::Result<Option<Served>> {
    let text = std::str::from_utf8(text).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let settings = |name: &'static str| text.lines().filter_map(move |line| line.trim().strip_prefix(name));
    let assignments = settings("Environment=").flat_map(words);
    let mut data_dir = assignments.filter_map(|word| word.strip_prefix(ENV_HOME)?.strip_prefix('=').map(str::to_owned));
    let user = settings("User=").next_back().map(|user| user.replace("%%", "%"));
    Ok(data_dir.next_back().map(|data_dir| Served { data_dir: PathBuf::from(data_dir), user }))
}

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

    #[spec_link::spec(
        "updates/no-hub.md",
        "a-hub-installed-as-a-service-that-someone-has-stopped-stays-stopped-and-the-app-starts-no-hub-in-its-place"
    )]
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

    /// It reads one from a line that assigns several, and a value in quotes.
    #[test]
    fn a_unit_gives_its_hub_the_data_directory_it_assigns_last() {
        let unit =
            "[Service]\nEnvironment=HOME=/h ROUNDHOUSE_HOME=/first\nEnvironment=\"ROUNDHOUSE_HOME=/a b/100%%\"\n";

        let served = served(unit.as_bytes()).unwrap();

        assert_eq!(served, Some(Served { data_dir: PathBuf::from("/a b/100%"), user: None }));
        assert_eq!(super::served(b"[Service]\nEnvironment=\"HOME=/h\"\n").unwrap(), None);
    }
}
