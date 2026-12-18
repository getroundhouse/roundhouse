use test_hub::TestHub;

use super::{Driver, selected_pane};

impl Driver {
    #[expect(clippy::expect_used, clippy::unwrap_used, reason = "a failed step invalidates the scene")]
    pub(super) fn proposal_revised(&mut self, revise: fn(&TestHub)) {
        let before = self.cx.update(|cx| {
            let pane = selected_pane(self.view.read(cx)).unwrap();
            let view = pane.read(cx).proposal_tab_view().unwrap();
            view.read(cx).proposal().current.number
        });
        revise(self.live_hub.as_ref().expect("a screen on a hub"));
        self.wait("the revised proposal to reach the proposal tab", |view, cx| {
            selected_pane(view).and_then(|pane| pane.read(cx).proposal_tab_view()).is_some_and(|tab| {
                let tab = tab.read(cx);
                tab.proposal().current.number > before || tab.held_back().is_some_and(|n| n > before)
            })
        });
    }
}
