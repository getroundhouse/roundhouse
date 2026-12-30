use client_core::{ClientError, Hub};
use gpui_kit::SharedString;
use protocol::comparison::ComparedFile;
use protocol::model::{ChangeStatus, FileDiff, FileDiffBody, WorkspaceId};

use super::file::{Key, Source, Taken};
use crate::patch::{self, FilePatch};
use crate::review::listing::file_status;

#[derive(Debug)]
pub(super) enum Unread {
    Hub(ClientError),
    /// Its pages weren't of one version of it, each time it was read.
    KeptChanging,
    Unparsed(String),
    /// A form a newer peer sends.
    Unknown,
}

impl Unread {
    /// Nothing of a file that changed as it was read, which is read again, nor of a form this build can't draw, which
    /// the file tab says it couldn't read.
    pub(super) fn said(&self) -> Option<String> {
        match self {
            Unread::Hub(e) => Some(client_core::refusals::couldnt("load the file's diff", e)),
            Unread::Unparsed(e) => Some(format!("Couldn't read the file's diff: {e}")),
            Unread::KeptChanging | Unread::Unknown => None,
        }
    }
}

impl Key {
    pub(super) async fn read(self, hub: &Hub, id: &WorkspaceId) -> Result<Taken, Unread> {
        let Self { at, source, status, from, version } = self;
        let diff = match source {
            Source::Watched(_) => hub.read_file_diff(id, &at, from.as_deref(), version.as_ref()),
            Source::Compared { base, tip } => {
                let request = ComparedFile {
                    base,
                    // An untracked file can still be open when switching to a commit that omits its path.
                    untracked: tip.is_none() && at.untracked,
                    tip,
                    file: at.path.clone(),
                    from: from.clone(),
                    first_line: 0,
                };
                hub.read_compared_file(id, &request, version.as_ref()).await
            }
        };
        let diff = diff.map_err(Unread::Hub)?.ok_or(Unread::KeptChanging)?;
        taken(at.path, from, status, diff)
    }
}

fn taken(path: String, from: Option<String>, status: Option<ChangeStatus>, diff: FileDiff) -> Result<Taken, Unread> {
    let base = diff.base_commit;
    match diff.body {
        FileDiffBody::Patch { patch, .. } => {
            let files = patch::parse(&patch).map_err(|e| Unread::Unparsed(e.to_string()))?;
            Ok(files.into_iter().next().map_or(Taken::Unchanged, |patch| Taken::Patch { patch, base }))
        }
        FileDiffBody::Binary => {
            let status = file_status(status.unwrap_or(ChangeStatus::Modified));
            Ok(Taken::Patch { patch: FilePatch::binary(path.into(), from.map(SharedString::from), status), base })
        }
        FileDiffBody::Unchanged => Ok(Taken::Unchanged),
        FileDiffBody::Unknown => Err(Unread::Unknown),
    }
}
