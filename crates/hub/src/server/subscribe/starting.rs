use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use protocol::client::github::MOST_REFERENCES_SHOWN;
use protocol::client::subscriptions::{MOST_PROPOSALS_SHOWN, Refused, Subject, Subscribe, Subscribed, Subscription};
use protocol::client::{ApiError, ErrorCode};

use super::chip_level::Chip;
use super::hub_level;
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
    let Some(followed) = followed else { return Err(unknown_level()) };
    let feeding = feeding(hub, connection, subscription_id, subject).await?;
    let task = tokio::spawn(feeding).abort_handle();
    let subscription = subscribing::Served::new(hub, followed, task);
    connection.subscriptions.lock().insert(subscription_id, subscription);
    Ok(())
}

async fn feeding(
    hub: &Arc<Hub>,
    connection: &Connection,
    subscription_id: u64,
    subject: Subject,
) -> Result<Feeding, ApiError> {
    let (frames, closer) = (connection.frames.clone(), connection.closer.clone());
    match subject {
        Subject::Hub => hub_level::feeding(hub, subscription_id, frames, closer).await,
        Subject::Terminal { id } => {
            let watcher = hub.terminal_watch(&id)?;
            Ok(Box::pin(Watching { subscription_id, frames: connection.feed() }.watch(watcher)))
        }
        Subject::Reference { reference } => {
            Chip::Reference(reference).feeding(hub, subscription_id, frames, closer).await
        }
        Subject::Proposal { id } => Chip::Proposal(id).feeding(hub, subscription_id, frames, closer).await,
        Subject::Unknown => Err(unknown_level()),
    }
}

fn unknown_level() -> ApiError {
    ApiError::new(ErrorCode::Unsupported, "a level this hub doesn't know")
}
