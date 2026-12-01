//! Deleting the model's files, which stops whatever is under way first, and follows the person's choice again once
//! they're gone.

use std::io;
use std::sync::Arc;

use models::FolderError;

use super::following::Model;

/// Why the model couldn't all be deleted.
#[derive(Debug, thiserror::Error)]
pub enum NotDeleted {
    #[error("the thread to delete it on couldn't start: {0}")]
    Start(io::Error),
    #[error(transparent)]
    Folder(#[from] FolderError),
}

impl Model {
    /// Deletes every revision of the model's files, on a thread of its own, and says how that went, or gives nothing
    /// while they're being deleted already. It stops a download and lets go of the model first, and once they're gone,
    /// it's made ready again if it's on, so turning it on meanwhile downloads them again only then. A download that's
    /// stopping finishes its read first, since the files' folder is one download or deletion at a time.
    pub fn delete(&self) -> Option<flume::Receiver<Result<(), NotDeleted>>> {
        let mut state = self.shared.state.lock();
        if state.deleting {
            return None;
        }
        self.stop(&mut state);
        // What's loading is from files about to go.
        state.letting_go = None;
        let (tell, told) = flume::bounded(1);
        let (shared, dir) = (Arc::downgrade(&self.shared), self.shared.setup.dir.clone());
        let thread = std::thread::Builder::new().name("dictation-delete".to_string()).spawn(move || {
            let gone = models::delete(&dir).map_err(NotDeleted::from);
            if let Some(model) = Model::from(&shared) {
                let mut state = model.shared.state.lock();
                state.deleting = false;
                model.reread_whats_on_disk(&mut state);
                model.follow_the_choice(&mut state);
            }
            let _ = tell.send(gone);
        });
        if let Err(e) = thread {
            let (tell, told) = flume::bounded(1);
            let _ = tell.send(Err(NotDeleted::Start(e)));
            return Some(told);
        }
        state.deleting = true;
        self.changed_now();
        Some(told)
    }
}
