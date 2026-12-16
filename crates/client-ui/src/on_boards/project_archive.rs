use gpui_kit::{AnyElement, App, IntoElement, RenderOnce, Window};
use look::Dialog;

pub use crate::project_archive::ArchivePrompt;

#[derive(IntoElement)]
struct Prompt {
    choice: ArchivePrompt,
    show: fn(Dialog, &Window, &App) -> AnyElement,
}

pub fn archive_prompt(choice: ArchivePrompt, show: fn(Dialog, &Window, &App) -> AnyElement) -> impl IntoElement {
    Prompt { choice, show }
}

impl RenderOnce for Prompt {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        (self.show)(self.choice.dialog("roundhouse", "northwind/signals"), window, cx)
    }
}
