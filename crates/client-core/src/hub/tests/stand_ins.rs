use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use protocol::client::listed::Listed;
use protocol::client::subscriptions::{Subject, Subscribe};
use protocol::client::{ApiError, ErrorCode, HubFrame, ReplyOutcome};

use crate::link::{Connect, Lost, Refused};
use crate::stand_in_hub::{self, Does};
use crate::{ClientError, Connection};

pub(super) const TIMEOUT: Duration = Duration::from_secs(10);
/// Longer than any test runs, so the link tries again only when it's asked to.
pub(super) const NEVER: Duration = Duration::from_secs(600);

/// Each try gets the next of these, in turn, and fails as a hub that can't be reached does once they've all been tried.
#[derive(Clone)]
pub(super) struct Tries(Arc<Mutex<Vec<Result<Connection, ClientError>>>>);

impl Tries {
    pub(super) fn of(each: Vec<Result<Connection, ClientError>>) -> Tries {
        Tries(Arc::new(Mutex::new(each.into_iter().rev().collect())))
    }
}

impl Connect for Tries {
    type Failure = String;
    type With = ();

    fn connect(&mut self) -> Result<(Connection, ()), Refused<String>> {
        match self.0.lock().pop().unwrap_or(Err(ClientError::Disconnected)) {
            Ok(client) => Ok((client, ())),
            Err(error) => Err(Refused::by(&error, error.to_string())),
        }
    }

    fn lost(&self, lost: &Lost) -> String {
        lost.to_string()
    }
}

/// Lists the hub's records, and sends nothing for anything else followed, such as a terminal.
pub(super) fn listing(subscribe: &Subscribe) -> Does {
    stand_in_hub::subscribed(subscribe, |subscription_id, subject| {
        let listed = (*subject == Subject::Hub).then(|| Listed::Hub(Box::default()));
        Vec::from_iter(listed.map(|listed| HubFrame::Listed { subscription_id, listed }))
    })
}

pub(super) fn doesnt_know() -> Does {
    Does::Answers(Box::new(ReplyOutcome::Error(ApiError::new(ErrorCode::Unsupported, "refused"))))
}
