use std::io;
use std::time::Duration;

pub(super) const NO_HUB: &str = "There's no hub to ask.";

pub(super) const NO_PAGE: &str = "Couldn't sign in: its page has an address Roundhouse doesn't open.";

pub(super) fn couldnt_listen(e: &io::Error) -> String {
    format!("Couldn't listen for your browser: {e}")
}

pub(super) fn timed_out(waited: Duration) -> String {
    format!("It wasn't approved within {} minutes, so the sign-in ended.", waited.as_secs() / 60)
}
