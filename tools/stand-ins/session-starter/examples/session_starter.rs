//! Starts a program on its PTY as the daemon's `start-in-session` role does, so a test of the worker, which has no daemon
//! to run, can open a terminal.

const ASKED_SOMETHING_ELSE: i32 = 9;

fn main() {
    process::testing::start_in_session_if_asked();
    std::process::exit(ASKED_SOMETHING_ELSE);
}
