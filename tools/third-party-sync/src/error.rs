use std::fmt::Display;
use std::io;
use std::path::{Path, PathBuf};

use crate::files::CopyPath;
use crate::patches::PatchName;
use crate::pin::{Commit, Release};
use crate::reads::Read;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("upstream's {release} tags {}, not {pinned}: set the pin's commit to the release meant", tagged.as_ref().map_or_else(|| "nothing".to_string(), ToString::to_string))]
    TagElsewhere { release: Release, tagged: Option<Commit>, pinned: Commit },
    #[error("these still have git's conflict markers, so settle them first: {}", listed(.0))]
    StillMarked(Vec<CopyPath>),
    #[error(
        "{patch} still has conflicts to settle in {}, then run `cargo run -p third-party-sync -- <copy>`",
        listed(files)
    )]
    Unsettled { patch: PatchName, files: Vec<CopyPath> },
    #[error("finish settling the last merge before changing the pinned release or what it keeps")]
    PinnedMovedWhileSettling,
    #[error("the copy is on {copy}, not {pinned}: run `cargo run -p third-party-sync -- <copy>`")]
    NotAtPin { copy: Release, pinned: Release },
    #[error("`{0}` isn't a patch name: use ASCII letters, digits, `-` and `_`, not starting with `-`")]
    InvalidPatchName(String),
    #[error("the record lists {0} more than once")]
    DuplicatePatch(PatchName),
    #[error("the record lists {0}, which isn't in the patches, as {0}.patch")]
    MissingPatch(PatchName),
    #[error("the patches' {0} isn't listed in the record")]
    UnlistedPatch(String),
    #[error("there's no patch named {0} in the record")]
    NoSuchPatch(PatchName),
    #[error(
        "{0}.patch doesn't match the copy: run `cargo run -p third-party-sync -- <copy>` or record your edits first"
    )]
    PatchDrifted(PatchName),
    #[error("the copy has changes that aren't in a patch: run `cargo run -p third-party-sync -- <copy> patch <name>`")]
    UnpatchedChanges,
    #[error("nothing in the copy has changed to put in a patch")]
    NothingChanged,
    #[error("{0} would be empty: run `cargo run -p third-party-sync -- <copy> drop {0}` to take it out")]
    PatchEmpty(PatchName),
    #[error("the changes to {0} touch lines a later patch changes, so update the later patch or drop it first")]
    EntangledWithLaterPatch(PatchName),
    #[error("updating {updated} conflicts with {later}, which comes after it")]
    ConflictsWithLaterPatch { updated: PatchName, later: PatchName },
    #[error("{by} depends on {dropped}, so update or drop {by} first")]
    PatchDependedOn { dropped: PatchName, by: PatchName },
    #[error("these don't have the notice line the copy gives changed files: {}", listed(.0))]
    WrongNotices(Vec<CopyPath>),
    #[error("upstream has no {0} here, so what the copy keeps has to change with it")]
    NotUpstream(CopyPath),
    #[error("upstream has no {0} to leave out here, so what the copy keeps has to change with it")]
    NothingToLeaveOut(CopyPath),
    #[error("the kept crates read files the copy doesn't keep, so add them to what the pin keeps: {}", listed(.0))]
    ReadsUnkept(Vec<Read>),
    #[error("cutting the members out of upstream's workspace manifest would change more of it, so cut it by hand")]
    MembersEntangled,
    #[error(
        "cutting the targets whose files the copy leaves out of {0}/Cargo.toml would change more of it, so cut it by hand"
    )]
    TargetsEntangled(CopyPath),
    #[error("upstream's workspace doesn't list {} as members, so the copy can't keep them as is", listed(.0))]
    NotMembers(Vec<CopyPath>),
    #[error("this repository's ignore files would keep these out of git, so make exceptions: {}", listed(.0))]
    Ignored(Vec<CopyPath>),
    #[error("the copy has files but no record to say what they were made from: {}", listed(.0))]
    Unrecorded(Vec<CopyPath>),
    #[error("there's no copy, or no record to say what it was made from")]
    NoCopy,
    #[error("git couldn't merge upstream's changes with ours: {0}")]
    Unmerged(String),
    #[error("the copy's manifests don't say {0}")]
    NoVersion(&'static str),
    #[error("Cargo.toml has no one `{0} = {{ … version = \"…\" }}` line to move")]
    NoVersionLine(&'static str),
    #[error("`git {command}` failed: {stderr}")]
    Git { command: String, stderr: String },
    #[error("git couldn't be run: {0}")]
    NoGit(#[source] io::Error),
    #[error("{}: {source}", path.display())]
    Toml {
        path: PathBuf,
        #[source]
        source: toml::de::Error,
    },
    #[error("{}: {source}", path.display())]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
}

/// Says which path an I/O error came from.
pub(crate) trait At<T> {
    fn at(self, path: &Path) -> Result<T, Error>;
}

impl<T> At<T> for io::Result<T> {
    fn at(self, path: &Path) -> Result<T, Error> {
        self.map_err(|source| Error::Io { path: path.to_path_buf(), source })
    }
}

fn listed(items: &[impl Display]) -> String {
    items.iter().map(ToString::to_string).collect::<Vec<_>>().join(", ")
}
