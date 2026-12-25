//! Builds the guide, `docs/guide`, as the pages the site serves under `/docs/`. `tools/guide/README.md` says how the
//! guide is written, and how it's published.

#![warn(clippy::wildcard_enum_match_arm)]

mod build;
mod contents;
mod draw;
mod error;
mod links;
mod page;
mod picture;
mod shell;
mod slug;
mod source;

pub use build::{Built, build, lfs_include};
pub use error::{Error, NotDrawn};
pub use page::PagePath;
pub use source::{RepoPath, Source};
