use gpui_kit::assets::IconName;
use gpui_kit::component::v_flex;
use gpui_kit::{IntoElement as _, ParentElement as _, Styled as _, div};
use look::on_boards::Undecided;
use look::{Space, Type, Typeset as _};

use crate::call_line;

#[derive(Clone, Copy)]
pub enum Handoff {
    BeforeSending,
    Answered,
    BackInPlanMode,
}

pub fn agent_change(stage: Handoff) -> Undecided {
    Undecided::new(move |window, cx| {
        let chat = v_flex().w_full().typeset(Type::Body, window).gap(Space::Large);
        let plan = "Retry twice, after 1 second and 2 seconds. Keep the existing timeout.";
        let switched = crate::agent_change("Claude Code", "Codex", window, cx);
        match stage {
            Handoff::BeforeSending => chat.child(div().child(plan)).child(switched),
            Handoff::Answered => chat
                .child(div().child(plan))
                .child(switched)
                .child(super::chat::yours("Implement the retry plan above. Keep the existing timeout."))
                .child(call_line("changed", IconName::FilePen, "Edited").summary("retry.rs").counts(12, 1))
                .child(div().child("Both retries now share the original timeout. The timeout tests pass.")),
            Handoff::BackInPlanMode => chat.child(crate::agent_change("Codex", "Claude Code", window, cx)),
        }
        .into_any_element()
    })
}
