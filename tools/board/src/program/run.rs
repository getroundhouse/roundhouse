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
use crate::render::{inspect, render};

/// The program's `main`, given the boards its build found and the arguments it was run with. It says what it did on
/// stdout, and what's wrong on stderr.
pub fn run(boards: &[Listed], args: impl IntoIterator<Item = OsString>) -> ExitCode {
    let done = match Cli::parse_from(args).command {
        Command::Render { board, out, only } => rendered(boards, &board, &out, only.as_ref()),
        Command::Check { board } => checked(boards, &board).map(|_| ()),
        Command::Inspect { board, only } => inspected(boards, &board, only.as_ref()),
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

fn rendered(boards: &[Listed], name: &str, out: &Path, only: Option<&Id>) -> Result<(), Failed> {
    let rendered = render(checked(boards, name)?, only)?;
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

fn inspected(boards: &[Listed], name: &str, only: Option<&Id>) -> Result<(), Failed> {
    print!("{}", inspect(checked(boards, name)?, only)?);
    Ok(())
}

/// The board named `name`, once its file passes the source check and the board it makes passes the board's.
fn checked(boards: &[Listed], name: &str) -> Result<Checked, Failed> {
    let Some(listed) = boards.iter().find(|listed| listed.name == name) else {
        let names: Vec<&'static str> = boards.iter().map(|listed| listed.name).collect();
        let nearest = nearest(name, names.iter().copied());
        return Err(Failed::NoSuchBoard { name: name.to_string(), nearest, boards: names });
    };
    let refused = |refusals| Failed::Refused { file: listed.file(), refusals };
    check(listed.source).map_err(refused)?;
    Checked::new(listed.made).map_err(refused)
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
