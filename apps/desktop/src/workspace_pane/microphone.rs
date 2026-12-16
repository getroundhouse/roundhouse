use gpui_kit::{Context, InteractiveElement as _, IntoElement as _, ParentElement as _, Window, div};
use look::RightClickMenu as _;

use super::WorkspacePane;
use super::composer::Slot;
pub use crate::dictating::{HIDE, MICROPHONE, TURN_ON};

impl WorkspacePane {
    pub(super) fn microphone(&self, window: &Window, cx: &mut Context<Self>) -> Option<Slot> {
        let mic = crate::dictating::microphone(&self.composer.dictation, cx)?;
        let picker = div().id("pick-input").child(mic).right_click_menu(
            |menu, window, cx| crate::dictating::inputs::menu(menu.label("Microphone"), window, cx),
            window,
        );
        Some(Slot::holding(picker.into_any_element(), window))
    }
}
