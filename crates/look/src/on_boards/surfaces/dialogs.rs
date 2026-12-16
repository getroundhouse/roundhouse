use gpui_kit::component::input::InputState;
use gpui_kit::{AppContext as _, ParentElement as _, Styled as _};

use super::super::Undecided;
use super::palette::Surfaces;
use crate::{ButtonKind, ControlSize, DialogWidth, FieldKind, button, colors, dialog, field, shown_dialog};

pub fn dialog_sample(width: DialogWidth) -> Undecided {
    Undecided::new(move |window, cx| {
        let surfaces = Surfaces::from(colors(cx));
        let cancel = button("cancel", ButtonKind::Edged, ControlSize::Large, "Cancel");
        let confirm = |title| surfaces.primary(button("confirm", ButtonKind::Main, ControlSize::Large, title));
        let example = match width {
            DialogWidth::Small => dialog("Archive workspace?")
                .lead("You can restore it from Home.")
                .closes(cancel)
                .confirms(confirm("Archive")),
            DialogWidth::Regular => {
                let text = cx.new(|cx| InputState::new(window, cx).default_value("Show PR state in the sidebar"));
                let name = field("name", &text, FieldKind::Boxed, ControlSize::Large);
                let name = surfaces.boxed(name, window, cx).border_color(surfaces.field_focus);
                dialog("Rename workspace").child(name).closes(cancel).confirms(confirm("Rename"))
            }
            DialogWidth::Wide => dialog("Quit with an unsent message?")
                .lead("The message in this chat hasn’t been sent.")
                .careful()
                .closes(cancel)
                .confirms(button("quit", ButtonKind::Removes, ControlSize::Large, "Quit")),
        };
        shown_dialog(example.width(width), window, cx)
    })
}
