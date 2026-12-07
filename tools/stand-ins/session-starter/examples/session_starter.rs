//! Stands in for the daemon in its `start-in-session` role, which a test's own program doesn't have. A test of the
//! worker, which runs inside the test's program, starts a terminal's shell through it, and a test of a client whose
//! daemon is a script starts the hub through it.

const ASKED_SOMETHING_ELSE: i32 = 9;

fn main() {
    process::testing::start_in_session_if_asked();
    std::process::exit(ASKED_SOMETHING_ELSE);
}
