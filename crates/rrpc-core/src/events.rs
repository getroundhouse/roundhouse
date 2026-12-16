use std::collections::{BTreeMap, BTreeSet};

use minicbor::{Decode, Encode};

use crate::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Processing {
    BestEffort,
    AtMostOnce,
    AtLeastOnce,
    ExactlyOnce,
}

impl Processing {
    pub fn retained(self) -> bool {
        matches!(self, Self::AtLeastOnce | Self::ExactlyOnce)
    }

    pub fn deduplicated(self) -> bool {
        matches!(self, Self::AtMostOnce | Self::ExactlyOnce)
    }
}

/// Allocate a distinct source for each producer, method, scope and designated consumer.
/// Replace the generation whenever the retained history is lost.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Encode, Decode)]
#[cbor(map)]
pub struct SourceId {
    #[n(1)]
    pub source: [u8; 16],
    #[n(2)]
    pub generation: [u8; 16],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Encode, Decode)]
#[cbor(map)]
pub struct Cursor {
    #[n(1)]
    pub source: SourceId,
    #[n(2)]
    pub through: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Encode, Decode)]
#[cbor(map)]
pub struct Step {
    #[n(1)]
    pub key: Vec<u8>,
    #[n(2)]
    pub number: u64,
}

#[derive(Debug, Clone, Encode, Decode)]
#[cbor(map)]
pub struct Event<E, P> {
    #[n(5)]
    pub method: String,
    #[n(1)]
    pub source: SourceId,
    #[n(2)]
    pub position: P,
    #[n(3)]
    pub value: E,
    #[n(4)]
    pub step: Option<Step>,
}

#[derive(Debug, Clone, Encode, Decode)]
#[cbor(map)]
pub struct History<E, P> {
    #[n(1)]
    pub after: Cursor,
    #[n(2)]
    pub events: Vec<Event<E, P>>,
}

impl<E, P: Copy + Into<u64>> History<E, P> {
    pub fn end(&self) -> Result<Cursor> {
        let mut cursor = self.after;
        for event in &self.events {
            cursor = cursor.advance(event.source, event.position.into())?;
        }
        Ok(cursor)
    }
}

impl Cursor {
    pub fn advance(self, source: SourceId, n: u64) -> Result<Self> {
        if self.source != source {
            return Err(Error::GenerationLost);
        }
        if self.through.checked_add(1) != Some(n) {
            return Err(Error::Lagged);
        }
        Ok(Self { source, through: n })
    }
}

#[derive(Default, Clone, Encode, Decode)]
#[cbor(map)]
struct Prefix {
    #[n(1)]
    through: u64,
    #[n(2)]
    pending: BTreeSet<u64>,
}

/// Load this state inside the application transaction. Persist an applied result,
/// this inbox and the effect together. Only release after the commit succeeds.
#[derive(Default, Clone, Encode, Decode)]
#[cbor(map)]
pub struct Inbox {
    #[n(1)]
    sources: BTreeMap<SourceId, Prefix>,
    #[n(2)]
    steps: BTreeMap<Vec<u8>, u64>,
}

#[must_use]
pub enum Handling {
    Apply(Cursor),
    Duplicate(Cursor),
    WaitingFor(u64),
}

impl Inbox {
    pub fn cursor(&self, source: SourceId) -> Cursor {
        Cursor { source, through: self.sources.get(&source).map_or(0, |s| s.through) }
    }

    /// Steps order dependent effects across sources. Independent positions can
    /// commit above a gap, but only the contiguous prefix is releasable.
    pub fn handle<E, P: Copy + Into<u64>>(&mut self, event: &Event<E, P>, policy: &EventPolicy<E>) -> Result<Handling> {
        policy.validate(event)?;
        let processing = policy.processing;
        let source = event.source;
        let n = event.position.into();
        if n == 0 {
            return Err(Error::Malformed);
        }
        let cursor = self.cursor(source);
        let duplicate = n <= cursor.through || self.sources.get(&source).is_some_and(|s| s.pending.contains(&n));
        if duplicate && processing.deduplicated() {
            return Ok(Handling::Duplicate(cursor));
        }
        if let Some(step) = &event.step {
            let expected = self.steps.get(&step.key).copied().unwrap_or(0).checked_add(1).ok_or(Error::Malformed)?;
            if step.number > expected {
                return Ok(Handling::WaitingFor(expected));
            }
            if step.number < expected && !duplicate {
                return Err(Error::Conflict);
            }
            if !duplicate {
                self.steps.insert(step.key.clone(), step.number);
            }
        }
        if processing == Processing::BestEffort {
            return Ok(Handling::Apply(cursor));
        }
        let prefix = self.sources.entry(source).or_default();
        if !duplicate {
            prefix.pending.insert(n);
            while let Some(next) = prefix.through.checked_add(1) {
                if !prefix.pending.remove(&next) {
                    break;
                }
                prefix.through = next;
            }
        }
        Ok(Handling::Apply(self.cursor(source)))
    }
}

type OrderKey<E> = fn(&E) -> Result<Vec<u8>>;

pub struct EventPolicy<E> {
    pub method: &'static str,
    pub processing: Processing,
    pub ordering: Option<OrderKey<E>>,
}
