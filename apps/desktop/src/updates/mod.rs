//! This is the one module that knows about Velopack, so replacing it touches nothing else. A build Velopack didn't
//! install, such as `cargo run` or `tools/install.sh`, doesn't update.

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
#[cfg(test)]
use update_feed::UpdateFeedKey;
#[cfg(test)]
use velopack::UpdateManager;

#[cfg(test)]
mod tests;

mod updater;

pub(crate) use source::Heard;
#[cfg(test)]
pub(crate) use updater::{answered, checking, installs, problem_shown};
#[cfg(test)]
use updater::{apply, keep_looking, keep_up_to_date, newest, options};
pub use updater::{check_now, run_hooks, start};
pub(crate) use updater::{keep, keep_without_the_hub, observe, own_update, ready, restart_to_update, said};
#[cfg(any(test, feature = "testing"))]
pub use updater::{show_checking, show_download, show_problem, show_ready, show_up_to_date};
