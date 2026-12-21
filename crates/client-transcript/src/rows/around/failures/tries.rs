use client_core::session_log::SessionLog;
use protocol::capability::turns::OwnTurn;
use protocol::client::reader::{Body, Item};
use protocol::event::{Again, EndedTask};
use protocol::model::Seq;

use super::super::{NEAR, nearby};
use crate::folds::{Fold, Folds};
use crate::item_key::ItemKey;

pub(super) const SHOWN_TRIES: usize = 4;

pub(in crate::rows) struct Tries {
    /// As the hub counted them, whether or not each is loaded.
    pub(in crate::rows) times: u32,
    /// Loaded tries with a known start, oldest first.
    pub(in crate::rows) each: Vec<Try>,
    /// The oldest failure the card reaches, which stays its oldest as tries join, so the fold stays as the person left
    /// it.
    pub(in crate::rows) fold: ItemKey,
    pub(in crate::rows) open: bool,
}

pub(in crate::rows) struct Try {
    pub(in crate::rows) started: Started,
    /// For one partway through a turn, when the agent was last at work before it failed.
    pub(in crate::rows) at_ms: i64,
}

pub(in crate::rows) enum Started {
    Tasks(Vec<EndedTask>),
    Prompt,
    /// The agent was partway through its turn when it was refused.
    Partway,
    /// For a reason the chat says nothing more of.
    ByItself,
}

pub(super) struct Start {
    pub(super) from: Seq,
    pub(super) started: Started,
    pub(super) at_ms: i64,
}

impl Tries {
    pub(super) fn read(log: &SessionLog, item: &Item, again: Option<Again>, folds: &Folds) -> Self {
        let mut each = Vec::new();
        let mut oldest = item.order.id.seq;
        let mut at = Some(item);
        while let Some(failure) = at {
            if let Some(start) = start_of(log, failure) {
                each.push(Try { started: start.started, at_ms: start.at_ms });
            }
            oldest = failure.order.id.seq;
            let Body::RequestFailed { again: Some(link), .. } = failure.body else { break };
            // Only follow links backwards, even if a malformed chain points at itself.
            if link.previous >= oldest {
                break;
            }
            at = log.item_of(link.previous).filter(|previous| previous.repeated_by == Some(oldest));
        }
        each.reverse();
        let fold = ItemKey::Event(oldest, 1);
        let open = folds.is_open(&fold, Fold::Earlier);
        Self { times: again.map_or(1, |again| again.times), each, fold, open }
    }

    /// A single try after a prompt, whose bubble is just above, or partway through a turn, whose work is, needs no
    /// line.
    pub(in crate::rows) fn says_each(&self) -> bool {
        match self.each.as_slice() {
            [] => false,
            [only] if self.times == 1 => !matches!(only.started, Started::Prompt | Started::Partway),
            _ => true,
        }
    }

    /// Fewer than the hub counted when some aren't loaded.
    pub(in crate::rows) fn earlier(&self) -> usize {
        self.each.len().saturating_sub(SHOWN_TRIES)
    }

    /// Every one it says when they're open, and otherwise the newest few.
    pub(in crate::rows) fn shown(&self) -> &[Try] {
        if self.open {
            return &self.each;
        }
        &self.each[self.earlier()..]
    }
}

pub(super) fn start_of(log: &SessionLog, failure: &Item) -> Option<Start> {
    // A turn after another's end starts at the first item after that end.
    let mut after_ms = failure.recorded_at_ms;
    for item in nearby::before(log, failure, NEAR) {
        if let Some(started) = started_by(&item.body) {
            let at_ms = if matches!(item.body, Body::TurnEnded { .. }) { after_ms } else { item.recorded_at_ms };
            return Some(Start { from: item.order.id.seq, started, at_ms });
        }
        after_ms = item.recorded_at_ms;
    }
    None
}

fn started_by(body: &Body) -> Option<Started> {
    if let Body::OwnTurn(OwnTurn::TaskEnded { ended }) = body {
        return Some(Started::Tasks(ended.clone()));
    }
    if matches!(body, Body::OwnTurn(_) | Body::TurnEnded { .. }) {
        return Some(Started::ByItself);
    }
    if matches!(body, Body::UserPrompt { .. } | Body::PromptTaken { .. }) {
        return Some(Started::Prompt);
    }
    matches!(body, Body::Assistant { .. } | Body::AgentUser { .. }).then_some(Started::Partway)
}
