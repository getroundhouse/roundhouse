//! Prints its environment as the daemon's `print-environment` role does, so a hub's test can run it from a login
//! shell without building the daemon.
#![expect(clippy::unwrap_used, reason = "a test program whose failure must fail its caller")]

const ASKED_SOMETHING_ELSE: i32 = 9;

fn main() {
    if std::env::args().nth(1).as_deref() != Some(process::PRINTS_ENVIRONMENT) {
        std::process::exit(ASKED_SOMETHING_ELSE);
    }
    process::print_environment(std::env::vars_os(), &mut std::io::stdout().lock()).unwrap();
}
