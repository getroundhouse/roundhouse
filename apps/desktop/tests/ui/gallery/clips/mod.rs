//! Clips are to watch, not to check, so each is a test that's run by name, as `docs/reference/commands.md` says. Each
//! goes in `.context/clips/<name>/` at the repo's root.

#![cfg(test)]

mod chat;
mod finding;
mod folder;
mod pointer;
mod station;
mod video;
