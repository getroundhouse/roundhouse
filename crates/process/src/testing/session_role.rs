use std::ffi::OsString;

use crate::STARTS_IN_A_SESSION;

/// For a stand-in for the daemon: runs what the daemon's [`STARTS_IN_A_SESSION`] role runs, if that's how it was
/// started, and exits if that fails. Otherwise it returns.
pub fn start_in_session_if_asked() {
    let given: Vec<OsString> = std::env::args_os().skip(1).collect();
    let [role, separator, asked @ ..] = given.as_slice() else { return };
    if role != STARTS_IN_A_SESSION || separator != "--" {
        return;
    }
    eprintln!("{}", crate::exec_in_session(asked));
    std::process::exit(1);
}
