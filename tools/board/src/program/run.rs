use std::error::Error;
use std::ffi::OsString;
use std::process::ExitCode;

use clap::Parser as _;

use super::args::{Cli, Command};
use super::commands::Repo;
use super::failed::Failed;
use crate::listed::Listed;
use crate::screens::Screens;

/// The program's `main`, given the boards its build found, the gallery's screens, which a board shows by name, and
/// the arguments it was run with. It says what it did on stdout, and what's wrong on stderr.
pub fn run(boards: &[Listed], screens: &Screens, args: impl IntoIterator<Item = OsString>) -> ExitCode {
    let repo = Repo { boards, screens };
    let done = match Cli::parse_from(args).command {
        Command::Check { board } => repo.checked(&board).map(|_| ()),
        Command::Outline { board, only } => repo.outlined(&board, only.as_ref()),
        Command::Look { board, id, out } => repo.looked(&board, &id, &out),
        Command::Overview { board, out } => repo.overviewed(&board, &out),
        Command::Compare { board, ids, out } => repo.compared(&board, &ids, &out),
        Command::Handheld { board, id } => repo.at_a_handheld(&board, &id),
        Command::Render { board, out, only } => repo.rendered(&board, &out, only.as_ref()),
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(Failed::Refused { file, refusals }) => {
            for refusal in &refusals {
                eprintln!("{}", refusal.in_file(&file));
            }
            ExitCode::FAILURE
        }
        Err(failed) => {
            eprintln!("error: {}", with_causes(&failed));
            ExitCode::FAILURE
        }
    }
}

/// The error and what it came from, as one line.
fn with_causes(error: &dyn Error) -> String {
    let mut said = error.to_string();
    let mut source = error.source();
    while let Some(cause) = source {
        said.push_str(": ");
        said.push_str(&cause.to_string());
        source = cause.source();
    }
    said
}
