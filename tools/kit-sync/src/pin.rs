//! The release of upstream's that the copy is pinned to, and what the copy keeps of it.

use std::fmt;

use serde::Deserialize;

use crate::files::CopyPath;

pub const UPSTREAM: &str = "https://github.com/longbridge/gpui-kit.git";

// renovate: datasource=github-tags depName=longbridge/gpui-kit
const RELEASE: &str = "v0.13.0";
/// The commit [`RELEASE`] tags. A tag can be moved, so a copy is made only from the commit it was checked to be.
const COMMIT: &str = "24bbe05a8345e463355792e6d070f2269aec2e7a";

/// What the kept crates' code reads from elsewhere in the repository is kept too, since [`sync`] refuses to leave it
/// out. What's left out of them each reads a font from upstream's other crates, under the SIL Open Font License.
///
/// [`sync`]: crate::sync
const KEPT: &[&str] = &[
    "crates/kit",
    "crates/base",
    "crates/component",
    "crates/component-macros",
    "crates/assets",
    "Cargo.toml",
    ".rustfmt.toml",
    "LICENSE-APACHE",
    "README.md",
    "examples/fixtures/test.md",
    "themes/aurora.json",
    "!crates/base/examples",
    "!crates/kit/tests/rendering.rs",
];

#[derive(Clone, Debug)]
pub struct Pin {
    pub upstream: String,
    pub release: Release,
    /// The commit `release` tags, which [`crate::sync`] checks.
    pub commit: Commit,
    pub kept: Vec<Kept>,
}

impl Pin {
    pub fn ours() -> Self {
        Self {
            upstream: UPSTREAM.to_string(),
            release: Release::new(RELEASE),
            commit: Commit::new(COMMIT),
            kept: KEPT.iter().map(|path| Kept::from(*path)).collect(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(transparent)]
pub struct Release(String);

impl Release {
    pub fn new(tag: impl Into<String>) -> Self {
        Self(tag.into())
    }
}

impl fmt::Display for Release {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A commit's full hash.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(transparent)]
pub struct Commit(String);

impl Commit {
    pub fn new(hash: impl Into<String>) -> Self {
        Self(hash.into())
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Commit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Written, as in [`KEPT`] and the record, one left out of a folder that's kept starts with `!`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kept {
    Whole(CopyPath),
    LeftOut(CopyPath),
}

impl From<&str> for Kept {
    fn from(written: &str) -> Self {
        match written.strip_prefix('!') {
            Some(path) => Self::LeftOut(CopyPath::new(path)),
            None => Self::Whole(CopyPath::new(written)),
        }
    }
}

impl fmt::Display for Kept {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Whole(path) => write!(f, "{path}"),
            Self::LeftOut(path) => write!(f, "!{path}"),
        }
    }
}
