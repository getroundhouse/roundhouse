//! Run the paired route over loopback.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use client_dial::PairedHub;
use client_endpoint::{ClientKey, DialError, Offer, PairedEndpoint, Route};
use hub_endpoint::{Clients, HubEndpoint, LOOPBACK_PORTS, Relays};
use protocol::client::mcp_oauth::{
    Begin, Change, ClientSecret, Clients as OAuthClients, Finish, Finished, Manage, McpOAuthClient, Problem, Review,
    Saved, Selection, Setup, Started, Target, registered_redirect,
};
use protocol::client::projects::{ProjectsClient, Rename, RenameOutcome};
use protocol::client::tool_sign_ins::ToolSignInReturned;
use protocol::dialing::{ClientProtocol, HubAddress};
use protocol::model::Rev;
use protocol::paths::AUTHORIZED_CLIENTS_FILE;
use rrpc::{Apply as _, Update};
use rrpc_runtime::Compression;
use tokio::task::JoinHandle;
use tokio::time::timeout;
use tool_sign_in::{AuthorizationPage, Script, StandIn};

use super::{Endpoint, Endpoints, Incoming};
use crate::hub::tests::hub_in;
use crate::hub::{Counted, Hub};

pub(super) const WITHIN: Duration = waiting::LIMIT;

pub(super) struct Listener {
    pub(super) address: HubAddress,
    bound: Arc<HubEndpoint>,
    accepting: JoinHandle<()>,
    serving: JoinHandle<()>,
}

impl Listener {
    pub(super) async fn start(dir: &Path, hub: &Arc<Hub>, key: &ClientKey) -> Self {
        Self::offering(dir, hub, key, ClientProtocol::SUPPORTED).await
    }

    pub(super) async fn offering(
        dir: &Path,
        hub: &Arc<Hub>,
        key: &ClientKey,
        protocols: &'static [ClientProtocol],
    ) -> Self {
        let endpoints = match &hub.incoming {
            Incoming::Network(endpoints) => endpoints.clone(),
            // Its workers dial in memory, but a client still needs a network.
            Incoming::InMemory { .. } => Arc::new(Endpoints::in_dir(dir, hub.store().clone())),
        };
        let clients = Clients { protocols, list: dir.join(AUTHORIZED_CLIENTS_FILE), pairing: false };
        hub_endpoint::client_list::add(&clients.list, &key.public(), "phone").unwrap();
        let bound =
            HubEndpoint::bind(&dir.join("hub.key"), Relays::None, LOOPBACK_PORTS, Some(&clients)).await.unwrap();
        let address = bound.address().await.unwrap();
        let bound = Arc::new(bound);
        let accepting = tokio::spawn(endpoints.routes.clone().accept(bound.clone(), Endpoint::Relayed));
        let serving = endpoints.serve_clients(hub.clone()).unwrap();
        Self { address, bound, accepting, serving }
    }

    pub(super) fn paired(&self) -> PairedHub {
        PairedHub {
            hub_name: "Studio".into(),
            hub_key: self.address.key.clone().into(),
            direct: self.address.direct.clone(),
            relay: self.address.relay.clone(),
        }
    }

    pub(super) async fn close(self) {
        self.bound.close().await;
        self.accepting.await.unwrap();
        self.serving.abort();
    }
}

async fn projects_through(
    watch: client_core::ListWatch<protocol::client::projects::ProjectList>,
    revision: Rev,
) -> Arc<protocol::client::projects::ProjectList> {
    tokio::task::spawn_blocking(move || watch.wait_through(revision, Instant::now() + WITHIN)).await.unwrap().unwrap()
}

#[tokio::test]
async fn projects_can_open_on_stream_zero_and_revocation_ends_the_watch() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let key = ClientKey::make();
    let listener = Listener::start(dir.path(), &hub, &key).await;
    let address = &listener.address;
    let device = PairedEndpoint::of(&key, Route::Any, address).await.unwrap();
    let normal = device.negotiate(address, Offer::Application).await.unwrap();
    assert_eq!(normal.connection().alpn(), ClientProtocol::V7.alpn());
    normal.connection().close(0u32.into(), b"done");

    let wire = device.dial_protocol(address, ClientProtocol::V7).await.unwrap();
    let client =
        client_dial::start_v7(&tokio::runtime::Handle::current(), wire.clone(), device.closer(), Compression::Zstd)
            .unwrap();
    let projects = client.application_client::<ProjectsClient>().unwrap();
    let mut watch = projects.summaries().watch().await.unwrap();
    let project = watch.initial.projects.first().unwrap();
    assert_eq!(project.id.as_str(), "r");
    let (mut held, _reader) = wire.open_bi().await.unwrap();
    assert_eq!(held.id().index(), 1, "only the subscription opened a stream");
    held.write_all(&[0]).await.unwrap();

    // A later call and the live update can both finish past an incomplete stream.
    let name = "Project-".repeat(12 * 1024);
    let size = u64::try_from(name.len()).unwrap();
    let before = wire.stats();
    let rename = Rename { project: project.id.clone(), name: name.clone() };
    let renamed = client.send(|api: ProjectsClient| api.rename(rename)).await.unwrap();
    assert_eq!(renamed, RenameOutcome::Renamed);
    let saved = hub.store().get_project(&project.id).unwrap();
    assert!(saved.rev > watch.initial.through);
    let Update::Value(changed) = timeout(WITHIN, watch.next()).await.unwrap().unwrap() else { panic!() };
    assert_eq!(changed.projects[0].name, name);
    assert!(changed.through >= saved.rev);
    let after = wire.stats();
    assert!((1..size).contains(&(after.udp_tx.bytes - before.udp_tx.bytes)));
    assert!((1..size).contains(&(after.udp_rx.bytes - before.udp_rx.bytes)));

    let view = client_core::Hub::caught_up_on(&client);
    let names = client_core::ListWatch::new(view.client::<ProjectsClient>().summaries());
    assert_eq!(projects_through(names.clone(), saved.rev).await.projects, changed.projects);
    let mut status = client.status().unwrap().watch().await.unwrap();
    assert_eq!(status.initial.reading.requests, 0);
    let (manager, _registered) = crate::incoming::ClientAccess::for_test("manager");
    hub.revoke_device(&manager, key.public().as_str().into()).await.unwrap();
    let reason = timeout(WITHIN, wire.closed()).await.unwrap();
    assert!(client_endpoint::not_listed(&reason), "{reason}");
    assert!(timeout(WITHIN, status.next()).await.unwrap().is_err());
    waiting::task::until(WITHIN, "the client to learn it was revoked", || client.is_disconnected()).await;
    let read = client.start(client_core::Connection::hub_status).recv().await;
    assert!(read.unwrap_err().is_unauthorized());
    waiting::task::until(WITHIN, "revocation left a project visible", || {
        names.current().err() == Some(rrpc::Error::Unauthorized)
    })
    .await;
    waiting::task::until(WITHIN, "revocation still delayed updates", || hub.updates.clients.none()).await;
    match device.dial_protocol(address, ClientProtocol::V7).await {
        Ok(peer) => assert!(client_endpoint::not_listed(&timeout(WITHIN, peer.closed()).await.unwrap())),
        Err(error) => assert!(matches!(error, DialError::NotListed)),
    }
    listener.close().await;
}

#[tokio::test]
async fn status_can_be_first_and_neither_reading_nor_watching_it_counts_as_work() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let key = ClientKey::make();
    let listener = Listener::start(dir.path(), &hub, &key).await;
    let device = PairedEndpoint::of(&key, Route::Any, &listener.address).await.unwrap();
    let wire = device.dial_protocol(&listener.address, ClientProtocol::V7).await.unwrap();
    let client =
        client_dial::start_v7(&tokio::runtime::Handle::current(), wire.clone(), device.closer(), Compression::Zstd)
            .unwrap();
    let mut watch = client.status().unwrap().watch().await.unwrap();
    assert_eq!(watch.initial.reading, hub.status());
    assert_eq!(watch.initial.reading.clients, 1);
    assert_eq!(watch.initial.reading.requests, 0);
    assert!(watch.initial.reading.is_idle());
    assert_eq!(watch.initial.through.get(), watch.through());
    assert_eq!(wire.open_bi().await.unwrap().0.id().index(), 1);
    assert_eq!(client.status().unwrap().snapshot().await.unwrap(), watch.initial);

    let request = Counted::request(&hub);
    let busy = client.status().unwrap().snapshot().await.unwrap();
    assert_eq!(busy.reading.requests, 1);
    assert!(!busy.reading.is_idle());
    assert_eq!(client.start(client_core::Connection::hub_status).recv().await.unwrap(), busy.reading);
    assert!(busy.through > watch.initial.through);
    let Update::Value(value) = timeout(WITHIN, watch.next()).await.unwrap().unwrap() else { panic!() };
    let mut shown = watch.initial.clone();
    assert_eq!(shown.apply(value.clone(), watch.initial.through.get()), Err(rrpc::Error::Malformed));
    assert_eq!(shown, watch.initial);
    shown.apply(value, watch.through()).unwrap();
    assert_eq!(shown, busy);
    wire.close(0u32.into(), b"done");
    assert_eq!(timeout(WITHIN, watch.next()).await.unwrap().err(), Some(rrpc::Error::Disconnected));
    waiting::task::until(WITHIN, "the hub still counted the first client", || hub.status().clients == 0).await;
    drop(request);

    // The work finished while the client was away. Its first read sees that without waiting for a tick.
    let wire = device.dial_protocol(&listener.address, ClientProtocol::V7).await.unwrap();
    let client =
        client_dial::start_v7(&tokio::runtime::Handle::current(), wire.clone(), device.closer(), Compression::Zstd)
            .unwrap();
    let watch = client.status().unwrap().watch().await.unwrap();
    let idle = &watch.initial;
    assert_eq!(idle.reading.requests, 0);
    assert!(idle.through > busy.through);
    assert_eq!(idle.reading.clients, 1);
    let projects = client.application_client::<ProjectsClient>().unwrap();
    let list = projects.summaries().snapshot().await.unwrap();
    assert_eq!(list.projects[0].id.as_str(), "r");
    wire.close(0u32.into(), b"done");
    listener.close().await;
}

async fn standalone(
    device: &PairedEndpoint,
    address: &HubAddress,
) -> (connection_iroh::Connection, client_core::Connection) {
    let wire = device.dial_protocol(address, ClientProtocol::V7).await.unwrap();
    let client =
        client_dial::start_v7(&tokio::runtime::Handle::current(), wire.clone(), device.closer(), Compression::Zstd)
            .unwrap();
    (wire, client)
}

async fn activity_is(hub: &Hub, in_use: bool) {
    waiting::task::until(WITHIN, "the hub to take in the activity report", || hub.updates.clients.none() != in_use)
        .await;
}

#[tokio::test]
async fn two_windows_on_one_device_delay_updates_independently() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let key = ClientKey::make();
    let listener = Listener::start(dir.path(), &hub, &key).await;
    let device = PairedEndpoint::of(&key, Route::Any, &listener.address).await.unwrap();
    let (first, client) = standalone(&device, &listener.address).await;
    let view = client_core::Hub::caught_up_on(&client);
    assert_eq!(view.device().unwrap().as_str(), key.public());
    let idle = view.report_in_use(false).unwrap();
    timeout(WITHIN, idle.recv()).await.unwrap().unwrap();
    assert_eq!(first.open_bi().await.unwrap().0.id().index(), 1, "activity can be first");
    assert!(hub.updates.clients.none());

    let (second, other) = standalone(&device, &listener.address).await;
    let mut dialed = Some(other.clone());
    let link = client_core::OnHub::connect(move || dialed.take().ok_or_else(|| rrpc::Error::Disconnected.into()));
    let window = link.hub();
    let projects = client_core::ListWatch::new(window.client::<ProjectsClient>().summaries());
    let (left, right, list) = tokio::join!(
        other.status().unwrap().watch(),
        other.status().unwrap().snapshot(),
        projects_through(projects.clone(), Rev::default())
    );
    let status = left.unwrap();
    assert_eq!(status.initial.reading.clients, 2);
    assert_eq!(right.unwrap().reading.clients, 2);
    assert_eq!(list.projects[0].id.as_str(), "r");
    assert!(!window.caught_up(), "these reads alone cannot establish application readiness");
    assert!(!hub.updates.clients.none(), "the second window starts in use");
    window.set_in_use(false);
    activity_is(&hub, false).await;

    let reports = [true, false, true].map(|in_use| window.report_in_use(in_use).unwrap());
    for report in reports {
        timeout(WITHIN, report.recv()).await.unwrap().unwrap();
    }
    assert!(!hub.updates.clients.none());
    drop((other, link));
    timeout(WITHIN, second.closed()).await.unwrap();
    waiting::task::until(WITHIN, "the closed window held back updates", || {
        hub.updates.clients.none() && hub.status().clients == 1
    })
    .await;

    let (next, replacement) = standalone(&device, &listener.address).await;
    assert_eq!(replacement.status().unwrap().snapshot().await.unwrap().reading.clients, 2);
    assert!(!hub.updates.clients.none(), "a reconnect starts in use");
    view.carry_on_to(&replacement);
    activity_is(&hub, false).await;
    first.close(0u32.into(), b"old link");
    view.set_in_use(true);
    activity_is(&hub, true).await;
    next.close(0u32.into(), b"done");
    waiting::task::until(WITHIN, "the last window still counted", || hub.updates.clients.none()).await;
    listener.close().await;
}

fn target(server: &StandIn, name: &str) -> Target {
    Target {
        project: "r".into(),
        server: name.into(),
        name: name.into(),
        url: server.server().as_str().into(),
        existing: None,
    }
}

fn request(server: &StandIn, name: &str, client: Selection, scope: &str) -> Begin {
    Begin {
        id: name.into(),
        target: target(server, name),
        issuer: server.issuer(),
        client,
        scopes: vec![scope.into()],
        redirect: registered_redirect(),
    }
}

async fn visit(client: &McpOAuthClient, server: &StandIn, begin: Begin) -> Finish {
    let id = begin.id.clone();
    let Started::Page(page) = client.begin(begin).await.unwrap() else { panic!() };
    assert!(!page.as_str().contains("synthetic-secret"));
    let returned = server.visit(&AuthorizationPage::new(page.as_str()));
    Finish { id, returned: ToolSignInReturned::new(returned) }
}

fn edit(saved: &Saved, change: Change) -> Manage {
    Manage { project: "r".into(), registration: saved.registration.clone(), revision: saved.revision, change }
}

async fn share(client: &McpOAuthClient, server: &StandIn) -> Saved {
    let Review::Settings(checked) = client.inspect(target(server, "Drive")).await.unwrap() else { panic!() };
    assert_eq!(checked.setup, Setup::Registered);
    assert!(checked.clients.is_empty());
    assert_eq!(checked.offered, ["read", "write"]);
    assert_eq!(checked.selected, checked.offered);
    let client_id = server.register_client(registered_redirect());
    let new = Selection::New {
        client_id: client_id.clone(),
        name: "Office".into(),
        secret: Some(ClientSecret::new("synthetic-secret")),
    };
    let mut bad = request(server, "Review", new.clone(), "read");
    bad.issuer.push('/');
    assert_eq!(client.begin(bad).await.unwrap(), Started::Failed(Problem::ReviewIssuer));
    let mut empty = request(server, "Review", new.clone(), "read");
    empty.scopes.clear();
    assert_eq!(client.begin(empty).await.unwrap(), Started::Failed(Problem::ReviewPermissions));
    let cancelled = visit(client, server, request(server, "Cancelled", new.clone(), "read")).await;
    client.cancel(cancelled.id.clone()).await.unwrap();
    assert_eq!(client.finish(cancelled).await.unwrap(), Finished::Failed(Problem::StartAgain, None));
    assert_eq!(client.clients("r".into()).await.unwrap(), OAuthClients::List(Vec::new()));

    let drive = visit(client, server, request(server, "Drive", new, "read")).await;
    assert_eq!(client.finish(drive.clone()).await.unwrap(), Finished::SignedIn("Drive".into()));
    assert_eq!(client.finish(drive).await.unwrap(), Finished::SignedIn("Drive".into()));
    let Review::Settings(checked) = client.inspect(target(server, "Gmail")).await.unwrap() else { panic!() };
    assert_eq!(checked.selected, ["read", "write"]);
    let first = &checked.clients[0];
    let saved = Selection::Saved { client_id, revision: first.revision };
    let gmail = visit(client, server, request(server, "Gmail", saved, "write")).await;
    client.finish(gmail).await.unwrap();
    let OAuthClients::List(mut saved) = client.clients("r".into()).await.unwrap() else { panic!() };
    assert_eq!(saved.len(), 1);
    saved.pop().unwrap()
}

#[tokio::test]
async fn two_sign_ins_share_one_registration_over_client_seven() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let key = ClientKey::make();
    let listener = Listener::start(dir.path(), &hub, &key).await;
    let device = PairedEndpoint::of(&key, Route::Any, &listener.address).await.unwrap();
    let wire = device.dial_protocol(&listener.address, ClientProtocol::V7).await.unwrap();
    let connection =
        client_dial::start_v7(&tokio::runtime::Handle::current(), wire.clone(), device.closer(), Compression::Zstd)
            .unwrap();
    let client = connection.application_client::<McpOAuthClient>().unwrap();
    let server = StandIn::with(Script {
        client_documents: false,
        client_auth_methods: Some(vec!["client_secret_post"]),
        challenge_scope: None,
        server_scopes: Some(vec!["read", "write"]),
        ..Script::default()
    })
    .await;
    let app = share(&client, &server).await;
    assert_eq!(app.servers.len(), 2);
    assert!(app.has_secret);
    assert_eq!(
        client.manage(edit(&app, Change::Rename(" ".into()))).await.unwrap(),
        OAuthClients::Failed(Problem::CheckName)
    );
    let invalid = Change::Replace { secret: ClientSecret::new(" "), confirmed: app.servers.clone() };
    assert_eq!(client.manage(edit(&app, invalid)).await.unwrap(), OAuthClients::Failed(Problem::CheckSecret));
    assert_eq!(client.manage(edit(&app, Change::Remove)).await.unwrap(), OAuthClients::Failed(Problem::Changed));
    let OAuthClients::List(renamed) = client.manage(edit(&app, Change::Rename("Default".into()))).await.unwrap() else {
        panic!()
    };
    assert_eq!(renamed[0].name, "Default");
    wire.close(0u32.into(), b"done");
    listener.close().await;
}
