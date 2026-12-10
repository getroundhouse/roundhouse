//! A foundation's values, drawn from what `look` holds as the board is drawn, so a board that shows them can't say
//! other than the code does and nothing is written twice. A board names one as `frame("greys", values::greys())`.
//! Each is drawn at the reach the process has chosen, with what's written beside it for that reach.

mod code_lines;
mod colours;
mod controls;
mod corners;
mod every;
mod heights;
mod icons;
mod kinds_of_text;
mod made_colours;
mod motions;
mod spaces;
mod strengths;
mod table;

pub use every::{
    CodeLineSpacings, Colours, Controls, Corners, Greys, Heights, Icons, KindsOfText, MadeColours, Motions, Spaces,
    Strengths, code_lines, colours, controls, corners, greys, heights, icons, kinds_of_text, made_colours, motions,
    spaces, strengths,
};
