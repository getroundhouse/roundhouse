use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use protocol::client::github::MOST_REFERENCES_SHOWN;
use protocol::client::subscriptions::{MOST_PROPOSALS_SHOWN, Refused, Subject, Subscribe, Subscribed, Subscription};
use protocol::client::{ApiError, ErrorCode};
use tokio::sync::oneshot;

use super::chip_level::Chip;
use super::{hub_level, session_level, workspace_level};
use crate::hub::{Followed, Hub};
use crate::server::Connection;
use crate::server::subscribing::{self, taken, unsubscribe};
use crate::server::terminals::Watching;

pub(super) type Feeding = Pin<Box<dyn Future<Output = ()> + Send>>;

/// Stops first, then starts in order, and says which it couldn't start.
pub(in crate::server) async fn subscribe(hub: &Arc<Hub>, connection: &Connection, asked: Subscribe) -> Subscribed {
    let Subscribe { stop, start } = asked;
    for subscription_id in stop {
        unsubscribe(connection, subscription_id);
    }
    let mut refused = Vec::new();
    for Subscription { subscription_id, subject } in start {
        if let Err(error) = start_one(hub, connection, subscription_id, subject).await {
            refused.push(Refused { subscription_id, error });
        }
    }
    Subscribed { refused }
}

/// Starts a subscription, unless the connection already follows the same under its ID, as when a request is sent
/// again.
async fn start_one(
    hub: &Arc<Hub>,
    connection: &Connection,
    subscription_id: u64,
    subject: Subject,
) -> Result<(), ApiError> {
    // `None` for a level from a newer client, which is refused once it's known not to take a taken ID.
    let followed = Followed::try_from(&subject.level()).ok();
    {
        let subscriptions = connection.subscriptions.lock();
        match subscriptions.get(&subscription_id) {
            Some(subscription) if followed.as_ref() == Some(&subscription.followed) => return Ok(()),
            Some(_) => return Err(taken(subscription_id)),
            None => {}
        }
        if matches!(followed, Some(Followed::Proposal(_)))
            && subscriptions.values().filter(|s| matches!(s.followed, Followed::Proposal(_))).count()
                >= MOST_PROPOSALS_SHOWN
        {
            return Err(ApiError::new(ErrorCode::InvalidRequest, "too many proposal subscriptions"));
        }
        let references = subscriptions.values().filter(|s| matches!(s.followed, Followed::Reference(_))).count();
        if matches!(followed, Some(Followed::Reference(_))) && references >= MOST_REFERENCES_SHOWN {
            let message = format!("over {MOST_REFERENCES_SHOWN} issues and pull requests followed on one connection");
            return Err(ApiError::new(ErrorCode::InvalidRequest, message));
        }
    }
    let Some(followed) = followed else { return Err(unknown("a level")) };
    let Started { feeding, listed } = feeding(hub, connection, subscription_id, subject).await?;
    let task = tokio::spawn(feeding).abort_handle();
    let subscription = subscribing::Served::new(hub, followed, task);
    connection.subscriptions.lock().insert(subscription_id, subscription);
    // Only an error once the subscription has stopped, as another kind of request can stop it, which leaves no list to
    // wait for.
    if let Some(listed) = listed {
        let _ = listed.await;
    }
    Ok(())
}

/// A feeding started, with what says that the list is queued, at a level whose list is queued before the reply to its
/// `Subscribe`.
struct Started {
    feeding: Feeding,
    listed: Option<oneshot::Receiver<()>>,
}

impl From<Feeding> for Started {
    fn from(feeding: Feeding) -> Self {
        Self { feeding, listed: None }
    }
}

/// Refused with `NotFound` for what the hub doesn't have, and `Unsupported` for a level, or a place in a log, it
/// doesn't know.
async fn feeding(
    hub: &Arc<Hub>,
    connection: &Connection,
    subscription_id: u64,
    subject: Subject,
) -> Result<Started, ApiError> {
    let (frames, closer) = (connection.frames.clone(), connection.closer.clone());
    Ok(match subject {
        Subject::Hub => hub_level::feeding(hub, subscription_id, frames, closer).await?.into(),
        Subject::Workspace { id } => {
            let (feeding, listed) = workspace_level::feeding(hub, id, subscription_id, frames, closer).await?;
            Started { feeding, listed: Some(listed) }
        }
        Subject::Session { id, from } => {
            session_level::feeding(hub, id, from, subscription_id, connection.feed(), closer).await?.into()
        }
        Subject::Terminal { id } => {
            let watcher = hub.terminal_watch(&id)?;
            let feeding: Feeding = Box::pin(Watching { subscription_id, frames: connection.feed() }.watch(watcher));
            feeding.into()
        }
        Subject::Reference { reference } => {
            Chip::Reference(reference).feeding(hub, subscription_id, frames, closer).await?.into()
        }
        Subject::Proposal { id } => Chip::Proposal(id).feeding(hub, subscription_id, frames, closer).await?.into(),
        Subject::Unknown => return Err(unknown("a level")),
    })
}

pub(super) fn unknown(what: &str) -> ApiError {
    ApiError::new(ErrorCode::Unsupported, format!("{what} this hub doesn't know"))
}
