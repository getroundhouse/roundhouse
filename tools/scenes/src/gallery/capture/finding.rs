use std::time::Duration;

use desktop::workspace_pane::WorkspacePane;
use gpui_kit::point;
use gpui_kit::test::TestWindowExt as _;

use super::{Driver, selected_pane};
use crate::gallery::steps::Target;

impl Driver {
    #[expect(clippy::unwrap_used, reason = "a failed step invalidates the scene")]
    pub(super) fn open(&mut self, label: &'static str) {
        let id = self.find(Target::Label(label));
        // The middle can be a link. The leading icon always toggles the row.
        self.cx
            .update_window(self.handle, |_, window, cx| {
                let height = window.find(id.clone()).bounds().size.height;
                window.click_at(id, point(height / 2.0, height / 2.0), cx);
            })
            .unwrap();
        self.update_pane(|pane, cx| {
            if let Some(chat) = pane.transcript() {
                chat.update(cx, |chat, cx| {
                    chat.list().go_to_latest();
                    cx.notify();
                });
            }
        });
        self.move_away();
    }

    #[expect(clippy::expect_used, reason = "a failed step invalidates the scene")]
    pub(super) fn open_provider(&mut self, label: &str) {
        let id = self.cx.update(|cx| {
            let providers = self.view.read(cx).records().providers();
            providers.iter().find(|p| p.label() == label).expect("the gallery provider").name.clone()
        });
        self.click(format!("provider-{id}"));
    }

    #[expect(clippy::expect_used, reason = "a failed step invalidates the scene")]
    pub(super) fn open_build_actions(&mut self) {
        let hub = self.live_hub.as_ref().expect("a screen on a hub");
        let projects = hub.projects();
        let image = projects[0]
            .images
            .iter()
            .find(|b| b.state == protocol::model::ImageState::Available)
            .expect("a previous image");
        self.click(format!("build-actions-{}", image.id));
    }

    /// Finds in the chat showing, or in the file's lines or a diff's while the file tab shows them.
    #[expect(clippy::unwrap_used, reason = "a failed step invalidates the scene")]
    pub(super) fn find_text(&mut self, query: &str) {
        let find = Box::new(desktop::Find);
        self.cx.update_window(self.handle, |_, window, cx| window.dispatch_action(find, cx)).unwrap();
        self.enter_text(query);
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
