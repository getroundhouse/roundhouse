#![cfg(test)]

use std::time::Instant;

use client_endpoint::{ClientEndpoint, Dialed, Offer, Selected};
use protocol::client::projects::{ProjectsClient, Rename, RenameOutcome};
use protocol::client::{CLIENT_PROTOCOL_VERSION, ClientFrame, ClientRequest, ClientResponse, Hello, HubFrame, Outcome};
use protocol::client_to_hub::ClientToHub;
use protocol::model::Rev;
use rrpc::{Error, Reply};
use rrpc_runtime::{Limits, Pipe, Session, Transport};
use tokio::io::AsyncReadExt as _;

use crate::support::{TIMEOUT, TestDaemon, wait_until};

/// Consume the start of the reply on the QUIC stream and close it without forwarding any bytes.
struct LoseReply(connection_iroh::Connection, tokio::sync::mpsc::Sender<u8>);

impl Transport for LoseReply {
    fn peer(&self) -> Vec<u8> {
        self.0.remote_id().as_bytes().to_vec()
    }

    fn open(&self) -> rrpc::Task<'_, Pipe> {
        Box::pin(async {
            let (mut send, mut recv) = self.0.open_bi().await.unwrap();
            let prefix = rrpc_iroh::PREFIX;
            send.write_all(&prefix[..1]).await.unwrap();
            tokio::task::yield_now().await;
            send.write_all(&prefix[1..]).await.unwrap();
            let (discard, read) = tokio::io::duplex(1);
            let heard = self.1.clone();
            tokio::spawn(async move {
                heard.send(recv.read_u8().await.unwrap()).await.unwrap();
                drop(discard);
            });
            Ok(Pipe::new(send, read))
        })
    }
}

async fn dial(daemon: &TestDaemon, endpoint: &ClientEndpoint, pilot: bool) -> Dialed {
    let address = daemon.paths().data_dir.join(protocol::paths::LOOPBACK_WORKER_ADDRESS_FILE);
    let (Selected::Client(mut peer), _) = endpoint.negotiate(&address, Offer::Control).await.unwrap().into_parts()
    else {
        panic!("expected the control protocol");
    };
    assert_eq!(peer.connection.alpn(), protocol::dialing::ClientProtocol::V6.alpn());
    let request = ClientRequest::Hello(Hello {
        rrpc: protocol::client::Rrpc { companion: false, projects_v1: pilot, zstd_v1: true },
        durable_retries_v1: true,
        streams: true,
        protocol_version: CLIENT_PROTOCOL_VERSION,
        client: "test".into(),
        oldest_protocol_version: None,
        device: None,
    });
    let ClientResponse::Hello(answer) = call(&mut peer, 1, request).await else { panic!() };
    assert!(answer.streams && answer.durable_retries_v1);
    assert_eq!(answer.rrpc.projects_v1, pilot);
    assert!(!answer.rrpc.zstd_v1, "the loopback endpoint stays plain even with an offer");
    peer
}

async fn call(peer: &mut Dialed, id: u64, request: ClientRequest) -> ClientResponse {
    connection_iroh::write_frame(&mut peer.send, &ClientFrame { id, request }).await.unwrap();
    let reply = tokio::time::timeout(TIMEOUT, connection_iroh::read_frame(&mut peer.recv)).await.unwrap().unwrap();
    let HubFrame::Reply { id: answered, outcome: Outcome::Response(response) } = reply else { panic!("{reply:?}") };
    assert_eq!(answered, id);
    response
}

// The lost reply comes from the negotiated Client 6 Projects session.
fn client_six(daemon: &TestDaemon) -> client_core::Connection {
    let client = local_hub::open_local(&daemon.paths()).unwrap();
    client.hello("cli".into()).unwrap();
    client
}

#[tokio::test(flavor = "multi_thread")]
async fn the_original_cli_receipt_survives_a_lost_reply_a_later_save_and_a_hub_restart() {
    let mut daemon = TestDaemon::start();
    let cli = client_six(&daemon);
    let project = cli.repo_add(daemon.repo().to_str().unwrap()).unwrap();
    let app = daemon.hub();
    let hub = app.hub();
    let watch = hub.watch_projects();
    let first = watch.wait_through(project.rev, Instant::now() + TIMEOUT).unwrap();
    assert_eq!(first.projects[0].id, project.id);

    let request = Rename { project: project.id.clone(), name: " Alpha ".into() };
    let prepared = cli.prepare_project_rename(request.clone()).unwrap();
    let endpoint = ClientEndpoint::bind(&local_hub::paired_key().unwrap()).await.unwrap();
    let peer = dial(&daemon, &endpoint, true).await;
    let (heard, mut observed) = tokio::sync::mpsc::channel(1);
    let losing = Session::new(LoseReply(peer.connection.clone(), heard), Limits::default());
    let api = ProjectsClient::new(ClientToHub::client(losing));
    let call = api.prepare_rename_with(prepared.id().clone(), request).unwrap();
    assert_eq!(call.send_on(&api).await, Err(Error::Disconnected));
    assert!(observed.try_recv().is_ok(), "the server wrote a reply before it was lost");
    let alpha = watch.wait_through(Rev::new(first.through.get() + 1), Instant::now() + TIMEOUT).unwrap();
    assert_eq!(alpha.projects[0].name, "Alpha");
    let receipt = alpha.projects[0].revision;

    let normal = Session::new(rrpc_iroh::Iroh::new(peer.connection.clone()), Limits::default());
    let api = ProjectsClient::new(ClientToHub::client(normal));
    assert_eq!(api.summaries().snapshot().await.unwrap().projects, alpha.projects);
    let changed = Rename { project: project.id.clone(), name: "Alpha".into() };
    let conflict = api.prepare_rename_with(prepared.id().clone(), changed).unwrap();
    assert_eq!(conflict.send_on(&api).await, Err(Error::Conflict));

    hub.rename_project(project.id.clone(), "Beta".into()).recv().await.unwrap();
    let beta = watch.wait_through(Rev::new(alpha.through.get() + 1), Instant::now() + TIMEOUT).unwrap();
    assert_eq!(beta.projects[0].name, "Beta");
    let round = hub.round();
    daemon.restart_hub();
    wait_until("the app to reconnect", || hub.caught_up() && hub.round() != round);

    let application = daemon.client();
    assert!(hub.status().unwrap().snapshot().await.is_ok());
    assert_eq!(application.send_project_rename(&prepared), Err(Error::Incompatible));
    let fresh = client_six(&daemon);
    let current =
        application.prepare_project_rename(Rename { project: project.id.clone(), name: "Gamma".into() }).unwrap();
    assert_eq!(fresh.send_project_rename(&current), Err(Error::Incompatible));
    tokio::task::spawn_blocking(move || {
        let replay = fresh.send_project_rename(&prepared).unwrap();
        assert_eq!(replay, Reply::committed(RenameOutcome::Renamed { name: "Alpha".into() }, receipt.get()));
        let snapshot = fresh.project_summaries(receipt).unwrap();
        assert_eq!(snapshot.projects, beta.projects);
        assert_eq!(watch.wait_through(beta.through, Instant::now() + TIMEOUT).unwrap().projects, beta.projects);
        assert_eq!(fresh.project_list().unwrap()[0].name, "Beta");
        assert_eq!(fresh.project_summaries(Rev::new(u64::MAX)), Err(Error::Lagged));
        assert_eq!(watch.wait_through(Rev::new(u64::MAX), Instant::now()), Err(Error::Timeout));
        let gamma = fresh.prepare_project_rename(Rename { project: project.id, name: "Gamma".into() }).unwrap();
        let revision = Rev::new(fresh.send_project_rename(&gamma).unwrap().revision.unwrap());
        let caught_up = watch.wait_through(revision, Instant::now() + TIMEOUT).unwrap();
        assert_eq!(caught_up.projects[0].name, "Gamma");
        assert_eq!(caught_up.projects[0].revision, revision);
    })
    .await
    .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_client_without_the_offer_still_renames_over_json() {
    use protocol::client::records::ProjectRename;

    let daemon = TestDaemon::start();
    let cli = daemon.client();
    let project = cli.repo_add(daemon.repo().to_str().unwrap()).unwrap();
    let endpoint = ClientEndpoint::bind(&local_hub::paired_key().unwrap()).await.unwrap();
    let mut old = dial(&daemon, &endpoint, false).await;

    let request = ClientRequest::ProjectRename(ProjectRename { id: project.id, name: "Older".into() });
    let ClientResponse::Repo(renamed) = call(&mut old, 2, request).await else { panic!() };

    assert_eq!(renamed.name, "Older");
    assert_eq!(cli.project_summaries(project.rev).unwrap().projects[0].name, "Older");
}
