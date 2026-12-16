use std::time::{Instant, SystemTime};

use protocol::client::ClientRequest;
use protocol::client::projects::{Change, Edit, ProjectList, RPC_TIMEOUT, Rename, Summary};
use protocol::model::Rev;
use rrpc::{Error, OperationId, Update};

use super::watch::apply;
use super::{ProjectLink, ProjectWatch};
use crate::stand_in_hub::{self, Does};

fn row(id: &str, name: &str, revision: u64) -> Summary {
    Summary { id: id.into(), name: name.to_owned(), revision: Rev::new(revision) }
}

#[test]
fn apply_the_whole_batch_then_advance_and_keep_stale_edits_out_after_removal() {
    let mut list = ProjectList { through: Rev::new(1), projects: vec![row("a", "Alpha", 1)] };
    let change = Change {
        through: Rev::new(4),
        first: Edit::Replace(row("a", "Zulu", 2)),
        rest: vec![Edit::Replace(row("c", "Beta", 3)), Edit::Replace(row("b", "Beta", 4))],
    };
    apply(&mut list, Update::Value(change), Rev::new(4)).unwrap();
    assert_eq!(list.projects, [row("b", "Beta", 4), row("c", "Beta", 3), row("a", "Zulu", 2)]);
    let removed = Change { through: Rev::new(5), first: Edit::Removed("a".into()), rest: vec![] };
    apply(&mut list, Update::Value(removed.clone()), Rev::new(5)).unwrap();
    let stale = Change { through: Rev::new(6), first: Edit::Replace(row("a", "Alpha", 1)), rest: vec![] };
    apply(&mut list, Update::Value(stale), Rev::new(6)).unwrap();
    assert_eq!(list.projects.len(), 2);
    let recovered = ProjectList { through: Rev::new(7), projects: vec![row("a", "New", 7)] };
    apply(&mut list, Update::Replace(recovered.clone()), Rev::new(7)).unwrap();
    assert_eq!(apply(&mut list, Update::Value(removed), Rev::new(5)), Err(Error::Lagged));
    assert_eq!(list, recovered);
    apply(&mut list, Update::Progress, Rev::new(8)).unwrap();
    assert_eq!(list.through, Rev::new(8));
    assert_eq!(list.projects, recovered.projects);
    let opening = ProjectWatch::start(None);
    assert_eq!(opening.wait_through(Rev::new(1), Instant::now()), Err(Error::Timeout));
}

struct TimedOut(flume::Sender<rrpc::Request>);

impl rrpc::Link for TimedOut {
    fn identity(&self, _: Option<Vec<u8>>) -> rrpc::Result<OperationId> {
        let ms = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_millis();
        OperationId::new(uuid::Uuid::new_v4().as_bytes().to_vec(), ms.try_into().unwrap())
    }

    fn enqueue(&self, request: rrpc::Request) -> rrpc::Result<rrpc::Pending<Vec<u8>>> {
        assert_eq!(request.method.name, "Projects.rename");
        let deadline = request.deadline.unwrap();
        assert!(deadline <= Instant::now() + RPC_TIMEOUT);
        self.0.send(request).unwrap();
        Ok(rrpc::Pending::new(deadline, Box::pin(async { Err(Error::Timeout) })))
    }

    fn exchange(&self, _: rrpc::Request) -> rrpc::Task<'_, rrpc::Opening> {
        panic!("unexpected subscription")
    }
}

fn timed_out(calls: flume::Sender<rrpc::Request>, hub: &str, caller: &str) -> ProjectLink {
    ProjectLink::new(hub.into(), caller.into(), TimedOut(calls), |_| {
        panic!("a rename must not use the subscription scheduler")
    })
}

#[test]
fn only_a_fresh_call_on_an_older_connection_can_use_json() {
    let (calls, admitted) = flume::unbounded();
    let (client, heard) = stand_in_hub::pipe(|_| Does::HangsUp);
    assert!(client.inner.projects.set(timed_out(calls.clone(), "hub", "cli")).is_ok());
    let request = Rename { project: "a".into(), name: " Alpha ".into() };
    let prepared = client.prepare_project_rename(request.clone()).unwrap();
    let stats = client.inner.lasting.lock().recorder.watch();
    let result = client.save_project_name(request.project.clone(), request.name.clone());
    assert!(matches!(result, Err(crate::ClientError::Io(e)) if e.kind() == std::io::ErrorKind::TimedOut));
    let save = admitted.try_recv().unwrap();
    assert_ne!(save.id.unwrap().key(), prepared.id().key());
    assert_eq!(save.input, rrpc::encode((&request,)).unwrap());
    assert!(admitted.is_empty());
    assert_eq!(stats.pending().count, 0);
    let completed = stats.completed();
    assert_eq!(completed.len(), 1);
    assert_eq!(completed[0].name, "ProjectRename");
    assert!(completed[0].timeout && !completed[0].retry);
    assert!(heard.try_iter().all(|request| matches!(request, ClientRequest::Hello(_))));

    for (hub, caller) in [("hub", "desktop"), ("other", "cli")] {
        let (other, _) = stand_in_hub::pipe(|_| Does::HangsUp);
        assert!(other.inner.projects.set(timed_out(calls.clone(), hub, caller)).is_ok());
        assert_eq!(other.send_project_rename(&prepared), Err(Error::Unauthorized));
    }
    assert!(admitted.is_empty());

    let (older, heard) = stand_in_hub::pipe(|_| Does::HangsUp);
    assert_eq!(older.send_project_rename(&prepared), Err(Error::Unsupported));
    assert_eq!(older.project_summaries(Rev::default()), Err(Error::Unsupported));
    assert!(heard.try_iter().all(|request| matches!(request, ClientRequest::Hello(_))));
    let _ = older.save_project_name(request.project, request.name);
    assert!(matches!(heard.try_recv(), Ok(ClientRequest::ProjectRename(_))));

    for retry in [false, true] {
        let earliest_deadline = Instant::now() + RPC_TIMEOUT;
        assert_eq!(client.send_project_rename(&prepared), Err(Error::Timeout));
        let sent = admitted.try_recv().unwrap();
        assert!(sent.deadline.unwrap() >= earliest_deadline);
        assert!(sent.id.as_ref() == Some(prepared.id()));
        assert_eq!(sent.input, save.input);
        assert!(admitted.is_empty());
        let attempt = *stats.completed().last().unwrap();
        assert_eq!(attempt.retry, retry);
        assert!(attempt.timeout);
    }
}

struct Negotiating {
    _open: crate::Open,
    close: crate::PipeClose,
    typed: flume::Sender<rrpc::Request>,
    json: flume::Sender<Vec<u8>>,
}

impl crate::Ends for Negotiating {
    fn end(&self) {
        self.close.close();
    }

    fn on_this_machine(&self) -> bool {
        true
    }

    fn streams(&self) -> Option<&dyn crate::Streams> {
        Some(self)
    }
}

impl crate::Streams for Negotiating {
    fn projects(&self) -> Option<ProjectLink> {
        Some(timed_out(self.typed.clone(), "hub", "cli"))
    }

    fn follow(&self, _: Box<dyn Fn(protocol::client::HubFrame) -> bool + Send + Sync>) -> std::io::Result<()> {
        Ok(())
    }

    fn call(
        &self,
        bytes: &[u8],
        _: protocol::rpc::Route,
        _: Option<&mut crate::diagnostics::Progress>,
    ) -> crate::Result<Vec<u8>> {
        self.json.send(bytes.to_owned()).unwrap();
        Ok(protocol::frame::encode(&protocol::client::Outcome::Response(protocol::fixtures::project("a"))).unwrap())
    }
}

#[test]
fn a_supported_hub_can_accept_streams_and_ignore_the_pilot_offer() {
    use protocol::client::{CLIENT_PROTOCOL_VERSION, ClientResponse, HelloReply, HubFrame, ReplyOutcome};
    use protocol::frame::{self, Invocation};

    let (transport, server) = crate::pipe();
    let (reader, writer, open) = transport.into_parts();
    let control = server.into_channels();
    let (json, calls) = flume::unbounded();
    let (typed, admitted) = flume::unbounded();
    let link = Negotiating { _open: open, close: control.closer.clone(), typed, json };
    let client = crate::Connection::over(crate::Transport::new(reader, writer, link)).unwrap();
    std::thread::scope(|scope| {
        scope.spawn(|| client.hello("test".into()).unwrap());
        let offer = control.rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
        let hello = frame::read_call::<ClientRequest>(&offer).unwrap();
        assert!(matches!(hello.request, Ok(ClientRequest::Hello(hello)) if hello.rrpc_projects_v1));
        let outcome = ReplyOutcome::Response(ClientResponse::Hello(HelloReply {
            streams: true,
            durable_retries_v1: true,
            rrpc_projects_v1: false,
            protocol_version: CLIENT_PROTOCOL_VERSION,
            hub_version: "older".into(),
        }));
        let reply = frame::encode(&HubFrame::Reply { id: hello.id, outcome }).unwrap();
        assert!(!String::from_utf8_lossy(&reply).contains("rrpc_projects_v1"));
        control.tx.send(reply).unwrap();
    });
    assert_eq!(client.watch_projects().current(), Err(Error::Unsupported));
    client.save_project_name("a".into(), "Beta".into()).unwrap();
    let invocation = frame::decode::<Invocation<ClientRequest>>(&calls.try_recv().unwrap()).unwrap();
    assert!(matches!(invocation.request, ClientRequest::ProjectRename(r) if r.name == "Beta"));
    assert!(invocation.operation_id.is_some());
    assert!(calls.is_empty());
    assert!(admitted.is_empty());
}
