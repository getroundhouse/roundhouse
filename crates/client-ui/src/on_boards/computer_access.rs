//! Settings' Computer access page as each board shows it.

use gpui_kit::component::v_flex;
use gpui_kit::{IntoElement as _, ParentElement as _, Styled as _};
use look::on_boards::Undecided;
use look::{BarSize, Space, Type, Typeset as _};

use crate::computer_access::{self as page, allowed_hub};

#[derive(Clone, Copy)]
pub enum ComputerAccess {
    NoHubs,
    Off,
    Studio,
}

pub fn computer_access(state: ComputerAccess) -> Undecided {
    Undecided::new(move |window, cx| {
        let studio = matches!(state, ComputerAccess::Studio);
        let hubs = match state {
            ComputerAccess::NoHubs => Vec::new(),
            ComputerAccess::Off | ComputerAccess::Studio => {
                vec![allowed_hub("studio", "Mac Studio", studio), allowed_hub("build", "Build server", false)]
            }
        };
        let local = allowed_hub("local", "This Mac’s hub", false).here();
        let shown = page::ComputerAccess { computer: "MacBook Pro".into(), local, saved: hubs };
        v_flex()
            .w_full()
            .px(Space::XXLarge)
            .pt(BarSize::Regular.height(window) + Space::Large.size())
            .typeset(Type::Body, window)
            .text_color(look::colors(cx).text)
            .child(shown.draw(window, cx))
            .into_any_element()
    })
}
