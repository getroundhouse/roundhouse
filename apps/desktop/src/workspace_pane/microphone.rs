use gpui_kit::Context;

use super::WorkspacePane;
use super::composer::Slot;
pub use crate::dictating::{HIDE, MICROPHONE, TURN_ON};

impl WorkspacePane {
    pub(super) fn microphone(&self, cx: &mut Context<Self>) -> Option<Slot> {
        crate::dictating::microphone(&self.dictation, cx).map(Slot::holding)
    }
}
