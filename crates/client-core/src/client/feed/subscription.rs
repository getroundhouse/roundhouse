use std::sync::{Arc, OnceLock};

use parking_lot::Mutex;
use protocol::client::HubNotice;
use protocol::client::admin::AgentList;
use protocol::client::listed::Listed;
use protocol::client::subscriptions::Subject;
use protocol::model::{Observation, ObservationKey, RecordKey, WorkspaceId};

use super::super::follow::{FollowError, Following, Reach, Source};
use super::super::workspace_reads::{FollowedTerminals, FollowedWorkspace, Workspaces};
use super::super::{ChipFeed, ClientError, Connection, Lists, Result, Subscription, SubscriptionItem};
use super::required::Required;
use crate::Agents;
use crate::records::{HubRecords, Snapshot};

/// Follows the hub until every clone of this has gone.
#[derive(Clone)]
pub struct RecordsFeed {
    pub(super) follow: Following<HubRecords>,
    chips: ChipFeed,
    lists: Arc<Mutex<Lists>>,
    workspaces: Arc<OnceLock<Workspaces>>,
}

impl RecordsFeed {
    /// Starts both the hub feed and the workspace directory. Each publishes its own first snapshot.
    pub fn start(connection: &Connection) -> RecordsFeed {
        let recorder = connection.inner.lasting.lock().recorder.clone();
        let lists = Arc::new(Mutex::new(Lists::new(recorder)));
        Lists::connected(&lists, connection);
        RecordsFeed::started(Some(connection), lists)
    }

    /// With no `connection`, it waits for one given to [`RecordsFeed::reconnect`]. `lists` goes on to each connection
    /// before this does.
    pub(crate) fn started(connection: Option<&Connection>, lists: Arc<Mutex<Lists>>) -> RecordsFeed {
        let mut initial = HubRecords::default();
        if let Some(connection) = connection {
            connection.inner.folding.attach(&mut initial);
        }
        let records = Following::unstarted(initial);
        let chips = ChipFeed::start(connection, records.reach(), lists.clone());
        let source = RecordsSource { lists: lists.clone(), required: None };
        let follow = records.start(connection, || source);
        let feed = RecordsFeed { follow, chips, lists, workspaces: Arc::default() };
        if let Some(connection) = connection {
            connection.inner.folding.reach(&feed.follow);
            feed.read_directory();
        }
        feed
    }

    /// It holds one signal at a time, so a slow reader never falls behind. Each signal goes to one receiver, so one
    /// reader listens, however many clones read.
    pub fn changed(&self) -> &flume::Receiver<()> {
        &self.follow.changed
    }

    /// Made once for each change, however many views ask, so asking again with nothing changed costs a pointer.
    pub fn snapshot(&self) -> Snapshot {
        self.follow.read(HubRecords::snapshot)
    }

    /// The first list of each level on it replaces what's held of that level, since it may be to another hub. Call it
    /// before anything that follows a chat carries on on `connection`, since what that takes in goes into the same
    /// copy.
    pub(crate) fn reconnect(&self, connection: &Connection) {
        self.follow.quietly(|records| {
            records.connected_again();
            connection.inner.folding.attach(records);
        });
        connection.inner.folding.reach(&self.follow);
        self.follow.reconnect(connection);
        self.chips.reconnect(connection);
    }

    /// Command-only connections and the link's startup check don't need the directory.
    pub(crate) fn read_directory(&self) {
        self.workspace_reads();
    }

    fn workspace_reads(&self) -> &Workspaces {
        self.workspaces.get_or_init(|| Workspaces::start(self.lists.clone(), self.follow.reach()))
    }

    /// Follows the workspace until the handle this returns, and every other kept on it, is dropped.
    pub fn follow_workspace(&self, id: &WorkspaceId) -> FollowedWorkspace {
        self.workspace_reads().follow(id)
    }

    pub fn follow_terminals(&self, id: &WorkspaceId) -> FollowedTerminals {
        self.workspace_reads().terminals(id)
    }

    /// A handle that doesn't keep the copy followed, for records that come another way, as a chat's records do.
    pub(in crate::client) fn reach(&self) -> Reach<HubRecords> {
        self.follow.reach()
    }

    pub fn chips(&self) -> ChipFeed {
        self.chips.clone()
    }

    /// True once it has caught up on a connection, and false from when that connection goes, or following
    /// fails, until it has caught up on a new one.
    pub fn connected(&self) -> bool {
        self.follow.connected()
    }

    pub fn take_errors(&self) -> Vec<FollowError> {
        self.follow.take_errors()
    }
}

struct RecordsSource {
    lists: Arc<Mutex<Lists>>,
    required: Option<Required>,
}

impl Source for RecordsSource {
    type Held = HubRecords;

    /// Takes in the list the hub sends first before it returns, so it's caught up once it has.
    fn resume(&mut self, connection: &Connection, held: &Mutex<HubRecords>) -> Result<Subscription> {
        // Once queued as a FollowError, a denial no longer identifies the connection it came from.
        let refused = |error: &ClientError| {
            if error.is_unauthorized()
                && let Some(application) = connection.inner.application.get()
            {
                application.ended(true);
            }
        };
        let subscription = connection.follow(Subject::Hub).inspect_err(refused)?;
        // Taken in with the records on each connection, since it may be to another hub, so a view that has a chat's
        // record has what its agent offers.
        let agents = if connection.has_application() {
            self.required.get_or_insert_with(|| Required::follow(&self.lists)).wait(connection)
        } else {
            // Goes at client protocol 7. A connection negotiated on 6 has only the JSON request.
            Agents::said(connection.call(AgentList).map(|answer| answer.agents))
        };
        let agents = agents.inspect_err(refused)?;
        {
            let mut records = held.lock();
            if !connection.inner.folding.owns(&records) {
                return Err(rrpc::Error::Disconnected.into());
            }
            records.set_agents(agents);
        }
        for item in &subscription.items {
            if let SubscriptionItem::Listed(listed) = &item
                && let Listed::Hub(_) = **listed
            {
                self.apply(connection, held, item)?;
                return Ok(subscription);
            }
            self.apply(connection, held, item)?;
        }
        // Its channel closed before the list came, as when the connection goes.
        Err(rrpc::Error::Disconnected.into())
    }

    fn apply(&mut self, connection: &Connection, held: &Mutex<HubRecords>, item: SubscriptionItem) -> Result<bool> {
        receive(connection, &mut held.lock(), item)
    }

    /// Everything it holds comes from the hub's level, which needs nothing asked.
    fn asked(&mut self, _: Option<&Connection>, _: &Mutex<HubRecords>, _: &dyn Fn()) -> Result<bool> {
        Ok(false)
    }
}

pub(super) fn receive(connection: &Connection, held: &mut HubRecords, item: SubscriptionItem) -> Result<bool> {
    if !connection.inner.folding.owns(held) {
        return Err(rrpc::Error::Disconnected.into());
    }
    Ok(match item {
        SubscriptionItem::Listed(listed) => match *listed {
            Listed::Hub(mut records) => {
                // Goes at client protocol 7. AgentCatalog.current is the only
                // source for these entries, even when the optional read failed.
                if connection.has_application() {
                    records.model_lists.clear();
                    records.observations.retain(|o| !matches!(o, Observation::ModelCatalog { .. }));
                }
                held.apply_list(*records)
            }
            Listed::Reference(_) | Listed::Proposal(_) | Listed::Unknown => false,
        },
        SubscriptionItem::Notice(notice) => {
            if connection.has_application()
                && matches!(
                    &*notice,
                    HubNotice::ModelList(_)
                        | HubNotice::Removed { record: RecordKey::ModelList(_), .. }
                        | HubNotice::Observation(Observation::ModelCatalog { .. })
                        | HubNotice::ObservationRemoved { observation: ObservationKey::ModelCatalog { .. }, .. }
                )
            {
                return Ok(false);
            }
            held.apply_notice(*notice)
        }
        SubscriptionItem::Terminal(_) | SubscriptionItem::TerminalPicture(_) => false,
    })
}
