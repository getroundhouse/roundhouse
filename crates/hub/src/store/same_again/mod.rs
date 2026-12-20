//! A client takes only a copy with a newer revision, so a revision that moved for nothing would send every client a
//! record it has each time the hub hears the same again.

mod github;
mod hub;
mod proposals;
mod rule;
mod sessions;
mod workspaces;
