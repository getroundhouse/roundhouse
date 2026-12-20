use std::collections::{HashMap, VecDeque};
use std::time::Instant;

use protocol::model::{AttachmentId, Rev};

use super::save::Save;
use super::{Agreed, Counts, DraftKey, FilesFor, PAUSE, Request, agree};
use crate::{ClientError, Connection, FileToSend};

pub(super) fn start(
    connection: Option<Connection>,
    requests: flume::Receiver<Request>,
    counts: Counts,
    catching_up: flume::Sender<()>,
) {
    let keeper = Keeper {
        retry_files: None,
        connection,
        pending: HashMap::new(),
        adding: VecDeque::new(),
        removing: Vec::new(),
        counts,
        catching_up,
    };
    // Without the thread nothing is kept, which the count still says.
    let _ = std::thread::Builder::new().name("hub-drafts".to_string()).spawn(move || keeper.run(&requests));
}

struct Keeper {
    connection: Option<Connection>,
    pending: HashMap<DraftKey, Pending>,
    /// Given to the hub before any draft is kept, in the order they came.
    adding: VecDeque<(FilesFor, FileToSend)>,
    /// Each let go of once its draft has no change waiting to be kept.
    removing: Vec<(FilesFor, AttachmentId)>,
    /// A file can be the only work waiting when its stream fails.
    retry_files: Option<Instant>,
    counts: Counts,
    catching_up: flume::Sender<()>,
}

struct Pending {
    save: Save,
    /// None waits for another connection. Other drafts can still be kept.
    due: Option<Instant>,
}

impl Keeper {
    fn connected(&self) -> Option<&Connection> {
        self.connection.as_ref().filter(|connection| !connection.is_disconnected())
    }

    fn next(&self) -> Option<Instant> {
        self.connected()?;
        if !self.adding.is_empty() {
            return self.retry_files;
        }
        self.pending.values().filter_map(|p| p.due).chain(self.retry_files).min()
    }

    fn run(mut self, requests: &flume::Receiver<Request>) {
        loop {
            let request = match self.next() {
                Some(due) => requests.recv_deadline(due),
                None => requests.recv().map_err(|_| flume::RecvTimeoutError::Disconnected),
            };
            let flush = match request {
                Ok(request) => self.take(request),
                Err(flume::RecvTimeoutError::Timeout) => None,
                // One about to go, such as an app quitting, keeps what's left first with `flushed`, since a process
                // that's exiting wouldn't wait for this thread.
                Err(flume::RecvTimeoutError::Disconnected) => return,
            };
            self.keep();
            // A flush makes every sendable edit due. Anything left now needs a retry or a reconnect.
            if let Some(done) = flush {
                let _ = done.send(());
            }
        }
    }

    fn take(&mut self, request: Request) -> Option<flume::Sender<()>> {
        let now = Instant::now();
        match request {
            Request::Changed { change, now: at_once, typed_at_ms } => {
                let key = change.key();
                // A change while one waits keeps its time, so typing that goes on is still kept every so often.
                let waiting = self.pending.get(&key).and_then(|p| p.due).unwrap_or(now + PAUSE);
                let due = Some(if at_once { now } else { waiting });
                let save = Save::new(change, typed_at_ms);
                if self.pending.insert(key.clone(), Pending { save, due }).is_some() {
                    self.reached(&key, None);
                }
            }
            Request::Attach { to, file } => self.adding.push_back((to, file)),
            Request::Detach { from, file } => self.detach(from, file),
            Request::Reconnect(connection) => {
                // Again, in case the last hub's answer came since `Drafts::reconnect` removed it.
                self.connection = Some(connection);
                self.retry_files = None;
                self.counts.lock().forget_dialog();
                for pending in self.pending.values_mut() {
                    pending.due = Some(now);
                }
            }
            Request::Flush(done) => {
                for pending in self.pending.values_mut() {
                    pending.due = pending.due.map(|_| now);
                }
                return Some(done);
            }
        }
        None
    }

    fn detach(&mut self, from: FilesFor, file: AttachmentId) {
        let waiting = self.adding.iter().position(|(to, waiting)| *to == from && waiting.attachment.id == file);
        if let Some(i) = waiting {
            self.adding.remove(i);
            self.reached(&from.key(), None);
            // Unless the hub has it anyway, such as a file of a prompt that came back because it couldn't be sent.
            if !matches!(&from, FilesFor::Chat(id) if self.has_given(id, &file)) {
                return;
            }
        }
        self.removing.push((from, file));
    }

    /// Files go before any draft that names them, since the hub leaves out a file it hasn't got, and are let go of
    /// after, since the hub keeps any a draft names.
    fn keep(&mut self) {
        let Some(connection) = self.connected().cloned() else { return };
        let now = Instant::now();
        if self.retry_files.is_none_or(|due| due <= now) {
            self.retry_files = None;
            self.add_files(&connection);
        }
        if self.adding.is_empty() {
            self.keep_changes(&connection, now);
            if self.retry_files.is_none() {
                self.remove_files(&connection);
            }
        }
    }

    fn keep_changes(&mut self, connection: &Connection, now: Instant) {
        let due = self.pending.iter().filter(|(_, p)| p.due.is_some_and(|due| due <= now));
        let picked: Vec<_> = due.map(|(key, _)| key.clone()).collect();
        for key in picked {
            let Some(pending) = self.pending.get_mut(&key) else { continue };
            match pending.save.send(connection) {
                None => pending.due = None,
                Some(Err(ClientError::Disconnected)) => return,
                Some(Err(ClientError::Io(_))) => pending.due = Some(Instant::now() + PAUSE),
                // Kept, or refused for good, such as for a closed chat or a composer changed elsewhere.
                Some(answer) => {
                    self.pending.remove(&key);
                    let kept = match answer {
                        Ok(saved) if saved.changed_since => {
                            self.counts.lock().overruled.insert(key.clone(), saved.copy.rev);
                            None
                        }
                        Ok(saved) => Some(saved.copy),
                        Err(error)
                            if matches!(key, DraftKey::Composer(_) | DraftKey::Question(..)) && error.is_conflict() =>
                        {
                            self.counts.lock().overruled.insert(key.clone(), Rev::default());
                            None
                        }
                        Err(_) => None,
                    };
                    self.reached(&key, kept);
                }
            }
        }
    }

    fn has_given(&self, chat: &protocol::model::SessionId, file: &AttachmentId) -> bool {
        self.connection.as_ref().is_some_and(|connection| connection.has_given(chat, file))
    }

    fn add_files(&mut self, connection: &Connection) {
        while let Some((to, file)) = self.adding.pop_front() {
            let key = to.key();
            match Self::add(connection, &to, &file) {
                // Added, or the hub won't take it however often it's asked, and then a draft goes without it.
                Ok(()) | Err(ClientError::Api(_) | ClientError::Unexpected(_) | ClientError::NoKey(_)) => {
                    self.reached(&key, None);
                }
                Err(ClientError::Io(_) | ClientError::Disconnected) => {
                    self.adding.push_front((to, file));
                    self.retry_files = Some(Instant::now() + PAUSE);
                    break;
                }
            }
        }
    }

    fn add(connection: &Connection, to: &FilesFor, file: &FileToSend) -> Result<(), ClientError> {
        let (id, name, data) = (&file.attachment.id, &file.attachment.name, &file.data);
        let added = match to {
            // Such as a file of a prompt that came back because it couldn't be sent.
            FilesFor::Chat(chat) if connection.has_given(chat, id) => return Ok(()),
            FilesFor::Chat(chat) => file.give(|kind| connection.attachment_add(chat, id, name, kind, data.clone())),
            FilesFor::NewWorkspace => {
                file.give(|kind| connection.new_workspace_draft_file_add(id, name, kind, data.clone()))
            }
        };
        added.map(drop)
    }

    fn remove_files(&mut self, connection: &Connection) {
        let mut left = Vec::new();
        for (from, file) in std::mem::take(&mut self.removing) {
            let key = from.key();
            if connection.is_disconnected() || self.pending.contains_key(&key) {
                left.push((from, file));
                continue;
            }
            let removed = match &from {
                FilesFor::Chat(chat) => connection.attachment_remove(chat, &file),
                FilesFor::NewWorkspace => connection.new_workspace_draft_file_remove(&file),
            };
            match removed {
                // Let go of, or the hub keeps it, such as for a prompt that carries it.
                Ok(()) | Err(ClientError::Api(_) | ClientError::Unexpected(_) | ClientError::NoKey(_)) => {}
                Err(ClientError::Io(_) | ClientError::Disconnected) => {
                    left.push((from, file));
                    self.retry_files = Some(Instant::now() + PAUSE);
                }
            }
        }
        self.removing = left;
    }

    /// One of the draft's changes or files has reached the hub, or never needs to.
    fn reached(&self, key: &DraftKey, kept: Option<Agreed>) {
        let mut counts = self.counts.lock();
        if let Some(kept) = kept {
            counts.overruled.remove(key);
            agree(&mut counts, key.clone(), kept);
        }
        if let Some(count) = counts.unkept.get_mut(key) {
            *count -= 1;
            if *count == 0 {
                counts.unkept.remove(key);
                counts.on_its_way.remove(key);
                // Full only while a signal is waiting, which says the same.
                let _ = self.catching_up.try_send(());
            }
        }
    }
}
