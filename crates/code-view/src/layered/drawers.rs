use std::rc::Rc;

use gpui_kit::{AnyElement, App, Pixels, Window};

/// The space for a row between lines, both when measuring it and when drawing it.
#[derive(Clone, Copy)]
pub struct RowSpace {
    /// The whole row, spanning both editors in a split view.
    pub width: Pixels,
    /// Where the text starts after the line numbers.
    pub gutter: Pixels,
}

pub type DrawRows = Rc<dyn Fn(u64, RowSpace, &mut Window, &mut App) -> AnyElement>;

/// Draws a control in the gutter of a line in view, by its side and its line, or nothing for a line that has none.
/// It's told whether it shows, which it does on the line the pointer is over and on each marked line, and is there to
/// be clicked on the others. Each side's are drawn in a separate namespace, so both sides' may have the same ids.
pub type LineControl = Rc<dyn Fn(usize, usize, bool, &mut Window, &mut App) -> Option<AnyElement>>;
