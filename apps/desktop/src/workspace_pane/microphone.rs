use gpui_kit::{Context, Window};

use super::WorkspacePane;
use super::composer::Slot;
pub use crate::dictating::{HIDE, MICROPHONE, TURN_ON};

impl WorkspacePane {
    pub(super) fn microphone(&self, window: &Window, cx: &mut Context<Self>) -> Option<Slot> {
        crate::dictating::microphone(&self.composer.dictation, cx).map(|microphone| Slot::holding(microphone, window))
    }
}
