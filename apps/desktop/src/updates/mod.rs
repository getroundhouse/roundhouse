//! This is the one module that knows about Velopack, so replacing it touches nothing else. A build Velopack didn't
//! install, such as `cargo run`, doesn't update.

mod answer;
mod location;
mod problem;
mod report;
#[cfg(test)]
mod signing;
mod source;

#[cfg(test)]
use std::time::Duration;

pub(crate) use answer::{Answer, OwnUpdate};
#[cfg(test)]
use gpui_kit::Context;
#[cfg(test)]
use problem::OutOfReach;
pub(crate) use problem::Said;
use problem::problem;
pub use problem::{Kind, Problem, Refusal, Step};
pub use report::Download;
use report::Report;
#[cfg(test)]
use source::{SignedSource, ToKeep};
#[cfg(any(test, feature = "testing"))]
pub use update_feed::Channel;
#[cfg(test)]
use update_feed::UpdateFeedKey;
#[cfg(test)]
use velopack::UpdateManager;

#[cfg(test)]
mod tests;

mod updater;
mod worker;

pub(crate) use source::Heard;
pub use updater::{HUB_ONLY, check_now, run_hooks, start};
pub(crate) use updater::{
    Relaunch, ahead_of_stable, channel, checked_at, clear_ready, install, installs, keep, keep_without_the_hub,
    observe, own_update, problem_shown, ready, said, switch_channel,
};
#[cfg(test)]
pub(crate) use updater::{answered, checking};
#[cfg(test)]
use updater::{apply, keep_up_to_date, options};
#[cfg(any(test, feature = "testing"))]
pub use updater::{show_channel, show_checking, show_download, show_problem, show_ready, show_up_to_date};
