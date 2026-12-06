#![cfg(test)]

//! `roundhouse` as it's run, for what it takes from the environment it's run in.

use std::path::Path;

use process::testing::WholeEnvironment;

/// What the program says as it fails, run by someone with no home named in their environment.
fn refused_with_no_home(arguments: &[&str]) -> String {
    let mut environment = WholeEnvironment::for_a_test(Path::new("unused"));
    environment.remove(protocol::paths::HOME_VAR).remove("LOCALAPPDATA");

    let output = environment.command(env!("CARGO_BIN_EXE_roundhouse")).args(arguments).output().unwrap();

    assert!(!output.status.success(), "{arguments:?} went ahead");
    String::from_utf8(output.stderr).unwrap()
}

/// A machine's service manager runs a script as root with no home named, and a hub is installed from one. Only
/// `hub install` is run here, and for a user no machine has, since run by an administrator `hub uninstall` would
/// remove a service.
#[spec_link::spec(
    "updates/installing-a-hub.md",
    "installing-asks-nothing-and-needs-no-terminal-so-a-script-can-install-a-hub-with-nobody-there"
)]
#[test]
fn a_command_for_another_s_hub_runs_where_its_caller_has_no_home_named() {
    let on_their_own_hub = refused_with_no_home(&["hub", "status"]);
    let for_another_s = refused_with_no_home(&["hub", "install", "--user", "no-user-of-this-machine"]);

    assert!(on_their_own_hub.contains("is not set"), "{on_their_own_hub}");
    assert!(for_another_s.starts_with("error: ") && !for_another_s.contains("is not set"), "{for_another_s}");
}
