use gpui_kit::{AppContext as _, Context};

use super::file::{Key, OneFile, Read, Taken};
use super::pages::{Unread, every_page, taken};
use crate::review::{ChangedEntry, Review, ReviewEvent};

impl Review {
    /// The last read can have failed even when the previous patch is still available.
    pub fn read_failed(&self) -> bool {
        let Some(entry) = &self.diffed else { return false };
        let file = self.listed.as_ref().and_then(|listed| listed.file.as_ref());
        file.is_some_and(|file| file.of(entry) && matches!(file.read, Read::Failed { .. }))
    }

    pub fn show_diff_of(&mut self, entry: Option<ChangedEntry>, cx: &mut Context<Self>) {
        self.diffed = entry;
        self.read_the_file_again_if_it_moved(cx);
    }

    /// Lets go of the one read once the tab shows none. Reading the file starts the workspace's worker, after which the
    /// summary turns current.
    pub(in crate::review) fn read_the_file_again_if_it_moved(&mut self, cx: &mut Context<Self>) {
        let Some(listed) = &mut self.listed else { return };
        let Some(entry) = self.diffed.clone() else {
            listed.file = None;
            return;
        };
        let key = self.key_of(&entry);
        let Some(listed) = &self.listed else { return };
        let previous = match listed.file.as_ref().filter(|file| file.of(&entry)) {
            Some(OneFile { key: read_as, read: Read::Taken(_) | Read::Reading { .. }, .. }) if *read_as == key => {
                return;
            }
            Some(file) => file.shown().cloned(),
            None => None,
        };
        self.read_one_file(previous, cx);
    }

    /// Nothing, while the worktree can't be read.
    pub(in crate::review) fn read_one_file(&mut self, previous: Option<Taken>, cx: &mut Context<Self>) {
        let read = |entry: &ChangedEntry| self.worktree_readable && !self.names_no_file(entry);
        let Some(entry) = self.diffed.clone().filter(read) else { return };
        let key = self.key_of(&entry);
        let at = key.as_ref().map_or_else(|| entry.at(), |key| key.at.clone());
        let from = key.as_ref().and_then(|key| key.from.clone());
        let listed = key.as_ref().and_then(|key| key.version.clone());
        let status = key.as_ref().map(|key| key.status);
        let Some(summary) = &mut self.listed else { return };
        summary.file = Some(OneFile { entry: entry.clone(), key, read: Read::Reading { previous } });
        self.one_file_asks += 1;
        let (asked, hub, id) = (self.one_file_asks, self.hub.clone(), self.workspace_id.clone());
        cx.spawn(async move |this, cx| {
            let read = cx.background_spawn(async move {
                let diff = every_page(&hub, &id, &at, from.as_deref(), listed.as_ref())?;
                taken(&entry.path, from, status, diff)
            });
            let read = read.await;
            let _ = this.update(cx, |t, cx| t.took_one_file(asked, read, cx));
        })
        .detach();
    }

    /// Takes in the file's diff as read, unless another read has been asked for since.
    fn took_one_file(&mut self, asked: u64, read: Result<Taken, Unread>, cx: &mut Context<Self>) {
        if asked != self.one_file_asks {
            return;
        }
        let Some(file) = self.listed.as_mut().and_then(|listed| listed.file.as_mut()) else { return };
        let previous = file.shown().cloned();
        match read {
            Ok(taken) => file.read = Read::Taken(taken),
            Err(unread) => {
                file.read = Read::Failed { previous };
                if let Some(message) = unread.said() {
                    cx.emit(ReviewEvent::Error(message));
                }
            }
        }
        cx.emit(ReviewEvent::Loaded);
        cx.notify();
    }

    fn key_of(&self, entry: &ChangedEntry) -> Option<Key> {
        let summarized = self.listed.as_ref()?.summarized.as_ref()?;
        let file = entry.in_summary(summarized)?;
        Some(Key {
            at: file.at(),
            base: summarized.base_commit.clone(),
            status: file.status,
            from: file.from.clone(),
            version: file.version.clone(),
        })
    }
}
