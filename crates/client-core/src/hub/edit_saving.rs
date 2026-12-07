use protocol::model::{FilePatched, WorkspaceId};

use super::Hub;
use crate::Reply;
use crate::unsaved_edit::ToSave;

impl Hub {
    /// Makes the patch an edit of the file at `path` is saved as, and sends it, on a thread started for the call, as
    /// [`Hub::ask`] sends a request, so making it holds up nothing, and quitting waits for it as for any request.
    pub fn save_edit(&self, id: &WorkspaceId, path: &str, to_save: ToSave) -> Reply<FilePatched> {
        let (id, path) = (id.clone(), path.to_string());
        self.start(move |connection| {
            let save = to_save.made();
            connection.workspace_file_patch(&id, &path, save.patch, save.made_from)
        })
    }
}
