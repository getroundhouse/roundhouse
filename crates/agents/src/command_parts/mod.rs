//! What a command does, read from its own words. It's [`CommandPart::Other`] wherever it does more than print, list or
//! search, or this can't tell, so its parts never say it does less than it does.
//!
//! Codex's own reading of its commands isn't used, since it leaves out what a command does beyond what Codex shows, as
//! "What a command does" in `docs/reference/codex-cli.md` says.

mod command;
mod flags;
mod programs;
#[cfg(test)]
mod tests;
mod words;

pub(crate) use command::of;
