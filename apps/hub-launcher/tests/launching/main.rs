#![cfg(test)]
#![cfg(unix)]

//! On a Mac each runs on the launcher that ships too, which no build makes again.

use std::path::Path;
use std::process::{Child, Command, Output, Stdio};

use process::own_group;
use process::testing::{WholeEnvironment, write_program};

const BUILT: &str = env!("CARGO_BIN_EXE_roundhouse-hub-launcher");
const SHIPPED: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tools/package/hub-launcher");

fn each_launcher() -> impl Iterator<Item = &'static str> {
    let runs_here = cfg!(all(target_os = "macos", target_arch = "aarch64"));
    std::iter::once(BUILT).chain(runs_here.then_some(SHIPPED))
}

/// Leads its own group, as launchd has it.
fn launched(launcher: &str, home: &Path, asked: &[&str]) -> Child {
    let mut command: Command = WholeEnvironment::for_a_test(home).command(launcher);
    own_group(&mut command);
    command.args(asked).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap()
}

fn ended(mut launcher: Child) -> Output {
    waiting::thread::wait("the launcher to exit", || launcher.try_wait().unwrap().is_some());
    launcher.wait_with_output().unwrap()
}

#[test]
fn it_runs_the_program_from_the_home_directory_with_its_arguments_and_exits_as_it_does() {
    let home = tempfile::tempdir().unwrap();
    write_program(&home.path().join("hub"), "#!/bin/sh\nprintf '%s|' \"$HOME\" \"$@\"\nexit 75\n").unwrap();
    let whole = home.path().join("hub");

    for launcher in each_launcher() {
        for program in ["hub", whole.to_str().unwrap()] {
            let output = ended(launched(launcher, home.path(), &[program, "hub", "two words"]));

            assert_eq!(output.status.code(), Some(75), "{launcher}: {output:?}");
            let said = String::from_utf8(output.stdout).unwrap();
            assert_eq!(said, format!("{}|hub|two words|", home.path().display()), "{launcher}");
        }
    }
}

#[test]
fn a_request_to_stop_reaches_the_program_which_shares_its_group() {
    let home = tempfile::tempdir().unwrap();
    let ready = home.path().join("ready");
    let program = "#!/bin/sh\ntrap 'exit 7' TERM\nps -o pgid= -p $$ > \"$1.partial\"\nmv \"$1.partial\" \"$1\"\n\
                   while :; do sleep 0.05; done\n";
    write_program(&home.path().join("hub"), program).unwrap();

    for launcher in each_launcher() {
        let launcher_runs = launched(launcher, home.path(), &["hub", ready.to_str().unwrap()]);
        waiting::thread::wait("the program to start", || ready.exists());
        let group = std::fs::read_to_string(&ready).unwrap();
        std::fs::remove_file(&ready).unwrap();
        let pid = libc::pid_t::try_from(launcher_runs.id()).unwrap();
        // SAFETY: kill(2) takes any PID and signal, and this one is this test's child.
        unsafe { libc::kill(pid, libc::SIGTERM) };

        assert_eq!(ended(launcher_runs).status.code(), Some(7), "{launcher}");
        assert_eq!(group.trim(), pid.to_string(), "{launcher}");
    }
}

/// So launchd starts a service's hub again after either.
#[test]
fn it_fails_when_the_program_is_killed_or_isnt_there() {
    let home = tempfile::tempdir().unwrap();
    write_program(&home.path().join("hub"), "#!/bin/sh\nkill -KILL $$\n").unwrap();

    for launcher in each_launcher() {
        let killed = ended(launched(launcher, home.path(), &["hub"]));
        let missing = ended(launched(launcher, home.path(), &["another"]));

        assert_eq!(killed.status.code(), Some(128 + 9), "{launcher}");
        assert_eq!(missing.status.code(), Some(1), "{launcher}");
        let said = String::from_utf8(missing.stderr).unwrap();
        assert!(said.contains(&home.path().join("another").display().to_string()), "{launcher}: {said}");
    }
}
