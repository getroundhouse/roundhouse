//! A foundation's values, drawn from what `look` holds as the board is drawn, so a board that shows them can't say
//! other than the code does and nothing is written twice. A board names one as `frame("greys", values::greys())`.
//! Each is drawn at the reach where it's drawn, with what's written beside it for that reach.

mod code_lines;
mod colours;
mod controls;
mod corners;
mod every;
mod heights;
mod icons;
mod kinds_of_text;
mod made_colours;
mod markdown;
mod marks;
mod motions;
mod shadow;
mod spaces;
mod strengths;
mod table;
mod widths;

pub use every::{
    CodeLineSpacings, Colours, Controls, Corners, Curve, Durations, Greys, Heights, Icons, KindsOfText, Markdown,
    Marks, Shadow, Spaces, Strengths, TaskMarks, TextColours, Tints, Washes, Widths, code_lines, colours, controls,
    corners, curve, durations, greys, heights, icons, kinds_of_text, markdown, marks, shadow, spaces, strengths,
    task_marks, text_colours, tints, washes, widths,
};
