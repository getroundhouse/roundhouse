//! The mark beside the name.

use gpui_kit::component::h_flex;
use gpui_kit::{IntoElement, ParentElement as _, Styled as _, div};

use super::Undecided;
use crate::Work;
use crate::colors::colors;
use crate::mark::{Size, still};
use crate::typography::{Type, Typeset as _};

/// The mark beside the name, as the site has them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lockup {
    /// The mark in copper and the name in the text's colour, where the brand leads, as in the site's header.
    Full,
    /// The mark in the fan's grey and the name muted, where it signs off, as in the site's footer.
    Quiet,
}

/// The name's size and the room before it, as shares of the mark's width: a mark 26 wide has the name at 15, as the
/// site's header has them, and 8 after it, so the name is one of its capitals' height from the fan's widest dots, which
/// stop a point inside the mark's box.
const NAME: f32 = 15.0 / 26.0;
const BEFORE_NAME: f32 = 8.0 / 26.0;

/// The mark at rest beside the name, sized by the mark, so the two keep their proportions at any size.
pub fn lockup(lockup: Lockup) -> Undecided {
    Undecided::new(move |window, cx| {
        let colors = colors(cx);
        let (fan, name) = match lockup {
            Lockup::Full => (colors.brand, colors.text),
            Lockup::Quiet => (Work::NoPr.fan(colors), colors.text_muted),
        };
        let mark = Size::Row.width(window);
        h_flex()
            .gap(mark * BEFORE_NAME)
            .child(still(mark, fan))
            .child(div().typeset(Type::Heading, window).text_size(mark * NAME).text_color(name).child("Roundhouse"))
            .into_any_element()
    })
}
