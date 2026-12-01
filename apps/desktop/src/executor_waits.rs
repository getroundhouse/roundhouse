use std::fmt::Display;
use std::time::Duration;

use gpui_kit::TestAppContext;

/// Panics with `failure` once `limit` has passed, as [`waiting::thread::until`] does.
#[track_caller]
pub(crate) fn until(
    cx: &mut TestAppContext,
    limit: Duration,
    failure: impl Display,
    mut done: impl FnMut(&mut TestAppContext) -> bool,
) {
    waiting::thread::until(limit, failure, || {
        done(cx) || {
            cx.run_until_parked();
            false
        }
    });
}
