//! The strip that floats near another app's field while it's dictated into, as `chats.md` has it, over the pane's
//! colour, since it's a window of its own and the app it floats over is drawn by nobody here.

#![cfg(test)]

use std::sync::Arc;

use dictation_ui::Strip;
use gpui_kit::{
    AppContext as _, Context, Entity, IntoElement, ParentElement as _, PlatformTextSystem, Render, Styled as _, Window,
    div, px, size,
};

use super::capture::Picture;
use super::headless;

/// Its image's name, in `docs/spec/screens/`.
pub(crate) const NAME: &str = "dictation-elsewhere";
/// The spec's file that shows it.
pub(crate) const SPEC: &str = "chats.md";

/// What's heard, longer than the strip shows, so it shows its end.
const HEARD: &str =
    "Can we move the standup to Thursday this week, and keep the notes in the shared doc so everyone sees them";

struct OverAnApp(Entity<Strip>);

impl Render for OverAnApp {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().bg(look::colors(cx).pane).child(self.0.clone())
    }
}

pub(crate) fn draw(text_system: &Arc<dyn PlatformTextSystem>) -> Picture {
    let mut cx = headless::app(text_system);
    headless::draw(&mut cx, size(px(412.), px(80.)), |cx| OverAnApp(cx.new(|cx| Strip::still(HEARD, cx))))
}
