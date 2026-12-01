use serde::{Deserialize, Serialize};

use super::repo_source::RepoSource;
use super::{Reply, Request, WorkerRequest, WorkerResponse};
use crate::model::{BranchName, CommitId};

/// Base64 adds a third, about 171 MiB, which leaves room under [`MAX_FRAME_BYTES`](crate::frame::MAX_FRAME_BYTES), 256
/// MiB, for the JSON.
pub const MAX_ARCHIVED_BUNDLE_BYTES: usize = 128 * 1024 * 1024;

crate::base64_bytes::base64_bytes!(
    /// A git bundle.
    ArchivedBundle
);

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct CaptureArchive {
    pub source: RepoSource,
    /// A bundle over [`MAX_ARCHIVED_BUNDLE_BYTES`] is then left out, rather than refused with `ErrorCode::NeedsForce`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub force: bool,
}

impl Request for CaptureArchive {
    type Reply = ArchivedGit;

    fn into_request(self) -> WorkerRequest {
        WorkerRequest::CaptureArchive(self)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ArchivedBranch {
    pub name: BranchName,
    pub commit: CommitId,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ArchivedGit {
    pub branches: Vec<ArchivedBranch>,
    /// The commits reachable from local branches and not from `origin/HEAD`. `None` when there are none, or when
    /// archiving was forced past [`MAX_ARCHIVED_BUNDLE_BYTES`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bundle: Option<ArchivedBundle>,
    /// Restoring then falls back to `origin/<branch>` or `origin/HEAD` where a branch's commit isn't in `origin`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub bundle_omitted: bool,
}

impl Reply for ArchivedGit {
    fn read(response: WorkerResponse) -> Result<Self, WorkerResponse> {
        let WorkerResponse::ArchivedGit(archived) = response else { return Err(response) };
        Ok(archived)
    }
}
