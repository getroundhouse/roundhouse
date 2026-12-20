//! The copies the tool keeps: where each is in this repository, the release of upstream's it's pinned to, and what it
//! keeps of it.

use std::fmt;

use serde::Deserialize;

use crate::files::CopyPath;

const GPUI_KIT_UPSTREAM: &str = "https://github.com/longbridge/gpui-kit.git";

// renovate: datasource=github-tags depName=longbridge/gpui-kit
const GPUI_KIT_RELEASE: &str = "v0.13.0";
/// The commit [`GPUI_KIT_RELEASE`] tags. A tag can be moved, so a copy is made only from the commit it was checked to
/// be.
const GPUI_KIT_COMMIT: &str = "24bbe05a8345e463355792e6d070f2269aec2e7a";

/// What the kept crates' code reads from elsewhere in the repository is kept too, since [`sync`] refuses to leave it
/// out. What's left out of them each reads a font from upstream's other crates, under the SIL Open Font License.
///
/// [`sync`]: crate::sync
const GPUI_KIT_KEPT: &[&str] = &[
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

const CUA_UPSTREAM: &str = "https://github.com/trycua/cua.git";

// renovate: datasource=github-tags depName=trycua/cua extractVersion=^cua-driver-rs-v(?<version>.+)$
const CUA_VERSION: &str = "0.73.7";
/// The commit Cua Driver's release [`CUA_VERSION`] tags.
const CUA_COMMIT: &str = "fb3fb6b9a05ac64c9a3775e226814aab2718a0c9";

/// The crates a program needs to run the driver in its own process, on a Mac and on Windows, and what their code reads
/// from elsewhere in upstream's repository.
const CUA_KEPT: &[&str] = &[
    "libs/cua-driver/rust/crates/cua-driver-sdk",
    "libs/cua-driver/rust/crates/cua-driver-contract",
    "libs/cua-driver/rust/crates/cua-driver-core",
    "libs/cua-driver/rust/crates/platform-macos",
    "libs/cua-driver/rust/crates/platform-windows",
    "libs/cua-driver/rust/crates/cursor-overlay",
    "libs/cua-driver/rust/crates/cua-cursor-motion",
    "libs/cua-driver/rust/Skills/cua-driver",
    "libs/cua-driver/rust/include/cua_driver_abi.h",
    "libs/cua-driver/rust/Cargo.toml",
    "libs/cua-driver/rust/README.md",
    "libs/cua-driver/rust/THIRD_PARTY_NOTICES.md",
    "LICENSE.md",
];

#[derive(Clone, Debug)]
pub struct Pin {
    /// Its folder in `third_party/`, which names its record too, such as `gpui-kit`.
    pub name: String,
    /// Upstream's project, as the notice on a changed file names it.
    pub project: String,
    pub upstream: String,
    pub release: Release,
    /// The commit `release` tags, which [`crate::sync`] checks.
    pub commit: Commit,
    pub kept: Vec<Kept>,
    /// Upstream's workspace manifest, which the kept crates take their versions, dependencies and lints from. The copy
    /// keeps it, listing only the packages the copy keeps.
    pub manifest: CopyPath,
    pub moves: Moves,
}

/// What a sync moves in this repository's `Cargo.toml` to the copy's versions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Moves {
    Nothing,
    /// `gpui-kit` to the kit's version, and `gpui_platform_apple` to the GPUI the kit pins.
    KitAndGpui,
}

impl Pin {
    /// Every copy the tool keeps.
    pub fn ours() -> Vec<Self> {
        vec![
            Self {
                name: "gpui-kit".to_string(),
                project: "gpui-kit".to_string(),
                upstream: GPUI_KIT_UPSTREAM.to_string(),
                release: Release::new(GPUI_KIT_RELEASE),
                commit: Commit::new(GPUI_KIT_COMMIT),
                kept: GPUI_KIT_KEPT.iter().map(|path| Kept::from(*path)).collect(),
                manifest: CopyPath::new("Cargo.toml"),
                moves: Moves::KitAndGpui,
            },
            Self {
                name: "cua".to_string(),
                project: "Cua Driver".to_string(),
                upstream: CUA_UPSTREAM.to_string(),
                release: Release::new(format!("cua-driver-rs-v{CUA_VERSION}")),
                commit: Commit::new(CUA_COMMIT),
                kept: CUA_KEPT.iter().map(|path| Kept::from(*path)).collect(),
                manifest: CopyPath::new("libs/cua-driver/rust/Cargo.toml"),
                moves: Moves::Nothing,
            },
        ]
    }

    /// Its folder, from the root of this repository, such as `third_party/gpui-kit`.
    pub fn folder(&self) -> String {
        format!("third_party/{}", self.name)
    }

    /// From the root of this repository.
    pub fn copy(&self) -> String {
        format!("{}/vendor", self.folder())
    }

    /// Our patches, one to a file, from the root of this repository.
    pub fn patches(&self) -> String {
        format!("{}/patches", self.folder())
    }

    /// The patches as they were on the release a sync is moving from, while a conflict waits to be settled. By then
    /// those before the conflict in [`Pin::patches`] are on the new release, and those after it can only be brought
    /// from the old ones.
    pub fn settling(&self) -> String {
        format!("{}/settling", self.folder())
    }

    /// What the copy was made from, and our patches on it, from the root of this repository.
    pub fn record(&self) -> String {
        format!("{}/{}.toml", self.folder(), self.name)
    }

    /// The line at the top of each of the copy's `.rs` and `.toml` files that our patches change.
    pub fn notice(&self) -> String {
        format!("{NOTICE_START}{}{NOTICE_END}", self.project)
    }
}

/// Every copy's notice starts and ends with these, around the name of upstream's project.
pub(crate) const NOTICE_START: &str = "Changed in Roundhouse's copy of ";
pub(crate) const NOTICE_END: &str = ", as third_party/README.md lists.";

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

/// Written, as in a pin's list and the record, one left out of a folder that's kept starts with `!`.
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
