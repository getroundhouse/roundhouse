use gpui_kit::{AppContext as _, Context};
use protocol::model::ChangedFile;

use super::file::{Key, OneFile, Read, Source, Taken};
use super::pages::Unread;
use crate::review::comparison::Comparison;
use crate::review::{ChangedEntry, Review, ReviewEvent};

impl Review {
    /// The last read can have failed even when the previous patch is still available.
    pub fn read_failed(&self) -> bool {
        let Some(entry) = &self.diffed else { return false };
        self.file.as_ref().is_some_and(|file| file.of(entry) && matches!(file.read, Read::Failed { .. }))
    }

    pub fn show_diff_of(&mut self, entry: Option<ChangedEntry>, cx: &mut Context<Self>) {
        self.diffed = entry;
        self.read_the_file_again_if_it_moved(cx);
    }

    pub(in crate::review) fn read_the_file_again_if_it_moved(&mut self, cx: &mut Context<Self>) {
        let Some(entry) = self.diffed.clone() else {
            self.file = None;
            return;
        };
        if self.listing.is_none() || !self.worktree_readable || self.names_no_file(&entry) {
            return;
        }
        let key = self.key_of(&entry);
        let previous = match self.file.as_ref().filter(|file| file.of(&entry)) {
            Some(OneFile { key: read_as, read: Read::Taken(_) | Read::Reading { .. }, .. }) if *read_as == key => {
                return;
            }
            Some(file) => file.shown().cloned(),
            None => None,
        };
        let (hub, id) = self.source();
        let reading = key.clone();
        // The file owns delivery. Replacing it drops the task even if a page was already on its way.
        let task = cx.spawn(async move |this, cx| {
            let read = cx.background_spawn(async move { reading.read(&hub, &id).await }).await;
            let _ = this.update(cx, |t, cx| t.took_one_file(read, cx));
        });
        self.file = Some(OneFile { entry, key, read: Read::Reading { previous, _task: task } });
    }

    fn took_one_file(&mut self, read: Result<Taken, Unread>, cx: &mut Context<Self>) {
        if self.comparison.as_ref().is_some_and(Comparison::reconnected) {
            self.read_comparison(cx);
            return;
        }
        let Some(file) = &mut self.file else { return };
        match read {
            Ok(taken) => file.read = Read::Taken(taken),
            Err(Unread::Hub(error)) if self.comparison.is_some() && error.is_unsupported() => {
                self.use_watched_changes(cx);
                return;
            }
            Err(unread) => {
                file.read = Read::Failed { previous: file.shown().cloned() };
                if let Some(message) = unread.said() {
                    cx.emit(ReviewEvent::Error(message));
                }
            }
        }
        cx.emit(ReviewEvent::Loaded);
        cx.notify();
    }

    fn key_of(&self, entry: &ChangedEntry) -> Key {
        let summary = self.summary();
        let file = summary.and_then(|summary| entry.in_summary(summary));
        // The file tab can stay open when its path drops out of the list.
        let source = match self.compared() {
            Some(compared) => {
                Source::Compared { base: compared.summary.base_commit.clone(), tip: compared.tip.clone() }
            }
            None => Source::Watched(summary.zip(file).map(|(summary, _)| summary.base_commit.clone())),
        };
        Key {
            at: file.map_or_else(|| entry.at(), ChangedFile::at),
            source,
            status: file.map(|file| file.status),
            from: file.and_then(|file| file.from.clone()),
            version: file.and_then(|file| file.version.clone()),
        }
    }
}
