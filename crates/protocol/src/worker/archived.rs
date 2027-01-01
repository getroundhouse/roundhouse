use super::repo_source::RepoSource;
use crate::model::{BranchName, CommitId};

/// A connection to a worker carries a snapshot of up to 160 MiB, which leaves room for the branches.
pub const MAX_ARCHIVED_BUNDLE_BYTES: usize = 128 * 1024 * 1024;

crate::base64_bytes::base64_bytes!(
    /// A git bundle.
    ArchivedBundle
);

#[rrpc::message]
#[derive(Clone, Debug, PartialEq)]
pub struct CaptureArchive {
    #[n(1)]
    pub source: RepoSource,
    /// A bundle over [`MAX_ARCHIVED_BUNDLE_BYTES`] is then left out, rather than refused with `ErrorCode::NeedsForce`.
    #[n(2)]
    pub force: bool,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArchivedBranch {
    #[n(1)]
    pub name: BranchName,
    #[n(2)]
    pub commit: CommitId,
    /// The branch tracked on origin, the only remote a fresh managed clone recreates.
    #[n(3)]
    pub origin_branch: Option<BranchName>,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArchivedGit {
    #[n(1)]
    pub branches: Vec<ArchivedBranch>,
    /// The commits reachable from local branches and not from `origin/HEAD`. `None` when there are none, or when
    /// archiving was forced past [`MAX_ARCHIVED_BUNDLE_BYTES`].
    #[n(2)]
    pub bundle: Option<ArchivedBundle>,
    /// Restoring then falls back to `origin/<branch>` or `origin/HEAD` where a branch's commit isn't in `origin`.
    #[n(3)]
    pub bundle_omitted: bool,
}
