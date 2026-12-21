#[cfg(test)]
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::thread::JoinHandle;

use tokio::sync::oneshot;
use tracing::warn;

use super::file::{self, Write};
use super::kinds::Kind;
use crate::cache_file::CacheFile;

type Queued = Box<dyn FnOnce(&CacheFile) + Send>;

/// Dropping it waits for every write queued before.
pub(super) struct Writer {
    /// `None` where the thread couldn't be started, so what the file would keep is only in memory, and once dropped.
    writing: Option<(mpsc::Sender<Queued>, JoinHandle<()>)>,
    #[cfg(test)]
    pending: Arc<AtomicUsize>,
    #[cfg(test)]
    joining: Arc<AtomicBool>,
}

impl Writer {
    /// Starts the writer on its own thread, since each write can wait on the file for as long as its busy timeout.
    pub(super) fn new(file: Arc<CacheFile>) -> Self {
        let (queue, queued) = mpsc::channel::<Queued>();
        #[cfg(test)]
        let pending = Arc::new(AtomicUsize::new(0));
        #[cfg(test)]
        let pending_in_thread = Arc::clone(&pending);
        let thread = std::thread::Builder::new().name("observations-file".into()).spawn(move || {
            for write in queued {
                write(&file);
                #[cfg(test)]
                pending_in_thread.fetch_sub(1, Ordering::SeqCst);
            }
        });
        let writing = thread
            .inspect_err(|error| {
                warn!(
                    name: "observation.writer_unstarted",
                    %error,
                    "Keeping observations only in memory, with no thread to write them"
                );
            })
            .ok()
            .map(|thread| (queue, thread));
        Self {
            writing,
            #[cfg(test)]
            pending,
            #[cfg(test)]
            joining: Arc::new(AtomicBool::new(false)),
        }
    }

    #[cfg(test)]
    pub(super) fn pending(&self) -> usize {
        self.pending.load(Ordering::SeqCst)
    }

    #[cfg(test)]
    pub(super) fn joining(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.joining)
    }

    /// A write the file refuses is only logged. Nothing of a kind kept only in memory, which has no table.
    pub(super) fn write<K: Kind>(&self, of: K::Of, write: Write<K::Value>) {
        if K::IN_MEMORY_ALONE {
            return;
        }
        self.queue(Box::new(move |file| file::write::<K>(file, &of, write)));
    }

    pub(super) async fn written(&self) {
        let (done, made) = oneshot::channel();
        self.queue(Box::new(move |_| {
            // The waiter has given up, as when the hub stopping was dropped, which leaves nothing to tell.
            let _ = done.send(());
        }));
        // Ends with an error only where nothing is written, so there's nothing to wait for.
        let _ = made.await;
    }

    fn queue(&self, write: Queued) {
        let Some((queue, _)) = &self.writing else { return };
        #[cfg(test)]
        self.pending.fetch_add(1, Ordering::SeqCst);
        if queue.send(write).is_err() {
            #[cfg(test)]
            self.pending.fetch_sub(1, Ordering::SeqCst);
            warn!(
                name: "observation.writer_ended",
                "Keeping an observation only in memory, since the thread that writes the cache's file has ended"
            );
        }
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        let Some((queue, thread)) = self.writing.take() else { return };
        // Ends the thread once it has made every write queued.
        drop(queue);
        #[cfg(test)]
        self.joining.store(true, Ordering::SeqCst);
        if thread.join().is_err() {
            warn!(name: "observation.writer_panicked", "The thread that writes the cache file's observations panicked");
        }
    }
}
