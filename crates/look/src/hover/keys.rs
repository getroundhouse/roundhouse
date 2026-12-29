use gpui_kit::{App, KeyBinding, actions};

actions!(hover_card, [TabOn, TabBack, DismissHint]);

pub(super) const HINT: &str = "ButtonHint";
pub(super) const KEY_CONTEXT: &str = "HoverCard";

/// The card is drawn after the rest of the window, so on their own they'd go past it to whatever comes after what it's
/// for.
pub fn bind_hover_card_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("escape", DismissHint, Some(HINT)),
        KeyBinding::new("tab", TabOn, Some(KEY_CONTEXT)),
        KeyBinding::new("shift-tab", TabBack, Some(KEY_CONTEXT)),
    ]);
}
