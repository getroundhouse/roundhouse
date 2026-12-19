//! What transcript search has read of the messages it matches, so it decodes each once. An event never changes, so
//! nothing kept here does. Which rows exist, and which a search may show, comes from SQLite every time.

use std::collections::{HashMap, HashSet};

use protocol::model::{Seq, SessionId};
use protocol::worker::reads::MessageKind;

use super::loading::Loaded;

/// One message as a search reads it, from here or straight from the log.
#[derive(Clone, Copy)]
pub(super) struct Entry<'a> {
    pub chat: &'a SessionId,
    /// Stands for the chat for as long as the corpus lasts, whether or not it could hold the message.
    pub chat_slot: usize,
    pub seq: Seq,
    pub at_ms: i64,
    pub prompt: bool,
    /// A reply to a question counts only while it's the current answer.
    pub question: bool,
    pub text: &'a str,
}

/// What the corpus has of an index row.
pub(super) enum Kept<'a> {
    Unread,
    /// A row this build doesn't read as a message.
    NotAMessage,
    Message(Entry<'a>),
}

pub(super) struct Corpus {
    /// A record's place in `records`, by its row in the index.
    rows: HashMap<i64, usize>,
    /// Index rows this build doesn't read as messages, so no search reads them twice.
    unreadable: HashSet<i64>,
    records: Vec<Record>,
    chats: Vec<SessionId>,
    slots: HashMap<SessionId, usize>,
    text: String,
    /// Offsets are 32 bits. A message that would end past this isn't kept, and each search reads it from the log.
    most_text: u32,
}

struct Record {
    at_ms: i64,
    seq: Seq,
    chat: u32,
    start: u32,
    len: u32,
    prompt: bool,
    question: bool,
}

impl Default for Corpus {
    fn default() -> Self {
        Self::holding(u32::MAX)
    }
}

impl Corpus {
    pub(super) fn holding(most_text: u32) -> Self {
        Self {
            rows: HashMap::new(),
            unreadable: HashSet::new(),
            records: Vec::new(),
            chats: Vec::new(),
            slots: HashMap::new(),
            text: String::new(),
            most_text,
        }
    }

    /// Forgets everything, with room for as much text and as many records as it held. What's read next is most often
    /// about as much, and read into room made once it never leaves a buffer it outgrew behind.
    pub(super) fn empty(&mut self) {
        let (text, records) = (self.text.len(), self.records.len());
        *self = Self::default();
        // Refused, each grows as it's read.
        _ = self.text.try_reserve_exact(text);
        _ = self.records.try_reserve_exact(records);
    }

    pub(super) fn get(&self, id: i64) -> Kept<'_> {
        let Some(record) = self.rows.get(&id).and_then(|at| self.records.get(*at)) else {
            return if self.unreadable.contains(&id) { Kept::NotAMessage } else { Kept::Unread };
        };
        let start = record.start as usize;
        let (Some(chat), Some(text)) =
            (self.chats.get(record.chat as usize), self.text.get(start..start + record.len as usize))
        else {
            return Kept::Unread;
        };
        Kept::Message(Entry {
            chat,
            chat_slot: record.chat as usize,
            seq: record.seq,
            at_ms: record.at_ms,
            prompt: record.prompt,
            question: record.question,
            text,
        })
    }

    pub(super) fn knows(&self, id: i64) -> bool {
        self.rows.contains_key(&id) || self.unreadable.contains(&id)
    }

    /// Reads the row as [`Corpus::get`] would return it once kept, whether or not there was room to keep it.
    pub(super) fn keep<'a>(&mut self, row: &'a Loaded) -> Option<Entry<'a>> {
        let Some(message) = &row.message else {
            self.unreadable.insert(row.id);
            return None;
        };
        let entry = Entry {
            chat: &row.chat,
            chat_slot: self.slot(&row.chat),
            seq: message.seq,
            at_ms: message.at_ms,
            prompt: message.kind != MessageKind::Reply,
            question: message.question.is_some(),
            text: &message.text,
        };
        if !self.rows.contains_key(&row.id) {
            self.add(row.id, &entry);
        }
        Some(entry)
    }

    fn slot(&mut self, chat: &SessionId) -> usize {
        if let Some(slot) = self.slots.get(chat) {
            return *slot;
        }
        let slot = self.chats.len();
        self.chats.push(chat.clone());
        self.slots.insert(chat.clone(), slot);
        slot
    }

    fn add(&mut self, id: i64, entry: &Entry<'_>) {
        let (Ok(chat), Ok(start), Ok(len)) =
            (u32::try_from(entry.chat_slot), u32::try_from(self.text.len()), u32::try_from(entry.text.len()))
        else {
            return;
        };
        if start.checked_add(len).is_none_or(|end| end > self.most_text) {
            return;
        }
        self.rows.insert(id, self.records.len());
        self.records.push(Record {
            at_ms: entry.at_ms,
            seq: entry.seq,
            chat,
            start,
            len,
            prompt: entry.prompt,
            question: entry.question,
        });
        self.text.push_str(entry.text);
    }
}
