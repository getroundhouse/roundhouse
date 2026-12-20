//! A board written in Rust, as an outline: each line is one of the board's parts, a function named for what it is, and
//! what a part holds is the array in `.of([…])`, so the file's indentation is the board's tree. A real component is
//! drawn with `frame(…)` or `holder(…)`. A `scene(…)` draws the app from made-up data.

mod assemble;
mod checked;
mod each;
mod frame;
mod layout;
mod methods;
mod part;
mod parts;
pub mod source;

#[cfg(test)]
mod each_tests;
#[cfg(test)]
mod tests;

pub use checked::Checked;
pub use each::{Named, Variant, each, variants};
pub use frame::{frame, holder};
pub use layout::{PartSize, Shape, across, grid, icon, mark, mark_sizes, panel, shape, stack, text, words};
pub use part::Part;
pub use parts::{
    Board, board, cost, decided, explained, note, option, part, question, rail, recommend, reuse, says, scene, section,
};
pub use source::Code;
