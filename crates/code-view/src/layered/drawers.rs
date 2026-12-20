use std::rc::Rc;

use gpui_kit::{AnyElement, App, Pixels, Window};

/// Draws the rows a host keeps between lines, by their key, filling the room it's given. It's told how wide the
/// gutter is, so what it draws there lines up with the numbers.
pub type DrawRows = Rc<dyn Fn(u64, Pixels, &mut Window, &mut App) -> AnyElement>;

/// Draws a control in the gutter of a line in view, by its side and its line, or nothing for a line that has none.
/// It's told whether it shows, which it does on the line the pointer is over and on each marked line, and is there to
/// be clicked on the others. Each side's are drawn in a separate namespace, so both sides' may have the same ids.
pub type LineControl = Rc<dyn Fn(usize, usize, bool, &mut Window, &mut App) -> Option<AnyElement>>;
