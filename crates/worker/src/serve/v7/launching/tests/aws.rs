use protocol::client::{ApiError, ErrorCode};
use protocol::fixtures::aws_role;
use protocol::worker::link_settings::LinkSettingsClient;
use protocol::worker::worktree_reads::WorktreeReadsClient;
use protocol::worker::{AwsSet, GitStatus};

use super::support::{in_a_terminal, inputs, launch, started, starting, stop};
use crate::aws::tests::support::{Ran, run};
use crate::git::tests::run as git;
use crate::tools::stand_in_hub::{Answered, Asked};

/// Up to the exchange with AWS, which `crate::aws` has the tests of.
#[tokio::test]
async fn an_agent_and_a_terminal_use_the_projects_role_and_their_tools_hear_what_the_hub_says_of_it() {
    let report = r#"printf '%s\n' "$AWS_CONFIG_FILE ${AWS_PROFILE:-none}""#;
    let mut starting = starting(report);
    let room = starting.room.path().to_owned();
    let mut machine = process::testing::git_environment();
    machine.set("SHELL", "/bin/sh").set("HOME", &room).set("AWS_PROFILE", "the-machines");
    starting.config.machine = machine.given();
    starting.config.pty_starter = env!("CARGO_BIN_FILE_SESSION_STARTER_session_starter").into();
    let files = room.join("state/aws");
    std::fs::create_dir_all(&files).unwrap();
    let running = starting.run().await;
    let mut hub = running.dialed().await;
    assert!(!files.exists(), "what the last worker left was still there once this one had dialed");
    let worktree = running.worktree();
    hub.tools().await;

    let set = AwsSet { role: Some(aws_role("Deploy")) };
    LinkSettingsClient::new(hub.client()).set_aws_role(set).await.unwrap().unwrap();
    let expected = format!("{} none", files.join("config").display());
    launch(&hub, inputs(&worktree), 1).await;
    assert_eq!(started(&room, 1).await, expected);
    in_a_terminal(&hub, &worktree, &format!("{report} >> '{}'", room.join("ran").display())).await;
    assert_eq!(started(&room, 2).await, expected);

    // Git can run a repository's own code even to read it.
    git(&worktree, &["init", "-q"]);
    let by_git = room.join("by-git");
    let hook = format!("{report} > '{}'; false", by_git.display());
    git(&worktree, &["config", "core.fsmonitor", &hook]);
    let status = GitStatus { path: worktree.to_str().unwrap().into(), archive_checkout: None };
    WorktreeReadsClient::new(hub.client()).status(status).snapshot().await.unwrap().unwrap();
    assert_eq!(std::fs::read_to_string(&by_git).unwrap().trim(), expected);

    let tool = run(&files);
    let call = hub.call().await;
    assert_eq!(call.asked, Asked::SignForAws);
    call.answer(Answered::Refused(ApiError::new(ErrorCode::Unavailable, "This project has no AWS role.")));
    assert_eq!(tool.await, Ran::failed("This project has no AWS role.\n"));

    let _room = stop(running, &hub).await;
    assert!(!files.exists(), "this worker's files were still there once it had ended");
}
