//! Verifies that an in-memory hub exercises real storage, observation, feed, and pairing logic without writing to disk,
//! starting subprocesses, or calling out to the network.

use std::collections::{BTreeSet, HashSet};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use protocol::capability::settings::{Effort, ModelCatalog};
use protocol::client::accounts::{AccountSetAutomatic, AccountSetDefault};
use protocol::client::{ClientFrame, ClientRequest, ErrorCode};
use protocol::model::{
    Account, AccountId, AgentKind, AttachmentId, ByteRange, DeviceId, GhLogin, GhLoginWorks, GithubAccount,
    GithubAccountId, GithubApp, GithubAppId, GithubLoginKind, GithubRepositoryName, GithubSettings, GithubSignIn,
    GithubSignInId, GithubSignInStatus, GithubUserId, GithubUserNumber, HeldGithubLogin, HeldLogin, HubUpdate, Issue,
    IssueNumber, IssueState, IssueSummary, Level, LineCounts, ModelList, ModelListKey, ModelLookup, Observation,
    ObservationKey, Observed, ProjectId, ProviderName, Read, Reference, Reserve, Rev, SessionId, SshLogin, ToolServer,
    ToolServerAuth, ToolServerHeader, ToolServerId, ToolServerName, ToolServerUrl, WorkspaceId,
};
use protocol::pairing::{PairingCode, PairingLink};
use protocol::worker::{ArchivedBranch, ArchivedBundle, ArchivedGit};
use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _};
use tool_sign_in::{CLIENT_DOCUMENT, ToolSignIn};

use super::doubles::{GhSays, PairingSays, SshSays, in_memory_hub};
use super::tests::described;
use super::{Hub, InMemoryHub};
use crate::attachment_files::FileFor;
use crate::clock::Clock;
use crate::gh::GhRead;
use crate::store::WorkspacePlacement;
use crate::store::tests::{idle_session, workspace_w};

#[tokio::test]
async fn in_memory_attachments_and_bundles_work_without_disk() {
    let hub = Hub::in_memory(in_memory_hub(Clock::fixed(10_000))).await.unwrap();
    let session = FileFor::Session(SessionId::from("s-1"));
    let id = AttachmentId::from("a-1");

    hub.attachment_files.write(&session, &id, b"abcdef".to_vec()).await.unwrap();
    assert_eq!(hub.attachment_files.read(&session, &id).await.unwrap().as_deref(), Some(&b"abcdef"[..]));
    let range = hub.attachment_files.read_range(&session, &id, ByteRange::new(2, 3).unwrap()).await.unwrap().unwrap();
    assert_eq!((range.start, range.file_bytes, range.data.as_slice()), (2, 6, &b"cde"[..]));

    hub.attachment_files.write(&FileFor::NewWorkspace, &AttachmentId::from("keep"), b"1".to_vec()).await.unwrap();
    hub.attachment_files.write(&FileFor::NewWorkspace, &AttachmentId::from("drop"), b"2".to_vec()).await.unwrap();
    hub.attachment_files.remove_draft_files_except(HashSet::from([AttachmentId::from("keep")])).await.unwrap();
    assert!(hub.attachment_files.read(&FileFor::NewWorkspace, &AttachmentId::from("keep")).await.unwrap().is_some());
    assert!(hub.attachment_files.read(&FileFor::NewWorkspace, &AttachmentId::from("drop")).await.unwrap().is_none());

    let bad = hub.attachment_files.write(&session, &AttachmentId::from("../escape"), b"x".to_vec()).await.unwrap_err();
    assert_eq!(bad.code, ErrorCode::InvalidRequest);
    hub.attachment_files.remove_session(&SessionId::from("s-1")).await.unwrap();
    assert_eq!(hub.attachment_files.read(&session, &id).await.unwrap(), None);

    let ws = WorkspaceId::from("w-1");
    let archived = ArchivedGit {
        branches: vec![ArchivedBranch { name: "feat".into(), commit: "abc".into() }],
        bundle: Some(ArchivedBundle::new(b"bundle".to_vec())),
        bundle_omitted: false,
    };
    hub.save_archived_git(&ws, &archived).await.unwrap();
    assert!(hub.has_archived_git(&ws).await);
    assert_eq!(hub.load_archived_git(&ws).await.unwrap(), Some(archived));
    hub.tidy_bundles_at(SystemTime::now() + Duration::from_secs(60)).await;
    assert!(!hub.has_archived_git(&ws).await, "unreferenced older bundle is tidied in memory");
}

fn seeded_account(now: i64) -> Account {
    Account {
        id: AccountId::from("claude-login-1"),
        name: Some("Work".into()),
        login_agent: Some(AgentKind::Claude),
        held_login: Some(HeldLogin { connected_at_ms: now, ends_at_ms: Some(now + 40_000) }),
        used_at_ms: Some(now),
        reserve: Reserve::new(20),
        rev: Rev::default(),
    }
}

fn seeded_github_account(now: i64) -> GithubAccount {
    GithubAccount {
        id: GithubAccountId::from("gh-1"),
        user: GithubUserNumber { id: GithubUserId::new(42) },
        held_login: Some(HeldGithubLogin {
            how: GithubLoginKind::Token,
            connected_at_ms: now,
            ends_at_ms: None,
            needs_sign_in: false,
        }),
        installation: None,
        rev: Rev::default(),
    }
}

fn seeded_issue(repo: GithubRepositoryName, number: IssueNumber, at_ms: i64) -> Reference {
    Reference::Issue(Issue {
        repository: repo,
        number,
        summary: Read {
            said: IssueSummary {
                about: protocol::model::About {
                    url: "https://github.com/getroundhouse/roundhouse/issues/9".into(),
                    title: "Seeded".into(),
                    author: None,
                    opened_at_ms: at_ms,
                    comments: 0,
                    labels: Vec::new(),
                    body: String::new(),
                },
                state: IssueState::Open,
            },
            read_at_ms: at_ms,
        },
    })
}

#[tokio::test]
async fn in_memory_accounts_github_and_tool_servers_survive_tidying_without_disk() {
    let config = InMemoryHub {
        agents: vec![crate::hub::tests::offered_agent(described())],
        ..in_memory_hub(Clock::fixed(50_000))
    };
    let hub = Hub::in_memory(config).await.unwrap();
    let repo = ProjectId::from("r-1");
    hub.store().add_project(&repo, &"repo-r".into(), "repo", "/repo", 50_000).unwrap();

    let account = seeded_account(50_000);
    hub.seed_account(&account, None).unwrap();
    let agent = AgentKind::Claude;
    hub.account_set_default(AccountSetDefault { agent, account: account.id.clone() }).await.unwrap();
    hub.account_set_automatic(AccountSetAutomatic { agent }).await.unwrap();

    let gh_account = seeded_github_account(50_000);
    hub.seed_github_account(&gh_account, None).unwrap();
    hub.seed_github_settings(&GithubSettings {
        account: Some(gh_account.id.clone()),
        sent: None,
        left_to_machine: Vec::new(),
        set_up: Vec::new(),
    })
    .unwrap();
    hub.seed_github_app(&GithubApp { id: GithubAppId::new(7), rev: Rev::default() }).unwrap();
    hub.seed_github_sign_in(&GithubSignIn {
        id: GithubSignInId::from("sign-1"),
        status: GithubSignInStatus::Waiting {
            code: "ABCD-1234".into(),
            address: "https://github.com/login/device".into(),
            code_ends_at_ms: 90_000,
        },
        rev: Rev::default(),
    })
    .unwrap();
    hub.seed_tool_server(
        &ToolServer {
            id: ToolServerId::from("srv-1"),
            name: ToolServerName::typed("linear").unwrap(),
            url: ToolServerUrl::typed("https://mcp.linear.app/mcp").unwrap(),
            auth: ToolServerAuth::Key { header: ToolServerHeader::authorization() },
            rev: Rev::default(),
        },
        Some(&[repo]),
    )
    .unwrap();

    // Tidying reconciles SQL rows against LoginFiles; in-memory secrets must remain intact.
    hub.tidy_logins().await;
    let records = hub.records_list().await.unwrap();
    assert_eq!(records.accounts.len(), 1);
    assert!(records.accounts[0].held_login.is_some());
    assert_eq!(records.accounts[0].reserve, Reserve::new(20));
    assert_eq!(records.github_accounts.len(), 1);
    assert!(records.github_accounts[0].held_login.is_some());
    assert_eq!(records.github_apps.len(), 1);
    assert_eq!(records.github_sign_ins.len(), 1);
    assert_eq!(records.tool_servers.len(), 1);
    assert_eq!(records.projects[0].tool_servers, Some(BTreeSet::from([ToolServerId::from("srv-1")])));
}

#[tokio::test]
async fn in_memory_host_seams_gh_ssh_pairing_and_offline_tool_sign_in() {
    let clock = Clock::fixed(100_000);
    let hub = Hub::in_memory(InMemoryHub {
        gh: Arc::new(GhSays {
            taken_out: GhRead::LoggedIn { username: "ada".into(), token: None, renews: false },
            as_agents: GhRead::LoggedOut,
        }),
        ssh: Arc::new(SshSays(SshLogin::Key { username: "ada".into() })),
        pairing: Arc::new(PairingSays(PairingLink {
            hub_name: "Studio Mac".into(),
            hub_key: "studio-key".into(),
            relay: None,
            direct: Vec::new(),
            code: PairingCode::from("fixed-code"),
        })),
        ..in_memory_hub(clock)
    })
    .await
    .unwrap();

    assert_eq!(
        hub.hub_gh_login().await.unwrap(),
        GhLogin::LoggedIn { username: "ada".into(), works: GhLoginWorks::CouldntTell }
    );
    let logins = hub.hub_machine_logins().await;
    assert_eq!(logins.gh, Some(GhLogin::LoggedOut));
    assert_eq!(logins.ssh, SshLogin::Key { username: "ada".into() });

    let (access, _connection) = crate::incoming::ClientAccess::for_test("desktop");
    let protocol::client::pairing::StartOutcome::Created(pairing) = hub.pairing_start(&access).await.unwrap() else {
        panic!("no invitation")
    };
    assert_eq!(pairing.link.hub_name, "Studio Mac");
    assert_eq!(pairing.link.hub_key, "studio-key");
    assert_eq!(pairing.link.code, PairingCode::from("fixed-code"));

    let (paired, _) = hub.pair_by_key(&pairing.link.code, "Ada's iPhone", "phone-key", None).await.unwrap();
    assert_eq!(paired.id, DeviceId::from("phone-key"));
    assert_eq!(hub.device_list().await.unwrap().len(), 1);
    let (link, _) = hub.admit_listed("phone-key").await.unwrap();
    assert_eq!(link.device_name, "Ada's iPhone");
    hub.revoke_device(&access, paired.id).await.unwrap();
    assert!(hub.device_list().await.unwrap().is_empty());

    let unreachable = ToolServerUrl::typed("https://unreachable.example/mcp").unwrap();
    assert!(ToolSignIn::offline(CLIENT_DOCUMENT).find(&unreachable).await.is_err());
}

#[tokio::test]
async fn in_memory_seeding_observations_model_lists_updates_and_github_cache() {
    let pinned = 1_700_000_000_000;
    let hub = Hub::in_memory(in_memory_hub(Clock::fixed(pinned))).await.unwrap();
    hub.store().add_project(&ProjectId::from("r"), &"repo-r".into(), "repo", "/repo", pinned).unwrap();
    hub.store().insert_workspace(&workspace_w(pinned), &WorkspacePlacement::local_checkout("/repo"), None).unwrap();
    hub.store().insert_session(&idle_session(pinned), None).unwrap();

    let lines = Observation::WorkspaceLines {
        workspace_id: WorkspaceId::from("w"),
        lines: Observed::Current { value: LineCounts { added: 12, removed: 3 } },
        rev: Rev::default(),
    };
    hub.seed_observation(lines).await.unwrap();
    let list_key = ModelListKey::Preflight {
        provider: ProviderName::from("local"),
        agent: AgentKind::Claude,
        account: None,
        cli_version: None,
    };
    let catalog = ModelCatalog {
        offered: vec![protocol::fixtures::offer("sonnet", "Sonnet", &[Effort::High], Effort::High)],
        default_model: None,
    };
    hub.seed_model_list(
        ModelList { key: list_key.clone(), lookup: ModelLookup::Answered, rev: Rev::default() },
        Some(catalog),
    )
    .await
    .unwrap();
    hub.seed_hub_update(HubUpdate { looked_at_ms: pinned, problem: None, attempt: None, rev: Rev::default() })
        .await
        .unwrap();

    let repo = GithubRepositoryName::named("getroundhouse/roundhouse");
    let number = IssueNumber::try_from(9).unwrap();
    hub.seed_github_cache_summary(&repo, number, Some(seeded_issue(repo.clone(), number, pinned)), pinned);

    let records = hub.records_list().await.unwrap();
    assert_eq!(records.model_lists.len(), 1);
    assert!(records.hub_update.is_some());
    assert!(records.observations.iter().any(|o| matches!(o, Observation::WorkspaceLines { .. })));
    assert!(records.observations.iter().any(|o| matches!(o, Observation::ModelCatalog { .. })));

    hub.seed_observation_removed(ObservationKey::WorkspaceLines { workspace_id: WorkspaceId::from("w") })
        .await
        .unwrap();
    let (listed, _) = hub.observations_at(&Level::Hub).await.unwrap();
    assert!(!listed.iter().any(|o| matches!(o, Observation::WorkspaceLines { .. })));
    assert!(hub.github_cache.summary_kept(&crate::github_cache::Item::new(&repo, number)).is_some());
}

/// Served over a stream, a client on the hub's machine is admitted by the list as the loopback endpoint admits one,
/// so revoking its key closes it as it closes one that dialed.
#[tokio::test]
async fn a_client_served_over_a_stream_is_admitted_by_its_listed_key_and_closed_as_that_is_revoked() {
    let config = in_memory_hub(Clock::fixed(10_000));
    config.files.client_list.list("the-key", "the app");
    let hub = Hub::in_memory(config).await.unwrap();
    let (mut replies, mut requests, serving) = served(&hub, "the-key");

    let hello = ClientFrame {
        id: 1,
        request: ClientRequest::Hello(protocol::client::Hello {
            protocol_version: protocol::client::CLIENT_PROTOCOL_VERSION,
            oldest_protocol_version: None,
            client: "desktop".into(),
            device: None,
            streams: false,
            durable_retries_v1: false,
            client_7_companion: false,
        }),
    };
    requests.write_all(&protocol::frame::encode(&hello).unwrap()).await.unwrap();
    assert!(replies.next_line().await.unwrap().is_some(), "answered, so it's admitted");
    assert_eq!(hub.remote.connection_count(&DeviceId::from("the-key")), 1);

    let (manager, _registered) = crate::incoming::ClientAccess::for_test("manager");
    hub.revoke_device(&manager, DeviceId::from("the-key")).await.unwrap();

    tokio::time::timeout(Duration::from_secs(10), serving).await.unwrap().unwrap();
    assert_eq!(replies.next_line().await.unwrap(), None);
    assert_eq!(hub.remote.connection_count(&DeviceId::from("the-key")), 0);
}

#[tokio::test]
async fn revoking_a_client_interrupts_a_writer_blocked_draining_the_final_reply() {
    use tokio::io::AsyncReadExt as _;

    let config = in_memory_hub(Clock::fixed(10_000));
    config.files.client_list.list("the-key", "the app");
    let hub = Hub::in_memory(config).await.unwrap();
    let (mut client, server) = tokio::io::duplex(1);
    let (read, write) = tokio::io::split(server);
    let serving = tokio::spawn(crate::serve_stream(hub.clone(), "the-key", read, write));

    // No hello. The hub stops reading and drains the refusal into a one-byte pipe.
    let request = ClientFrame { id: 1, request: ClientRequest::HubStatus };
    client.write_all(&protocol::frame::encode(&request).unwrap()).await.unwrap();
    let within = Duration::from_secs(10);
    assert_eq!(tokio::time::timeout(within, client.read_u8()).await.unwrap().unwrap(), b'{');
    let (manager, _registered) = crate::incoming::ClientAccess::for_test("manager");
    hub.revoke_device(&manager, DeviceId::from("the-key")).await.unwrap();
    tokio::time::timeout(within, serving).await.unwrap().unwrap();
}

#[tokio::test]
async fn a_client_served_over_a_stream_whose_key_isnt_listed_is_closed_at_once() {
    let hub = Hub::in_memory(in_memory_hub(Clock::fixed(10_000))).await.unwrap();
    let (mut replies, _requests, serving) = served(&hub, "unlisted");

    tokio::time::timeout(Duration::from_secs(10), serving).await.unwrap().unwrap();
    assert_eq!(replies.next_line().await.unwrap(), None);
}

type Replies = tokio::io::Lines<tokio::io::BufReader<tokio::io::ReadHalf<tokio::io::DuplexStream>>>;

fn served(
    hub: &Arc<Hub>,
    key: &'static str,
) -> (Replies, tokio::io::WriteHalf<tokio::io::DuplexStream>, tokio::task::JoinHandle<()>) {
    let (client, served) = tokio::io::duplex(1 << 16);
    let (read, write) = tokio::io::split(served);
    let serving = tokio::spawn(crate::serve_stream(Arc::clone(hub), key, read, write));
    let (replies, requests) = tokio::io::split(client);
    (tokio::io::BufReader::new(replies).lines(), requests, serving)
}
