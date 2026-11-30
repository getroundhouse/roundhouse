//! What has to be true of a link: what each connection brings in what order, and how everything sent ends.

use std::collections::BTreeSet;

use super::model::{Link, Message};

impl Link {
    /// Why `message` isn't what a connection that has brought `self.brought` brings next, if it isn't.
    pub(super) fn out_of_order(&self, message: Message) -> Option<&'static str> {
        let sent = |message: &Message| match message {
            Message::Told(id) | Message::Asked(id) | Message::Called(id) | Message::Said(id) => Some(*id),
            Message::Setting | Message::Picture | Message::Answer(_) | Message::Reply(_) => None,
        };
        let pictured = self.brought.contains(&Message::Picture);
        let last = self.brought.iter().filter_map(sent).next_back();
        match (message, sent(&message)) {
            (Message::Setting, _) if !self.brought.is_empty() => Some("after something else"),
            (Message::Picture, _) if last.is_some_and(|last| last >= self.since_connecting) => {
                Some("after something sent since the connection started")
            }
            (_, Some(_)) if self.brought.is_empty() => Some("before what a connection starts with"),
            (_, Some(id)) if last.is_some_and(|last| id <= last) => Some("out of the order it was sent in"),
            (_, Some(id)) if pictured && id < self.since_connecting => Some("after the picture of what it led to"),
            (_, Some(id)) if !pictured && id >= self.since_connecting => Some("before what was kept"),
            _ => None,
        }
    }

    /// Each law that doesn't hold, with what breaks it. None, if everything crossed as it has to.
    pub(crate) fn broken(&self) -> Vec<String> {
        let handled = |id: &u32| self.handled.contains(id);
        let answered = |id: &u32| self.answered.contains(id);
        let ended: Vec<u32> = self.replied.iter().chain(&self.lost).copied().collect();
        let asked_and_owed = self.owed.intersection(&self.asked).copied();
        let laws: [(&str, Vec<u32>); 10] = [
            ("handled twice", twice(&self.handled)),
            ("sent, and never handled", self.owed.iter().copied().filter(|id| !handled(id)).collect()),
            ("handled, though never sent", self.never.iter().copied().filter(handled).collect()),
            ("answered twice", twice(&self.answered)),
            ("asked, and never answered", asked_and_owed.filter(|id| !answered(id)).collect()),
            ("answered, though given up on", self.given_up.iter().copied().filter(answered).collect()),
            ("answered, though never handled", self.answered.iter().copied().filter(|id| !handled(id)).collect()),
            ("a call that ended twice", twice(&ended)),
            ("a call that never ended", self.called.iter().copied().filter(|id| !ended.contains(id)).collect()),
            ("said, and heard twice or out of order", unsorted(&self.heard)),
        ];
        let broken = laws.into_iter().filter(|(_, breaking)| !breaking.is_empty());
        let mut broken: Vec<String> = broken.map(|(law, breaking)| format!("{law}: {breaking:?}")).collect();
        if self.first.kept() + self.second.kept() > 0 {
            broken.push(format!("still kept: {} and {}", self.first.kept(), self.second.kept()));
        }
        broken.extend(self.broken.iter().cloned());
        broken
    }
}

/// Each that comes again.
fn twice(ids: &[u32]) -> Vec<u32> {
    let mut seen = BTreeSet::new();
    ids.iter().copied().filter(|id| !seen.insert(*id)).collect()
}

/// Each that doesn't come after every one before it.
fn unsorted(ids: &[u32]) -> Vec<u32> {
    ids.windows(2).filter(|pair| pair[1] <= pair[0]).map(|pair| pair[1]).collect()
}
