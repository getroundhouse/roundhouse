use std::path::PathBuf;

use clap::{Parser, Subcommand};

use crate::id::Id;

#[derive(Parser)]
#[command(
    name = "boards",
    about = "Draws one of the boards in design/boards as the app draws it, whole or a part at a time, or says what's \
             wrong with it. A board is named by its folder and file in design/boards, without `.rs`, such as \
             `components/chip-kinds`, and a part by its ID. Pictures are PNGs, and every command but `check` needs a Mac"
)]
pub(super) struct Cli {
    #[command(subcommand)]
    pub(super) command: Command,
}

#[derive(Subcommand)]
pub(super) enum Command {
    /// Says what's wrong with the board, without drawing it.
    Check { board: String },
    /// Prints the board as a tree: each element, what it is, its ID and its left, top, width and height in points,
    /// and under it, after `!`, what looks wrong with it, such as words cut off or parts that overlap.
    Outline {
        board: String,
        /// Prints only the element with this ID and what it holds.
        #[arg(long)]
        only: Option<Id>,
    },
    /// Draws one element at its true size, two pixels to a point, where it is on the board, with a margin of what's
    /// round it.
    Look { board: String, id: Id, out: PathBuf },
    /// Draws the whole board small enough to read as one picture, with each section and question marked with its ID.
    Overview { board: String, out: PathBuf },
    /// Draws the elements named on one picture at one scale, each under its ID, as a question's options are judged.
    Compare {
        board: String,
        #[arg(required = true, num_args = 1..)]
        ids: Vec<Id>,
        out: PathBuf,
    },
    /// Writes one element's picture at a handheld's sizes to stdout, for a board that shows it beside a desk's. The
    /// program runs itself with this, since a process draws at one reach.
    #[command(hide = true)]
    Handheld { board: String, id: Id },
    /// Draws the whole board at two pixels to a point. Written over a picture, it says which elements' pixels
    /// changed, and writes the part that changed beside it, as `OUT.changed.png`.
    Render {
        board: String,
        out: PathBuf,
        /// Draws only the element with this ID, alone, at its own size.
        #[arg(long)]
        only: Option<Id>,
    },
}
