use std::error::Error;
use std::ffi::OsString;
use std::path::Path;
use std::process::ExitCode;

use clap::Parser as _;

use super::args::{Cli, Command};
use super::failed::Failed;
use crate::id::Id;
use crate::listed::Listed;
use crate::nearest::nearest;
use crate::outline::Checked;
use crate::outline::source::check;
use crate::render::{RenderError, inspect, render};
use crate::screens::Screens;

/// The program's `main`, given the boards its build found, the gallery's screens, which a board shows by name, and
/// the arguments it was run with. It says what it did on stdout, and what's wrong on stderr.
pub fn run(boards: &[Listed], screens: &Screens, args: impl IntoIterator<Item = OsString>) -> ExitCode {
    let repo = Repo { boards, screens };
    let done = match Cli::parse_from(args).command {
        Command::Render { board, out, only } => repo.rendered(&board, &out, only.as_ref()),
        Command::Check { board } => repo.checked(&board).map(|_| ()),
        Command::Inspect { board, only } => repo.inspected(&board, only.as_ref()),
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

/// What the program reads of the repo.
struct Repo<'a> {
    boards: &'a [Listed],
    screens: &'a Screens,
}

impl Repo<'_> {
    fn rendered(&self, name: &str, out: &Path, only: Option<&Id>) -> Result<(), Failed> {
        let (listed, board) = self.checked(name)?;
        let rendered = render(&board, only).map_err(|error| not_drawn(listed, error))?;
        rendered.image.save(out).map_err(|source| Failed::Write { out: out.to_path_buf(), source })?;
        for warning in &rendered.warnings {
            eprintln!("warning: {warning}");
        }
        if !rendered.warnings.is_empty() {
            eprintln!("`inspect` says where each element is");
        }
        let (width, height) = rendered.image.dimensions();
        println!("{} is {width} by {height} pixels", out.display());
        Ok(())
    }

    fn inspected(&self, name: &str, only: Option<&Id>) -> Result<(), Failed> {
        let (listed, board) = self.checked(name)?;
        print!("{}", inspect(&board, only).map_err(|error| not_drawn(listed, error))?);
        Ok(())
    }

    /// The board named `name`, once its file passes the source check and the board it makes passes the board's.
    fn checked(&self, name: &str) -> Result<(&Listed, Checked), Failed> {
        let Some(listed) = self.boards.iter().find(|listed| listed.name == name) else {
            let names: Vec<&'static str> = self.boards.iter().map(|listed| listed.name).collect();
            let nearest = nearest(name, names.iter().copied());
            return Err(Failed::NoSuchBoard { name: name.to_string(), nearest, boards: names });
        };
        let refused = |refusals| Failed::Refused { file: listed.file(), refusals };
        check(listed.source).map_err(refused)?;
        Ok((listed, Checked::new(listed.made, self.screens).map_err(refused)?))
    }
}

/// What's refused of a board as it's drawn names its file, as what its check refuses does.
fn not_drawn(listed: &Listed, error: RenderError) -> Failed {
    match error {
        RenderError::Refused(refusals) => Failed::Refused { file: listed.file(), refusals },
        RenderError::NotAMac
        | RenderError::Drawing(_)
        | RenderError::NoSuchElement(_)
        | RenderError::NotLaidOut
        | RenderError::TooBig { .. }
        | RenderError::NotFetched { .. }
        | RenderError::Unreadable { .. }
        | RenderError::Unsettled => Failed::Render(error),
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
