//! The `boards` program: `check`, `outline`, `look`, `overview`, `compare` and `render`, each of one of the repo's
//! boards by its name.

mod args;
mod commands;
mod failed;
mod run;

pub use run::run;
