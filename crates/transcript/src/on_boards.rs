//! What's being designed and isn't decided, built as it would be, for boards only. Nothing but a board uses it, and a
//! board uses each piece of it, as the policy tests hold, so what's chosen moves out of here and the rest is deleted.

use look::on_boards::Undecided;

use crate::document::{BlockShape, ChangedBlock};
use crate::rows::EditPreview;

/// A changed block with a control's corner, and the smallest step of space above and below it, as F5's B has it.
pub fn block_as_a_control(block: ChangedBlock) -> Undecided {
    let shape = BlockShape { corner: look::Corner::Control.radius(), around: look::Space::XSmall.size() };
    Undecided::new(move |_, cx| block.drawn(shape, cx))
}

/// An edit's preview whose changed lines' bar is a quote's rule, as F5's A and B have it.
pub fn preview_with_a_quotes_rule(preview: EditPreview) -> Undecided {
    Undecided::new(move |window, cx| preview.drawn(look::QUOTE_RULE, window, cx))
}
