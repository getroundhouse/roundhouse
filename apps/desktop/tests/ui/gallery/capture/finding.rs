use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use desktop::workspace_pane::WorkspacePane;
use gpui_kit::PlatformTextSystem;
use gpui_kit::test::TestWindowExt as _;

use super::{Driver, open, selected_pane};
use crate::gallery::screens::FOCUS;
use crate::gallery::steps::Step;
use client_core::fake_hub::World;

impl Driver {
    /// Finds in the chat showing, or in the file's lines or a diff's while the file tab shows them.
    pub(super) fn find_text(&mut self, query: &str) {
        let find = Box::new(desktop::Find);
        self.cx.update_window(self.handle, |_, window, cx| window.dispatch_action(find, cx)).unwrap();
        self.frame();
        self.cx.update_window(self.handle, |_, window, cx| window.input(query, cx)).unwrap();
        // Longer than the chat's bar waits for typing to pause.
        self.cx.advance_clock(Duration::from_secs(1));
        self.wait("every match to be counted and the first shown", |view, cx| {
            let pane = selected_pane(view).map(|pane| pane.read(cx));
            let in_chat = pane.and_then(WorkspacePane::transcript).and_then(|t| t.read(cx).find_says());
            let in_lines = pane
                .and_then(|pane| pane.diff.as_ref()?.viewer.read(cx).lines_shown(cx))
                .and_then(|lines| lines.read(cx).find_says(cx));
            let in_diff = pane.and_then(|pane| pane.diff.as_ref()?.file.read(cx).find_says(cx));
            in_chat.or(in_lines).or(in_diff).is_some_and(|says| says.contains(" of ") && !says.ends_with('…'))
        });
    }
}

pub(crate) struct FoundBothWays {
    pub(crate) query: String,
    pub(crate) drawn: BTreeMap<String, usize>,
    pub(crate) counted: BTreeMap<String, usize>,
}

pub(crate) fn found_both_ways(
    world: fn() -> World,
    queries: &[&str],
    text_system: &Arc<dyn PlatformTextSystem>,
) -> Vec<FoundBothWays> {
    // What a text has of a query is the same however wide the window is.
    let (_dir, mut app) = open(Some(world), false, text_system);
    app.step(&Step::Select(FOCUS));
    let transcript = app.cx.update(|cx| selected_pane(app.view.read(cx)).and_then(|pane| pane.read(cx).transcript()));
    let transcript = transcript.expect("the chat");
    let found = queries
        .iter()
        .map(|query| {
            let (drawn, counted) = app
                .cx
                .update_window(app.handle, |_, window, cx| {
                    transcript.update(cx, |t, cx| t.found_both_ways(query, window, cx))
                })
                .unwrap();
            FoundBothWays { query: (*query).to_string(), drawn, counted }
        })
        .collect();
    app.close();
    found
}

pub(crate) fn copied_whole(
    world: fn() -> World,
    calls: &[&'static str],
    text_system: &Arc<dyn PlatformTextSystem>,
) -> String {
    let (_dir, mut app) = open(Some(world), false, text_system);
    app.step(&Step::Select(FOCUS));
    for label in calls {
        app.step(&Step::Open(label));
    }
    let transcript = app.cx.update(|cx| selected_pane(app.view.read(cx)).and_then(|pane| pane.read(cx).transcript()));
    let copied = app.cx.update(|cx| transcript.expect("the chat").read(cx).all_as_copied());
    app.close();
    copied
}
