//! A board as a tree of its elements, for an agent to read before it looks at any picture: what each is, its ID, and
//! where it's laid out, with what looks wrong set under the element it's about.

use std::fmt::Write as _;

use super::laid::{Laid, measured_elements, points};
use super::warnings::warnings;
use crate::model::{Address, Board};

/// A line for the board, then one for each element, indented as it's held: what it is, its ID, a few of its words,
/// then its left, top, width and height in points from the board's top left. Under an element, a line that starts `!`
/// says what looks wrong with it. With `only`, the lines are that element's and those of what it holds.
pub(super) fn outlined(board: &Board, laid: &Laid, only: Option<&Address>) -> String {
    let drawn = laid.drawn;
    let found = warnings(board, laid, only.map_or(&[], std::slice::from_ref));
    let mut said = String::new();
    if only.is_none() {
        let (width, height) = (points(drawn.size.width), points(drawn.size.height));
        let _ = writeln!(said, "board \"{}\"  0, 0, {width} × {height}", board.title);
    }
    // The board's line is the least indented, and what's straight in the board, one step from it, comes next.
    let top = only.map_or(0, |only| only.0.len());
    for (address, label, bounds) in measured_elements(board, laid) {
        if only.is_some_and(|only| !only.holds(&address)) {
            continue;
        }
        let indent = "  ".repeat(address.0.len() - top);
        let at = match bounds {
            Some(bounds) => format!(
                "{}, {}, {} × {}",
                points(bounds.left() - drawn.left()),
                points(bounds.top() - drawn.top()),
                points(bounds.size.width),
                points(bounds.size.height)
            ),
            None => "inside its component".to_string(),
        };
        let _ = writeln!(said, "{indent}{label}  {at}");
        for warning in found.iter().filter(|warning| warning.about == address) {
            let _ = writeln!(said, "{indent}  ! {}", warning.what);
        }
    }
    said
}
