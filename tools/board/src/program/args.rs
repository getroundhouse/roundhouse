use std::path::PathBuf;

use clap::{Parser, Subcommand};

use crate::id::Id;

#[derive(Parser)]
#[command(
    name = "boards",
    about = "Draws one of the boards in design/boards as the app draws it, or says what's wrong with it"
)]
pub(super) struct Cli {
    #[command(subcommand)]
    pub(super) command: Command,
}

#[derive(Subcommand)]
pub(super) enum Command {
    /// Draws the board into a PNG at two pixels to a point, on a Mac, and warns of what looks wrong in its layout.
    Render {
        /// Its folder and file in design/boards, without `.rs`, such as `components/chip-kinds`.
        board: String,
        out: PathBuf,
        /// Draws only the element with this ID, at its own size.
        #[arg(long)]
        only: Option<Id>,
    },
    /// Says what's wrong with the board, without drawing it.
    Check { board: String },
    /// Lays the board out, on a Mac, and prints each element, what it is, its ID and its box in points, then what
    /// looks wrong, such as words cut off, parts that overlap or a note's line across another part.
    Inspect {
        board: String,
        /// Prints only the element with this ID and what it holds.
        #[arg(long)]
        only: Option<Id>,
    },
}
