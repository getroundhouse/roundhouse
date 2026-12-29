use std::sync::Arc;

use protocol::client::ClientRequest;
use protocol::client::agent_catalog::Catalog;
use protocol::client::machines::{MachineInfo, MachinesClient, ReadBuildLog};
use protocol::client::switches::{HubSwitchesClient, SetOutcome, Switch, Switches};
use protocol::client::v7::ClientToHub;
use protocol::model::{AgentDescription, Rev};
use rrpc::{Delivery, Error, Generation, Incoming, Opening, Pending, Result, Task};

use super::stand_ins::{NEVER, Tries, doesnt_know, listing};
use crate::client::queries::{Peer, Query, schedule};
use crate::link::{Link, LinkState, Waits};
use crate::stand_in_hub::StandIn;
use crate::{ClientError, Connection, ListWatch};

struct CatalogPeer(flume::Sender<Query>);

impl rrpc::Link for CatalogPeer {
    fn enqueue(&self, request: rrpc::Request) -> Result<Pending<Vec<u8>>> {
        rrpc::Link::enqueue(&Peer(self.0.clone()), request)
    }

    fn exchange(&self, request: rrpc::Request) -> Task<'_, Opening> {
        let send = self.0.clone();
        Box::pin(async move {
            let (respond, response) = flume::bounded(1);
            let next = request.watching.then(|| Box::new(Idle) as Box<dyn Incoming>);
            send.send(Query { request, respond }).unwrap();
            let initial = response.recv_async().await.unwrap()?;
            Ok(Opening::Accepted { initial, through: 1, next })
        })
    }
}

struct Idle;

impl Generation for Idle {
    fn current(&self) -> bool {
        true
    }

    fn ended(&self) -> Task<'_, ()> {
        Box::pin(std::future::pending())
    }
}

impl Incoming for Idle {
    fn generation(&self) -> Result<Arc<dyn Generation>> {
        Ok(Arc::new(Idle))
    }

    fn ready(&self) -> bool {
        true
    }

    fn next(&mut self) -> Task<'_, Delivery> {
        Box::pin(std::future::pending())
    }
}

fn encoded_catalog(agents: Vec<AgentDescription>) -> Result<Vec<u8>> {
    rrpc::encode(Catalog {
        preferences: None,
        through: Rev::new(1),
        agents,
        entries: Vec::new(),
        defaults: Vec::new(),
        availability: None,
    })
}

fn open() -> (Connection, flume::Receiver<Query>, flume::Receiver<ClientRequest>) {
    let (connection, control) = StandIn::default()
        .dialed_as("phone")
        .connect_pipe("test", |request| {
            if let ClientRequest::Subscribe(start) = request {
                return listing(&start);
            }
            doesnt_know()
        })
        .unwrap();
    let (send, reads) = flume::unbounded();
    connection.use_client_seven(ClientToHub::client(CatalogPeer(send)), schedule).unwrap();
    (connection, reads, control)
}

fn opening_reads(calls: &flume::Receiver<Query>) -> (Query, Query) {
    let receive = || calls.recv_timeout(waiting::LIMIT).unwrap();
    let (a, b) = (receive(), receive());
    let (catalog, watch) = if a.request.watching { (b, a) } else { (a, b) };
    assert_eq!(catalog.request.method.name, "AgentCatalog.current");
    assert!(!catalog.request.watching);
    assert_eq!(watch.request.method.name, "HubSwitches.current");
    assert!(watch.request.watching);
    (catalog, watch)
}

#[test]
fn settings_work_while_the_catalog_holds_up_records_on_each_connection() {
    let (first, original, first_control) = open();
    let (second, replacement, second_control) = open();
    let tries = Tries::of(vec![Ok(first), Ok(second)]);
    let link = Link::start_waiting(tries, Waits::retrying(NEVER, NEVER));
    let hub = link.hub();
    let mut info = hub.client::<MachinesClient>().info();
    let switches = hub.client::<HubSwitchesClient>();
    let current = ListWatch::new(switches.current());

    let mut check = |calls: &flume::Receiver<Query>, control: &flume::Receiver<ClientRequest>, keep_awake| {
        let (catalog, watch) = opening_reads(calls);
        let values = Switches {
            through: Rev::new(1),
            keep_awake,
            allow_asked_in_full_access: None,
            browser_on: None,
            computer_on: None,
            auto_update: None,
            codex_apps_on: None,
            local_project_github: None,
            usage_credit_models: None,
            public_address_on: None,
            keep_titles_up_to_date: None,
            local_project_aws: None,
        };
        watch.respond.send(rrpc::encode(values)).unwrap();
        waiting::thread::wait("the switch list to arrive", || current.fresh().unwrap().as_deref() == Some(&values));

        assert!(info.needs_refresh());
        let query = info.refresh();
        let read = calls.try_recv().unwrap();
        assert_eq!(read.request.method.name, "Machines.info");
        let machine = MachineInfo { hub: "hub".into(), name: "Studio".into(), installations: vec![], logins: vec![] };
        read.respond.send(rrpc::encode(&machine)).unwrap();
        assert_eq!(query.wait().unwrap(), machine);
        assert!(info.current());

        let command = switches.set(Switch::KeepAwake, !keep_awake).enqueue().unwrap();
        let edit = calls.try_recv().unwrap();
        assert_eq!(edit.request.method.name, "HubSwitches.set");
        assert_eq!(edit.request.input, rrpc::encode((Switch::KeepAwake, !keep_awake)).unwrap());
        edit.respond.send(rrpc::encode(SetOutcome::Applied)).unwrap();
        assert_eq!(command.wait(), Ok(SetOutcome::Applied));

        assert!(!hub.caught_up());
        let legacy = hub.ask(ReadBuildLog { project: "p".into(), image: "i".into() }).wait();
        assert!(matches!(legacy, Err(ClientError::Rpc(Error::Disconnected))));
        catalog.respond.send(encoded_catalog(vec![])).unwrap();
        waiting::thread::wait("the records to catch up", || hub.caught_up());
        assert!(!info.needs_refresh());
        assert!(calls.is_empty());
        assert!(!control.try_iter().any(|request| matches!(request, ClientRequest::ReadBuildLog(_))));
    };

    check(&original, &first_control, false);
    link.connect_now();
    check(&replacement, &second_control, true);
    assert!(original.is_empty());
}

#[test]
fn a_late_catalog_cannot_populate_or_stop_a_replacement_connection() {
    let old = encoded_catalog(vec![protocol::fixtures::claude()]);
    for (answer, unavailable) in
        [(old, Err(Error::Unsupported)), (Err(Error::Unauthorized), encoded_catalog(Vec::new()))]
    {
        let (first, original, _) = open();
        let (second, replacement, control) = open();
        let tries = Tries::of(vec![Ok(first.clone()), Ok(second)]);
        let link = Link::start_waiting(tries, Waits::retrying(NEVER, NEVER));
        let hub = link.hub();
        let late = original.recv_timeout(waiting::LIMIT).unwrap();
        assert_eq!(late.request.method.name, "AgentCatalog.current");

        link.connect_now();
        waiting::thread::wait("the first connection stayed open", || first.is_disconnected());
        late.respond.send(answer).unwrap();
        let read = replacement.recv_timeout(waiting::LIMIT).unwrap();

        let records = hub.records().unwrap();
        assert!(!hub.caught_up());
        assert!(records.snapshot().agents().described().is_empty());
        read.respond.send(unavailable).unwrap();
        waiting::thread::wait("an unavailable catalog blocked the records", || hub.caught_up());
        assert!(records.connected());
        assert!(records.snapshot().agents().described().is_empty());
        assert!(!control.try_iter().any(|request| request == ClientRequest::AgentList));
        assert!(replacement.is_empty());
    }
}

#[test]
fn a_revoked_device_cannot_become_ready_with_an_empty_catalog() {
    let (connection, queries, control) = open();
    let tries = Tries::of(vec![Ok(connection)]);
    let link = Link::start_waiting(tries, Waits::retrying(NEVER, NEVER));
    let read = queries.recv_timeout(waiting::LIMIT).unwrap();

    read.respond.send(Err(Error::Unauthorized)).unwrap();

    waiting::thread::wait("revocation did not stop startup", || matches!(link.state(), LinkState::Stopped(_)));
    assert!(!link.hub().caught_up());
    assert!(!control.try_iter().any(|request| request == ClientRequest::AgentList));
}
