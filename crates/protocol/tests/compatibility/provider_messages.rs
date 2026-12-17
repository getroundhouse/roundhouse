//! Spelled out, since a provider can be written in any language against what goes over the wire, and can be older or
//! newer than its hub.

use protocol::client::{ApiError, ErrorCode};
use protocol::frame;
use protocol::provider::{
    Capabilities, ClonePersistence, Command, Create, Destroy, EndWorker, Feature, Hello, HelloReply, Instance,
    InstanceState, Instances, KillWorker, MakeBaseImage, OpenPreflight, ProviderCall, ProviderEvent, ProviderFrame,
    ProviderOutcome, ProviderRequest, ProviderResponse, PublishedWorker, Size, Start, WorkerBinary, WorkerBuilds,
    WorkerEnvironment, WorkerFilesystem, WorkerLiveness, WorkerMachines, WorkerState, WorkerStateReply,
};

use super::keeps_its_form;

fn call(request: ProviderRequest) -> ProviderCall {
    ProviderCall { id: 7, request }
}

/// A hub from before hubs sent any leaves `published_workers` out, as the start among every request does, and a
/// provider from before reads a start that has it as one with no worker for its target.
#[test]
fn a_start_that_names_a_published_worker_keeps_its_form() {
    keeps_its_form(
        &call(ProviderRequest::Start(Start {
            instance_id: "i".into(),
            workers: WorkerBuilds {
                files: Vec::new(),
                published: vec![PublishedWorker {
                    target: "aarch64-unknown-linux-gnu".into(),
                    url: "https://releases.example/Roundhouse-0.1.7-linux-arm64-hub.tar.gz".into(),
                    sha256: [0xab; 32].into(),
                }],
            },
            ticket: "eyJ0aWNrZXQiOiJpdCJ9".to_string().into(),
        })),
        r#"{"id":7,"request":{"method":"start","instance_id":"i","workers":[],"published_workers":[{"target":"aarch64-unknown-linux-gnu","url":"https://releases.example/Roundhouse-0.1.7-linux-arm64-hub.tar.gz","sha256":"abababababababababababababababababababababababababababababababab"}],"ticket":"eyJ0aWNrZXQiOiJpdCJ9"}}"#,
    );
}

#[test]
fn every_request_keeps_its_form() {
    keeps_its_form(
        &call(ProviderRequest::Create(Create {
            instance_id: "i".into(),
            from: Some("base".into()),
            size: Some(Size { cpus: 4, memory_mib: 8192 }),
        })),
        r#"{"id":7,"request":{"method":"create","instance_id":"i","from":"base","size":{"cpus":4,"memory_mib":8192}}}"#,
    );
    keeps_its_form(
        &call(ProviderRequest::Start(Start {
            instance_id: "i".into(),
            workers: WorkerBuilds {
                files: vec![WorkerBinary {
                    target: "x86_64-unknown-linux-gnu".into(),
                    path: "/opt/roundhouse/worker".into(),
                    sha256: "ab12".into(),
                }],
                published: Vec::new(),
            },
            ticket: "eyJ0aWNrZXQiOiJpdCJ9".to_string().into(),
        })),
        r#"{"id":7,"request":{"method":"start","instance_id":"i","workers":[{"target":"x86_64-unknown-linux-gnu","path":"/opt/roundhouse/worker","sha256":"ab12"}],"ticket":"eyJ0aWNrZXQiOiJpdCJ9"}}"#,
    );
    keeps_its_form(
        &call(ProviderRequest::EndWorker(EndWorker { instance_id: "i".into() })),
        r#"{"id":7,"request":{"method":"end_worker","instance_id":"i"}}"#,
    );
    keeps_its_form(
        &call(ProviderRequest::KillWorker(KillWorker { instance_id: "i".into() })),
        r#"{"id":7,"request":{"method":"kill_worker","instance_id":"i"}}"#,
    );
    keeps_its_form(
        &call(ProviderRequest::Destroy(Destroy { instance_id: "i".into() })),
        r#"{"id":7,"request":{"method":"destroy","instance_id":"i"}}"#,
    );
    keeps_its_form(&call(ProviderRequest::List), r#"{"id":7,"request":{"method":"list"}}"#);
    keeps_its_form(
        &call(ProviderRequest::OpenPreflight(OpenPreflight {
            project: protocol::model::RepoOrigin::Checkout { path: "/repo".into() },
            agent: protocol::model::AgentKind::Codex,
        })),
        r#"{"id":7,"request":{"method":"open_preflight","project":{"kind":"checkout","path":"/repo"},"agent":"codex"}}"#,
    );
    keeps_its_form(
        &call(ProviderRequest::MakeBaseImage(MakeBaseImage { instance_id: "i".into(), report_storage: false })),
        r#"{"id":7,"request":{"method":"make_base_image","instance_id":"i"}}"#,
    );
    keeps_its_form(
        &call(ProviderRequest::WorkerState(WorkerState { instance_id: "i".into() })),
        r#"{"id":7,"request":{"method":"worker_state","instance_id":"i"}}"#,
    );
}

fn reply(response: ProviderResponse) -> ProviderFrame {
    ProviderFrame::Reply { id: 7, outcome: ProviderOutcome::Response(response) }
}

#[test]
fn every_response_and_event_keeps_its_form() {
    keeps_its_form(&reply(ProviderResponse::Ok), r#"{"frame":"reply","id":7,"response":{"result":"ok"}}"#);
    keeps_its_form(
        &ProviderFrame::Reply { id: 7, outcome: ProviderOutcome::Error(ApiError::new(ErrorCode::NotFound, "no i")) },
        r#"{"frame":"reply","id":7,"error":{"code":"not_found","message":"no i"}}"#,
    );
    keeps_its_form(
        &reply(ProviderResponse::Instances(Instances {
            instances: vec![
                Instance { instance_id: "i".into(), state: InstanceState::Running, base_image: false, epoch: None },
                Instance { instance_id: "base".into(), state: InstanceState::Stopped, base_image: true, epoch: None },
            ],
        })),
        r#"{"frame":"reply","id":7,"response":{"result":"instances","instances":[{"instance_id":"i","state":"running","base_image":false},{"instance_id":"base","state":"stopped","base_image":true}]}}"#,
    );
    keeps_its_form(
        &ProviderFrame::Event {
            event: ProviderEvent::InstanceEnding {
                instance_id: "i".into(),
                at_ms: Some(1_700_000_000_000),
                reason: "the cloud is taking back a spot instance".into(),
            },
        },
        r#"{"frame":"event","event":{"kind":"instance_ending","instance_id":"i","at_ms":1700000000000,"reason":"the cloud is taking back a spot instance"}}"#,
    );
    keeps_its_form(
        &ProviderFrame::Event {
            event: ProviderEvent::InstanceLost { instance_id: "i".into(), reason: "its host is gone".into() },
        },
        r#"{"frame":"event","event":{"kind":"instance_lost","instance_id":"i","reason":"its host is gone"}}"#,
    );
}

#[test]
fn every_worker_state_keeps_its_form() {
    keeps_its_form(
        &reply(ProviderResponse::WorkerState(WorkerStateReply { state: WorkerLiveness::Gone })),
        r#"{"frame":"reply","id":7,"response":{"result":"worker_state","state":"gone"}}"#,
    );
    for (state, name) in [(WorkerLiveness::Running, "running"), (WorkerLiveness::Gone, "gone")] {
        keeps_its_form(&state, &format!("\"{name}\""));
    }
    // One a newer provider says reads as none the hub can act on.
    let newer: WorkerLiveness = frame::decode(b"\"asleep\"").unwrap();
    assert_eq!(newer, WorkerLiveness::Unknown);
}

#[test]
fn every_instance_state_keeps_its_form() {
    let states = [
        (InstanceState::Stopped, "stopped"),
        (InstanceState::Starting, "starting"),
        (InstanceState::Running, "running"),
        (InstanceState::Stopping, "stopping"),
    ];
    for (state, name) in states {
        keeps_its_form(&state, &format!("\"{name}\""));
    }
}

/// Spelled out, because a hub and a provider that differ by a break find a version they share through these.
#[test]
fn the_provider_hellos_keep_their_form() {
    let hello = ProviderCall {
        id: 1,
        request: ProviderRequest::Hello(Hello {
            protocol_version: 2,
            oldest_protocol_version: 1,
            hub_id: "h".into(),
            build: "b".into(),
        }),
    };
    assert_eq!(
        frame::encode(&hello).unwrap(),
        b"{\"id\":1,\"request\":{\"method\":\"hello\",\"protocol_version\":2,\"oldest_protocol_version\":1,\"hub_id\":\"h\",\"build\":\"b\"}}\n"
    );

    // As one built before the hub that runs it says its name.
    let reply: ProviderFrame = frame::decode(
        br#"{"frame":"reply","id":1,"response":{"result":"hello","protocol_version":1,"adapter":"local","build":"b","capabilities":{"targets":["aarch64-apple-darwin"],"features":["filesystem_survives_stop"]}}}"#,
    )
    .unwrap();

    let ProviderFrame::Reply {
        outcome:
            ProviderOutcome::Response(ProviderResponse::Hello(HelloReply {
                protocol_version,
                provider,
                capabilities,
                environment,
                ..
            })),
        ..
    } = reply
    else {
        panic!("{reply:?}");
    };
    assert_eq!(protocol_version, 1);
    assert_eq!(provider, "local");
    assert_eq!(capabilities.targets, ["aarch64-apple-darwin".into()]);
    assert!(capabilities.has(Feature::FilesystemSurvivesStop) && !capabilities.has(Feature::BaseImages));
    assert_eq!(environment, WorkerEnvironment::default(), "omitted environment defaults to separate ephemeral compute");
}

#[test]
fn a_providers_hello_is_written_as_a_hub_reads_it() {
    let hello = ProviderResponse::Hello(HelloReply {
        info: None,
        protocol_version: 1,
        provider: "local".into(),
        build: "b".into(),
        capabilities: Capabilities {
            targets: vec!["aarch64-apple-darwin".into()],
            features: vec![Feature::FilesystemSurvivesStop],
        },
        environment: WorkerEnvironment::default(),
    });

    keeps_its_form(
        &reply(hello),
        r#"{"frame":"reply","id":7,"response":{"result":"hello","protocol_version":1,"provider":"local","build":"b","capabilities":{"targets":["aarch64-apple-darwin"],"features":["filesystem_survives_stop"]}}}"#,
    );

    let on_hub = ProviderResponse::Hello(HelloReply {
        info: None,
        protocol_version: 1,
        provider: "local".into(),
        build: "b".into(),
        capabilities: Capabilities::default(),
        environment: WorkerEnvironment::HUB_MACHINE,
    });
    keeps_its_form(
        &reply(on_hub),
        r#"{"frame":"reply","id":7,"response":{"result":"hello","protocol_version":1,"provider":"local","build":"b","capabilities":{"targets":[],"features":[]},"environment":{"filesystem":"hub","clones":"persistent"}}}"#,
    );

    // Machines that workspaces may share aren't sent, so such an environment keeps the form it had before the field.
    let per_workspace = ProviderResponse::Hello(HelloReply {
        info: None,
        protocol_version: 1,
        provider: "sandboxes".into(),
        build: "b".into(),
        capabilities: Capabilities::default(),
        environment: WorkerEnvironment { machines: WorkerMachines::PerWorkspace, ..WorkerEnvironment::default() },
    });
    keeps_its_form(
        &reply(per_workspace),
        r#"{"frame":"reply","id":7,"response":{"result":"hello","protocol_version":1,"provider":"sandboxes","build":"b","capabilities":{"targets":[],"features":[]},"environment":{"filesystem":"separate","clones":"ephemeral","machines":"per_workspace"}}}"#,
    );
}

#[test]
fn a_list_reads_with_fields_it_doesnt_know() {
    let call: ProviderCall = frame::decode(br#"{"id":4,"request":{"method":"list","newer":1}}"#).unwrap();
    let row: Instance = frame::decode(br#"{"instance_id":"i","state":"running","epoch":"local:7"}"#).unwrap();

    assert_eq!(call, ProviderCall { id: 4, request: ProviderRequest::List });
    assert_eq!(row.epoch, None);
}

#[test]
fn a_provider_two_row_without_an_epoch_keeps_its_form() {
    let original = [0xa3, 1, 0x61, b'i', 2, 0x82, 3, 0xa0, 3, 0xf4];
    let row: Instance = rrpc::decode(&original).unwrap();

    assert_eq!(
        row,
        Instance { instance_id: "i".into(), state: InstanceState::Running, base_image: false, epoch: None }
    );
    assert_eq!(rrpc::encode(row).unwrap(), original);
}

#[test]
fn what_a_provider_leaves_out_it_doesnt_have() {
    let capabilities: Capabilities = frame::decode(b"{}").unwrap();
    let instance: Instance = frame::decode(br#"{"instance_id":"i","state":"running"}"#).unwrap();

    assert_eq!(capabilities, Capabilities::default());
    assert!(!instance.base_image);
}

#[test]
fn a_provider_request_from_a_newer_hub_still_decodes_with_its_id() {
    let line = br#"{"id":4,"request":{"method":"from_a_newer_hub","instance_id":"i","count":2}}"#;

    let call: ProviderCall = frame::decode(line).unwrap();

    assert_eq!(call, ProviderCall { id: 4, request: ProviderRequest::Unknown });
}

#[test]
fn an_event_state_or_feature_from_a_newer_provider_reads_as_unknown() {
    let event: ProviderFrame =
        frame::decode(br#"{"frame":"event","event":{"kind":"from_a_newer_provider","instance_id":"i"}}"#).unwrap();
    let state: InstanceState = frame::decode(br#""hibernating""#).unwrap();
    let capabilities: Capabilities = frame::decode(br#"{"features":["teleports"]}"#).unwrap();
    let environment: WorkerEnvironment =
        frame::decode(br#"{"filesystem":"mounted","clones":"snapshotted","machines":"clustered"}"#).unwrap();

    assert_eq!(event, ProviderFrame::Event { event: ProviderEvent::Unknown });
    assert_eq!(state, InstanceState::Unknown);
    assert_eq!(capabilities.features, [Feature::Unknown]);
    assert_eq!(
        environment,
        WorkerEnvironment {
            filesystem: WorkerFilesystem::Unknown,
            clones: ClonePersistence::Unknown,
            machines: WorkerMachines::Unknown,
        }
    );
}

#[test]
fn a_create_leaves_out_what_it_doesnt_set() {
    let create = ProviderCall {
        id: 2,
        request: ProviderRequest::Create(Create { instance_id: "i".into(), from: None, size: None }),
    };

    assert_eq!(
        frame::encode(&create).unwrap(),
        b"{\"id\":2,\"request\":{\"method\":\"create\",\"instance_id\":\"i\"}}\n"
    );
}

#[test]
fn a_preflight_answers_with_a_command_and_a_provider_refuses_with_an_api_error() {
    let command: ProviderFrame = frame::decode(
        br#"{"frame":"reply","id":5,"response":{"result":"command","program":"incus","args":["exec","i"],"env":[["A","b"]]}}"#,
    )
    .unwrap();
    let refused: ProviderFrame =
        frame::decode(br#"{"frame":"reply","id":6,"error":{"code":"unsupported","message":"no"}}"#).unwrap();

    let sent =
        Command { program: "incus".into(), args: vec!["exec".into(), "i".into()], env: vec![("A".into(), "b".into())] };
    assert_eq!(
        command,
        ProviderFrame::Reply { id: 5, outcome: ProviderOutcome::Response(ProviderResponse::Command(sent)) }
    );
    let error = ApiError::new(ErrorCode::Unsupported, "no");
    assert_eq!(refused, ProviderFrame::Reply { id: 6, outcome: ProviderOutcome::Error(error) });
}
