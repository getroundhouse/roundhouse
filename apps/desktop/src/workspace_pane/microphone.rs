use gpui_kit::{Context, Window};

use super::WorkspacePane;
use super::composer::Slot;
pub use crate::dictating::{HIDE, MICROPHONE, TURN_ON};

impl WorkspacePane {
    pub(super) fn microphone(&self, window: &Window, cx: &mut Context<Self>) -> Option<Slot> {
        let mic = crate::dictating::microphone(&self.composer.dictation, cx)?;
        let picker = crate::dictating::INPUTS.on_button(mic, window);
        Some(Slot::holding(picker, window))
    }
}
