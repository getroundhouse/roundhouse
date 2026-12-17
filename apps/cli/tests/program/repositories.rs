#![cfg(test)]

use protocol::client::records::{AddTo, ProjectAdd, RepositoryChoice};
use protocol::client::{ClientRequest, ClientResponse, HelloReply, HubFrame, ReplyOutcome, Rrpc};
use protocol::dialing::ClientProtocol::{self, V6, V7};
use protocol::fixtures::project;
use protocol::frame::{self, Invocation};
use protocol::model::{RepoOrigin, RepoUrl, Repository};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::time::timeout;

use super::application::{Local, WITHIN};

fn add_sibling(local: &Local, dir: &std::path::Path) -> Repository {
    let mut site = project("alpha");
    site.name = "Site".into();
    local.hub.hub().seed_project(&site).unwrap();
    std::fs::create_dir_all(dir.join("api/.git")).unwrap();
    let result = local
        .hub
        .connect("setup")
        .unwrap()
        .call(ProjectAdd {
            client_request_id: client_core::new_request_id(),
            project: AddTo::Existing { id: site.id.clone() },
            repositories: vec![RepositoryChoice::Folder { path: dir.join("api").to_string_lossy().into_owned() }],
            clones: None,
        })
        .unwrap();
    assert_eq!(result.added, Some(site.id), "{:?}", result.steps);
    local.hub.repositories().into_iter().find(|r| r.name == "api").unwrap()
}

#[test]
fn listing_on_seven_needs_no_control_and_preserves_the_output_on_six() {
    let local = Local::new();
    let dir = tempfile::tempdir().unwrap();
    let api = add_sibling(&local, dir.path());
    let url = RepoUrl::try_from("https://example.invalid/repo.git".to_owned()).unwrap();
    for (id, origin) in [
        ("linked", RepoOrigin::Linked { path: "/code".into(), url: url.clone() }),
        ("remote", RepoOrigin::Remote { url }),
        ("unknown", RepoOrigin::Unknown),
    ] {
        let mut item = project(id);
        item.origin = origin;
        local.hub.hub().seed_project(&item).unwrap();
    }
    let expected = format!(
        "alpha  Site\n  repo-alp  Site  /alpha\n  {}  api  {}\n\
         linked  linked  /code\nremote  remote  https://example.invalid/repo.git\n\
         unknown  unknown  somewhere this build can't say\n",
        &api.id.as_str()[..8],
        api.origin.checkout().unwrap()
    );
    client_dial::block_on(async {
        for (offer, selected) in [(&[V7][..], V7), (ClientProtocol::SUPPORTED, V7), (&[V6], V6)] {
            let endpoint = local.bind(offer).await;
            assert_eq!(local.run(&endpoint, &["repo", "list"], &[selected]).await, expected);
            endpoint.close().await;
        }
    })
    .unwrap();
}

fn answer(id: Option<u64>, response: ClientResponse) -> Vec<u8> {
    frame::encode(&HubFrame::Reply { id: id.unwrap(), outcome: ReplyOutcome::Response(response) }).unwrap()
}

async fn serve_create(
    endpoint: &hub_endpoint::HubEndpoint,
    local: &Local,
    api: &Repository,
    hub: client_core::Connection,
) {
    let first = endpoint.accept().await.unwrap().await.unwrap();
    assert_eq!(first.alpn(), V7.alpn());
    local.list_client();
    let serving = tokio::spawn(local.hub.hub().clone().serve_loopback(first));
    let control = endpoint.accept().await.unwrap().await.unwrap();
    assert_eq!(control.alpn(), V6.alpn());
    let (mut send, recv) = control.accept_bi().await.unwrap();
    let mut lines = BufReader::new(recv).lines();
    let decode = |line: String| frame::decode::<Invocation<ClientRequest>>(line.as_bytes()).unwrap();
    let hello = decode(lines.next_line().await.unwrap().unwrap());
    assert!(matches!(hello.request, ClientRequest::Hello(h) if h.rrpc.companion));
    // Decline independent streams so every control call is visible here.
    let reply = ClientResponse::Hello(HelloReply {
        protocol_version: 6,
        hub_version: test_hub::BUILD.into(),
        streams: false,
        durable_retries_v1: true,
        rrpc: Rrpc { companion: true, ..Rrpc::default() },
    });
    send.write_all(&answer(hello.id, reply)).await.unwrap();
    let call = decode(lines.next_line().await.unwrap().unwrap());
    let ClientRequest::WorkspaceCreate(create) = call.request else { panic!("unexpected {:?}", call.request) };
    assert_eq!(create.project_id, api.project_id);
    assert_eq!(create.repository_id.as_ref(), Some(&api.id));
    assert_eq!(create.name.as_deref(), Some("elm"));
    assert_eq!(create.base_ref.as_deref(), Some("next"));
    let id = create.client_request_id.as_ref().unwrap().as_str();
    assert!(!id.is_empty());
    assert_eq!(call.operation_id.unwrap().as_str(), id);
    let made = tokio::task::spawn_blocking(move || hub.call(create).unwrap()).await.unwrap();
    send.write_all(&answer(call.id, ClientResponse::Workspace(made))).await.unwrap();
    control.closed().await;
    serving.await.unwrap();
}

#[test]
fn workspace_create_works_on_six_and_on_a_dual_hub() {
    let local = Local::new();
    local.hub.hub().seed_project(&project("single")).unwrap();
    client_dial::block_on(async {
        for (offer, expected, name) in [(&[V6][..], &[V6][..], "oak"), (ClientProtocol::SUPPORTED, &[V7, V6], "ash")] {
            let endpoint = local.bind(offer).await;
            let output = local.run(&endpoint, &["workspace", "create", "sing", "--name", name], expected).await;
            assert!(output.starts_with(&format!("{name}\n  path    ")), "{output}");
            let made = local.hub.workspaces().into_iter().find(|w| w.name == name).unwrap();
            assert_eq!(made.repository_id.unwrap().as_str(), "repo-single");
            endpoint.close().await;
        }
    })
    .unwrap();
}

#[test]
fn workspace_create_uses_seven_to_pick_the_sibling_and_only_sends_the_edit_on_control() {
    let local = Local::new();
    let dir = tempfile::tempdir().unwrap();
    let api = add_sibling(&local, dir.path());
    let hub = local.hub.connect("create").unwrap();
    client_dial::block_on(async {
        let endpoint = local.bind(ClientProtocol::SUPPORTED).await;
        let serve = serve_create(&endpoint, &local, &api, hub);
        let output = local
            .command(&["workspace", "create", "Site", "--repository", "api", "--name", "elm", "--base", "next"])
            .output();
        let ((), result) = timeout(WITHIN, async { tokio::join!(serve, output) }).await.unwrap();
        let output = result.unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        let workspaces = local.hub.workspaces();
        let [made] = workspaces.as_slice() else { panic!() };
        assert_eq!(made.repository_id, Some(api.id));
        assert_eq!(
            String::from_utf8(output.stdout).unwrap(),
            format!("elm\n  path    {}\n  branch  {}\n  base    next\n", made.path.as_deref().unwrap(), made.branch)
        );
        endpoint.close().await;
    })
    .unwrap();
}
