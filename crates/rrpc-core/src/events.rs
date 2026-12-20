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

/// `Publishers` assigns both IDs when it creates a stream for a peer, method and arguments.
/// A custom producer must change the generation when it loses that stream's history.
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

impl<E, P: Copy + Into<u64>> Event<E, P> {
    pub fn cursor(&self) -> Cursor {
        Cursor { source: self.source, through: self.position.into() }
    }
}

#[derive(Clone, Copy)]
pub struct EventPolicy {
    pub method: &'static str,
    pub processing: Processing,
}

impl EventPolicy {
    pub fn validate<E, P>(&self, event: &Event<E, P>) -> Result<()> {
        if event.method != self.method {
            return Err(Error::Malformed);
        }
        Ok(())
    }
}

/// A generated subscription and its encoded arguments identify one stream within a peer.
pub struct Topic<E, P> {
    pub policy: EventPolicy,
    pub arguments: Result<Vec<u8>>,
    marker: std::marker::PhantomData<fn() -> (E, P)>,
}

impl<E, P> Topic<E, P> {
    #[doc(hidden)]
    pub fn new(policy: EventPolicy, arguments: Result<Vec<u8>>) -> Self {
        Self { policy, arguments, marker: std::marker::PhantomData }
    }
}
