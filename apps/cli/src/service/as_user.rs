//! This build's `roundhouse` run as the hub's user, for what `hub install` needs of their hub and their data directory.
//! The installer runs as an administrator, and a client of the administrator's would list a key of root's with the
//! user's hub, and where the hub had no list yet would make it as root's, which the hub then can't read.

use std::fmt::Display;
use std::path::Path;
use std::process::Stdio;

use anyhow::Context;
use client_core::{Connection, ControlConnection, Introduction, hub_is_missing};
use protocol::client::HubStatus;
use protocol::client::switches::Switch;
use protocol::paths::Paths;

use super::service_user::ServiceUser;

pub(super) struct AsUser<'a> {
    pub(super) user: &'a ServiceUser,
    /// The `roundhouse` of the build being installed, from its copy in the system folder, which the user can run
    /// wherever the build was unpacked. Never the one a service already runs, which may be an older build's, without
    /// `hub running`.
    pub(super) program: &'a Path,
}

impl AsUser<'_> {
    /// Places this build where the user's own commands look for it.
    pub(super) fn place(&self) -> anyhow::Result<()> {
        self.run(&["hub", "place"]).map(drop)
    }

    /// `None` where no hub has the user's data directory.
    pub(super) fn running(&self) -> anyhow::Result<Option<HubStatus>> {
        read(&self.run(&["hub", "running"])?)
    }

    pub(super) fn stop_hub(&self) -> anyhow::Result<()> {
        self.run(&["hub", "stop"]).map(drop)
    }

    /// Whether the hub updates itself once asked to `on`, which is `None` where it doesn't read the update feed.
    pub(super) fn auto_update(&self, on: bool) -> anyhow::Result<Option<bool>> {
        let printed = self.run(&["hub", "auto-update", &on.to_string()])?;
        read_auto_update(&printed)
    }

    /// Returns what it printed. Where it failed, the error is its own words for why.
    fn run(&self, arguments: &[&str]) -> anyhow::Result<Vec<u8>> {
        let doing = || format!("running {} {} as {}", self.program.display(), arguments.join(" "), self.user.name);
        let output =
            self.user.command(self.program).args(arguments).stdin(Stdio::null()).output().with_context(doing)?;
        if !output.status.success() {
            return Err(anyhow::anyhow!(failure(&output.stderr, output.status))).with_context(doing);
        }
        Ok(output.stdout)
    }
}

/// `roundhouse hub running`, which prints what [`AsUser::running`] reads: the status of the hub that has this user's
/// data directory, or `null` where none is running.
pub(crate) fn print_running(paths: &Paths) -> anyhow::Result<()> {
    println!("{}", printed(running(paths)?.as_ref())?);
    Ok(())
}

fn running(paths: &Paths) -> anyhow::Result<Option<HubStatus>> {
    match local_hub::admin(paths) {
        Ok(hub) => Ok(Some(hub.status().context("reading the running hub's status")?)),
        Err(e) if hub_is_missing(&e) => Ok(None),
        Err(e) => Err(e).context("connecting to the running hub"),
    }
}

/// `roundhouse hub auto-update`, which prints what [`AsUser::auto_update`] reads.
pub(crate) fn print_auto_update(paths: &Paths, on: bool) -> anyhow::Result<()> {
    let cli = Introduction { control: ControlConnection::OnlyOnSix, .."cli".into() };
    let hub = local_hub::connect_local(paths, cli).context("connecting to the running hub")?;
    println!("{}", auto_update(&hub, on)?);
    Ok(())
}

fn auto_update(hub: &Connection, on: bool) -> anyhow::Result<String> {
    let saved = hub.set_switch(Switch::AutomaticUpdates, on).context("changing whether the hub updates itself")?;
    serde_json::to_string(&saved.map(|(value, _)| value)).context("writing whether the hub updates itself")
}

fn read_auto_update(printed: &[u8]) -> anyhow::Result<Option<bool>> {
    serde_json::from_slice(printed).context("reading what this build printed of whether the hub updates itself")
}

fn printed(running: Option<&HubStatus>) -> anyhow::Result<String> {
    serde_json::to_string(&running).context("writing the running hub's status")
}

fn read(printed: &[u8]) -> anyhow::Result<Option<HubStatus>> {
    serde_json::from_slice(printed).context("reading what this build printed of the running hub")
}

/// What the program said of why it failed, without what `main` put before it, or how it ended where it said nothing.
fn failure(stderr: &[u8], ended: impl Display) -> String {
    let said = String::from_utf8_lossy(stderr);
    match said.trim() {
        "" => format!("it ended with {ended}"),
        said => said.strip_prefix(crate::ERROR_PREFIX).unwrap_or(said).to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_update_reports_the_saved_preference_to_the_installer_or_null_without_a_feed() {
        use protocol::client::{ClientRequest, ClientResponse};
        use test_hub::{HubBuild, TestHub};

        let service = TestHub::builder().build_info(HubBuild::as_service()).build();
        let manual = TestHub::new();
        for (hub, available) in [(&service, true), (&manual, false)] {
            let six = hub.connect("cli").unwrap();
            let change = |client, on| {
                let printed = auto_update(client, on).unwrap();
                assert_eq!(read_auto_update(printed.as_bytes()).unwrap(), available.then_some(on));
                assert_eq!(hub.hub_settings().auto_update, Some(!available || on));
            };
            change(&six, false);
            assert_eq!(hub.asked().count("hub_configure"), 1);
            hub.wire().mask_switches();
            let seven = hub.connector_with_seven()(&"cli".into()).unwrap();
            change(&seven, true);
            change(&seven, false);
            assert_eq!(hub.asked().count("hub_configure"), 1);
        }

        // An older hub can accept the patch without knowing the field.
        let older = TestHub::new();
        let mut settings = older.hub_settings();
        settings.auto_update = None;
        older.wire().respond(
            |r| matches!(r, ClientRequest::HubConfigure(_)),
            move |_| Ok(ClientResponse::HubSettings(settings.clone())),
        );
        assert_eq!(auto_update(&older.connect("cli").unwrap(), true).unwrap(), "null");
    }

    fn status() -> HubStatus {
        let said = r#"{"pid":7,"hub_version":"0.1.9","protocol_version":6,"started_at_ms":1,"workers":0,
            "running_sessions":2,"clients":1,"started_by":"as_service"}"#;
        serde_json::from_str(said).unwrap()
    }

    #[test]
    fn what_hub_running_prints_is_read_as_the_hub_it_found_or_as_none() {
        let hub = status();

        // With the line's end, as it's printed.
        let line = |running| format!("{}\n", printed(running).unwrap());

        assert_eq!(read(line(Some(&hub)).as_bytes()).unwrap().as_ref(), Some(&hub));
        assert_eq!(line(None), "null\n");
        assert_eq!(read(line(None).as_bytes()).unwrap(), None);
        assert!(read(b"").is_err(), "a program that printed nothing hasn't said no hub is running");
    }

    #[test]
    fn a_failure_is_passed_on_in_the_program_s_own_words_without_a_second_error_mark() {
        assert_eq!(
            failure(b"error: connecting to the running hub: refused\n", "exit status: 1"),
            "connecting to the running hub: refused"
        );
        assert_eq!(failure(b"something a library printed\n", "exit status: 1"), "something a library printed");
        assert_eq!(failure(b"\n", "signal: 9 (SIGKILL)"), "it ended with signal: 9 (SIGKILL)");
    }

    #[cfg(unix)]
    const PRINTER: &str = env!("CARGO_BIN_FILE_ENVIRONMENT_PRINTER_environment_printer");

    /// The stand-in prints its environment when asked to, and ends without success, saying nothing, when asked
    /// anything else.
    #[cfg(unix)]
    #[test]
    fn a_program_s_output_is_returned_and_its_failure_names_what_was_run_and_as_whom() {
        let home = tempfile::tempdir().unwrap();
        let user = ServiceUser::of_this_test(home.path());
        let program = Path::new(PRINTER);
        let as_user = AsUser { user: &user, program };

        let printed = as_user.run(&[process::PRINTS_ENVIRONMENT]).unwrap();
        let refused = format!("{:#}", as_user.run(&["hub", "running"]).unwrap_err());

        assert!(process::printed_environment(&printed).is_some());
        let expected =
            format!("running {} hub running as {}: it ended with exit status: 9", program.display(), user.name);
        assert_eq!(refused, expected);
    }
}
