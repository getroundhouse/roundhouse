//! Waits by the system's clock, which a test can't move as it does GPUI's, so a test can be given shorter ones.

use std::time::Duration;

use gpui_kit::{App, Global};
use protocol::client::tool_sign_ins::SIGN_IN_WAITS;

#[derive(Clone, Copy, Debug)]
pub struct Timers {
    /// The longest quitting, or restarting to update, waits for what's on its way to the hub and for what the app keeps on
    /// this device to be saved.
    pub keeping: Duration,
    pub github_sends_back: Duration,
    pub tool_sign_in_sends_back: Duration,
}

impl Global for Timers {}

impl Timers {
    pub const DEFAULT: Self = Self {
        // GPUI gives the app's own wait as it quits a tenth of this. *Unconfirmed.*
        keeping: Duration::from_secs(2),
        // Time to sign in to GitHub and look over the form, but not so long that a page left open stays a way in.
        // *Unconfirmed.*
        github_sends_back: Duration::from_mins(30),
        // As long as the hub has a sign-in wait.
        tool_sign_in_sends_back: SIGN_IN_WAITS,
    };

    pub(crate) fn of(cx: &App) -> Self {
        cx.try_global::<Self>().copied().unwrap_or(Self::DEFAULT)
    }
}
