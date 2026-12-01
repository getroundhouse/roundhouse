use std::time::Duration;

use gpui_kit::{Context, IntoElement, Render, TestAppContext, Window};

/// Leaves room under the 10 s CI fails a test at.
pub(super) const SOON: Duration = Duration::from_secs(5);

pub(super) struct Blank;

impl Render for Blank {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        gpui_kit::Empty
    }
}

pub(super) fn until(cx: &mut TestAppContext, what: &str, done: impl FnMut(&mut TestAppContext) -> bool) {
    crate::executor_waits::until(cx, SOON, format!("timed out waiting for {what}"), done);
}
