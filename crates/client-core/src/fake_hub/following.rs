//! What a fake hub sends a client that follows through `Subscribe`, from what the world holds, as a hub sends it at
//! each level: where it stands first, then what the world's feed tells of that level, and nothing after, since nothing
//! here changes. And what clients follow now, for a test to read.

use std::collections::HashMap;
use std::os::unix::net::UnixStream;
use std::sync::Arc;

use parking_lot::Mutex;
use protocol::client::listed::{Listed, ReferenceObservations, SessionRecords, WorkspaceObservations};
use protocol::client::subscriptions::{Follow, LogFrom, Refused, Subscribe, Subscribed, Subscription};
use protocol::client::{ApiError, ClientResponse, ErrorCode, HubFrame, HubNotice, ObservationNotice};
use protocol::event::SessionEvent;
use protocol::model::{Level, Place, Seq, SessionId, WorkspaceId};

use super::github;
use super::logs::{log_from, places_from};
use super::serve::{Outcome, write};
use super::terminals;
use super::world::World;

/// What each subscription of each connection follows now, which a test shares before the hub is given the world, to
/// tell what a client follows and when, and to push live session events onto active subscriptions.
#[derive(Clone, Default)]
pub struct Following(Arc<Mutex<FollowingState>>);

#[derive(Default)]
struct FollowingState {
    levels: HashMap<(u64, u64), Level>,
    writers: HashMap<u64, Arc<Mutex<Arc<UnixStream>>>>,
}

impl Following {
    /// Whether some subscription follows what `of` says.
    pub fn any(&self, of: impl Fn(&Level) -> bool) -> bool {
        self.0.lock().levels.values().any(of)
    }

    /// How many subscriptions follow what `of` says.
    pub fn count(&self, of: impl Fn(&Level) -> bool) -> usize {
        self.0.lock().levels.values().filter(|level| of(level)).count()
    }

    /// Sends `event` on every active subscription following `session`, as the hub does when the agent records a live
    /// event while a client watches.
    pub fn send_event(&self, session: &SessionId, event: &SessionEvent) {
        let targets: Vec<_> = {
            let state = self.0.lock();
            state
                .levels
                .iter()
                .filter_map(|(&(connection, subscription_id), level)| {
                    matches!(level, Level::Session { id } if id == session)
                        .then(|| state.writers.get(&connection).cloned().map(|writer| (writer, subscription_id)))
                        .flatten()
                })
                .collect()
        };
        for (writer, subscription_id) in targets {
            write(&writer, std::iter::once(HubFrame::Event { subscription_id, event: event.clone() }));
        }
    }

    /// Sends a live `body` right after `last` on every active subscription following `last.session_id`, advancing
    /// `last`'s sequence, place, and timestamp, and returns the sent event.
    pub fn send_after(&self, last: &mut SessionEvent, body: protocol::event::EventBody) -> SessionEvent {
        last.seq = Seq::new(last.seq.get() + 1);
        last.place = Place::new(last.place.get() + 1);
        last.ts_ms += 1_000;
        let event = SessionEvent {
            session_id: last.session_id.clone(),
            seq: last.seq,
            ts_ms: last.ts_ms,
            run: None,
            subagent: None,
            place: last.place,
            body,
            interaction: protocol::model::InteractionMode::default(),
            raw: None,
        };
        self.send_event(&last.session_id, &event);
        event
    }

    /// Records the writer of `connection` so live events can be sent on its subscriptions.
    pub(super) fn connected(&self, connection: u64, writer: Arc<Mutex<Arc<UnixStream>>>) {
        self.0.lock().writers.insert(connection, writer);
    }

    /// Lets go of what connection `connection` followed, as it ends.
    pub(super) fn ended(&self, connection: u64) {
        let mut state = self.0.lock();
        state.levels.retain(|(of, _), _| *of != connection);
        state.writers.remove(&connection);
    }
}

/// Stops each subscription `subscribe` stops, then starts each it starts, with where each stands, all after the reply,
/// as a hub can send them, but for a workspace's list, which a hub queues before its reply, refusing what the world
/// doesn't have, as a hub does.
pub(super) fn subscribe(world: &World, connection: u64, subscribe: Subscribe) -> Outcome {
    let Subscribe { stop, start } = subscribe;
    let mut state = world.following.0.lock();
    for subscription_id in stop {
        state.levels.remove(&(connection, subscription_id));
    }
    let (mut refused, mut first, mut then) = (Vec::new(), Vec::new(), Vec::new());
    for Subscription { subscription_id, follow } in start {
        match stands(world, subscription_id, &follow) {
            Ok(sent) => {
                state.levels.insert((connection, subscription_id), follow.level());
                let (before, after): (Vec<_>, Vec<_>) = sent.into_iter().partition(is_workspace_list);
                first.extend(before);
                then.extend(after);
            }
            Err(error) => refused.push(Refused { subscription_id, error }),
        }
    }
    Outcome::Reply { first, response: ClientResponse::Subscribed(Subscribed { refused }), then }
}

/// Whether `frame` is a workspace's list, which a hub queues before its reply to `Subscribe`.
fn is_workspace_list(frame: &HubFrame) -> bool {
    matches!(frame, HubFrame::Listed { listed: Listed::Workspace(_), .. })
}

/// Where what `follow` follows stands, as the frames a hub sends first.
fn stands(world: &World, subscription_id: u64, follow: &Follow) -> Result<Vec<HubFrame>, ApiError> {
    match follow {
        Follow::Hub => Ok(hub(world, subscription_id)),
        Follow::Workspace { id } => {
            world.workspaces.iter().find(|workspace| workspace.id == *id).ok_or_else(|| not_found("workspace"))?;
            Ok(workspace(world, id, subscription_id))
        }
        Follow::Session { id, from } => {
            world.session(id)?;
            let records = SessionRecords {
                session_id: id.clone(),
                subagents: world.subagents_of(id),
                proposals: world.proposals.get(id).cloned().unwrap_or_default(),
                replies_heard: world.replies_heard_of(id)?,
                observations: world.observations_at(&Level::Session { id: id.clone() }),
                rev: world.listed_at,
            };
            let listed = HubFrame::Listed { subscription_id, listed: Listed::Session(records) };
            let log = match from {
                None => log_from(world, id, Seq::new(1), subscription_id),
                Some(LogFrom::Seq { seq }) => log_from(world, id, *seq, subscription_id),
                Some(LogFrom::Place { subagent, place }) => {
                    let subagent = world.subagent_named(id, subagent.as_ref());
                    places_from(world, id, subagent.as_ref(), (*place).max(Place::new(1)), subscription_id)
                }
                Some(LogFrom::Unknown) => return Err(ApiError::new(ErrorCode::Unsupported, "a place it doesn't know")),
            };
            Ok(std::iter::once(listed).chain(log).collect())
        }
        Follow::Terminal { id } => terminals::pictures(world, id, subscription_id),
        Follow::Reference { reference } => {
            let observations = github::reference_observed(world, reference);
            let listed = ReferenceObservations { reference: reference.clone(), observations, rev: world.listed_at };
            Ok(vec![HubFrame::Listed { subscription_id, listed: Listed::Reference(listed) }])
        }
        Follow::Unknown => Err(ApiError::new(ErrorCode::Unsupported, "a level a fake hub doesn't know")),
    }
}

/// Every record and the hub's observations, with how every workspace's own pull request stands, then what the feed
/// says of the hub's level.
fn hub(world: &World, subscription_id: u64) -> Vec<HubFrame> {
    let mut records = world.records();
    records.observations = world.observations_at(&Level::Hub);
    records.observations.extend(github::own_observed(world));
    let listed = HubFrame::Listed { subscription_id, listed: Listed::Hub(Box::new(records)) };
    std::iter::once(listed).chain(told(world, &Level::Hub, subscription_id)).collect()
}

/// The workspace `id`'s own observations, with what GitHub says of its pull request, then what the feed says of its
/// level.
fn workspace(world: &World, id: &WorkspaceId, subscription_id: u64) -> Vec<HubFrame> {
    let level = Level::Workspace { id: id.clone() };
    let mut observations = world.observations_at(&level);
    observations.extend(github::workspace_observed(world, id));
    let listed =
        Listed::Workspace(WorkspaceObservations { workspace_id: id.clone(), observations, rev: world.listed_at });
    std::iter::once(HubFrame::Listed { subscription_id, listed }).chain(told(world, &level, subscription_id)).collect()
}

/// What the world's feed tells of `level`, as notices on subscription `subscription_id`.
fn told(world: &World, level: &Level, subscription_id: u64) -> impl Iterator<Item = HubFrame> {
    let of_level =
        (world.feed.iter()).filter(move |notice| HubNotice::from((*notice).clone()).level().as_ref() == Some(level));
    of_level.map(move |notice: &ObservationNotice| HubFrame::Notice { subscription_id, notice: notice.clone().into() })
}

pub(super) fn not_found(what: &str) -> ApiError {
    ApiError::new(ErrorCode::NotFound, format!("a fake hub has no such {what}"))
}
