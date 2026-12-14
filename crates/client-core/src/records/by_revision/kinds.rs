use protocol::model::{Level, Observation, ObservationKey, ProposalId, Record, RecordKey, Rev, SessionId};

use super::Revised;
use crate::records::of_session::OfSession;

impl Revised for Record {
    type Key = RecordKey;

    fn key(&self) -> Option<RecordKey> {
        Some(Record::key(self))
    }

    fn rev(&self) -> Rev {
        Record::rev(self)
    }

    /// Those listed by session are kept apart, so every kind here is listed at the hub's level.
    fn level(_: &RecordKey) -> Option<Level> {
        Some(Level::Hub)
    }
}

impl Revised for Observation {
    type Key = ObservationKey;

    fn key(&self) -> Option<ObservationKey> {
        Some(Observation::key(self)).filter(|key| *key != ObservationKey::Unknown)
    }

    fn rev(&self) -> Rev {
        Observation::rev(self)
    }

    fn level(key: &ObservationKey) -> Option<Level> {
        key.level()
    }
}

impl<R: OfSession> Revised for R {
    type Key = (SessionId, R::Id);

    fn key(&self) -> Option<Self::Key> {
        Some((self.session().clone(), self.id()))
    }

    fn rev(&self) -> Rev {
        OfSession::rev(self)
    }

    fn level((session, _): &Self::Key) -> Option<Level> {
        Some(Level::Session { id: session.clone() })
    }
}

impl Revised for protocol::client::listed::ProposalListing {
    type Key = ProposalId;

    fn key(&self) -> Option<ProposalId> {
        Some(self.id.clone())
    }

    fn rev(&self) -> Rev {
        self.rev
    }

    fn level(id: &ProposalId) -> Option<Level> {
        Some(Level::Proposal { id: id.clone() })
    }
}
