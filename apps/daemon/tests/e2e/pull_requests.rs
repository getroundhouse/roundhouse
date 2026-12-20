#![cfg(test)]

use std::path::Path;

use client_core::Connection;
use hub::GithubPullRequestState::{Merged, Open};
use hub::Watchers;
use protocol::client::subscriptions::Subject;
use protocol::model::{BranchName, Head, PrState, WorkspaceId};

use crate::carrying_on::update;
use crate::support::github::{StandInGithub, pull_request_on, workspace_on_github};
use crate::support::{self, is_alive, started_pid, wait_for_turn_end, wait_until};

fn recorded(client: &Connection, id: &WorkspaceId) -> Option<u64> {
    support::workspace(client, id).pull_request_linked().map(|link| link.number.get())
}

#[test]
fn following_a_workspace_records_its_pull_request_for_other_clients_and_after_a_restart() {
    let github = StandInGithub::start();
    let (mut daemon, _gh) = github.daemon();
    let client = daemon.client();
    let (workspace, _) = github.pushed_workspace(&daemon, &client);
    github.say_from(7, Open, workspace.branch.as_str());

    let asked = pull_request_on(&client, &workspace.id, |pr| pr.pull_request.number.get() == 7);
    github.fail(true);
    daemon.restart_hub();
    let client = daemon.client();

    let url = "https://github.com/example/project/pull/7";
    let said = &asked.pull_request.summary;
    assert_eq!((asked.pull_request.number.get(), said.state, said.about.url.as_str()), (7, PrState::Open, url));
    // GitHub is out of reach, so this is what the last hub found.
    assert_eq!(recorded(&client, &workspace.id), Some(7), "kept through the restart");
}

/// The hub's own tests of `own::judging` take the cases one by one, and this walks them through a real worker.
#[test]
fn which_pull_request_is_the_workspaces_goes_by_the_branch_its_pushed_to() {
    let github = StandInGithub::start();
    let (daemon, _gh) = github.daemon();
    let client = daemon.client();
    let (workspace, _) = workspace_on_github(&daemon, &client);
    let branch = workspace.branch.as_str();
    let following = client.follow(Subject::Workspace { id: workspace.id.clone() }).unwrap();
    support::wait_for_pull_request_looked_for(&client, &workspace.id);
    assert_eq!(recorded(&client, &workspace.id), None, "pushed nowhere");
    assert_eq!(github.queries(), 0);
    drop(following);

    github.say_from(8, Open, branch);
    github.push(&workspace);
    let opened = pull_request_on(&client, &workspace.id, |pr| pr.pull_request.number.get() == 8);
    assert_eq!((opened.local.ahead, opened.local.behind), (0, 1), "with a commit to pull");

    github.say_from(8, Merged, branch);
    github.say_from(9, Open, branch);
    let newer = pull_request_on(&client, &workspace.id, |pr| pr.pull_request.number.get() == 9);
    assert_eq!(newer.pull_request.summary.state, PrState::Open);
}

/// The hub starts as it does after an update, when nobody has opened any workspace yet. Both are read as the machine's
/// own `gh`, together.
#[test]
fn a_starting_hub_reads_every_workspaces_pull_request_without_being_asked() {
    let github = StandInGithub::start();
    let (mut daemon, _gh) = github.daemon_watching(Watchers { pull_requests: true, ..Watchers::NONE });
    let client = daemon.client();
    let (first, _) = github.pushed_workspace(&daemon, &client);
    let (second, _) = github.pushed_workspace(&daemon, &client);
    github.say_from(7, Open, first.branch.as_str());
    github.say_from(8, Open, second.branch.as_str());

    update(&mut daemon);
    let client = daemon.client();
    let _following = following_the_hub(&client);

    wait_until("both to be read", || {
        recorded(&client, &first.id) == Some(7) && recorded(&client, &second.id) == Some(8)
    });
}

/// Has the hub read what nobody asked for, as an app connecting does, until what this returns is dropped.
fn following_the_hub(client: &Connection) -> client_core::Subscription {
    client.follow(Subject::Hub).unwrap()
}

/// A merged pull request is the workspace's only until the worktree checks out another branch, so the hub reads it
/// again then, though a merged one isn't read otherwise.
#[test]
fn checking_out_another_branch_reads_the_pull_request_again_though_it_was_merged() {
    let github = StandInGithub::start();
    let (daemon, _gh) = github.daemon();
    let client = daemon.client();
    let (workspace, _) = github.pushed_workspace(&daemon, &client);
    github.say_from(7, Open, workspace.branch.as_str());
    pull_request_on(&client, &workspace.id, |pr| pr.pull_request.summary.state == PrState::Open);
    github.say_from(7, Merged, workspace.branch.as_str());
    let merged = pull_request_on(&client, &workspace.id, |pr| pr.pull_request.summary.state == PrState::Merged);
    let head = |client: &Connection| {
        let known = |branches: Option<&_>| branches.is_some();
        support::branches_once(client, &workspace.id, "the branches", known).map(|branches| branches.head)
    };
    let started_on = Head::Branch { name: workspace.branch.clone() };
    assert_eq!(head(&client), Some(started_on), "known before it moves");
    assert_eq!(merged.pull_request.number.get(), 7);

    support::git(Path::new(&workspace.path.unwrap()), &["switch", "-q", "-c", "next-thing"]);

    wait_until("the pull request to be read again", || recorded(&client, &workspace.id).is_none());
    let found_on = support::workspace(&client, &workspace.id).pull_request_branch;
    assert_eq!(head(&client), Some(Head::Branch { name: BranchName::from("next-thing") }));
    assert_eq!(found_on, Some(BranchName::from("next-thing")), "found on the branch it's on now");
}

/// It's stopped, so two hundred workspaces don't keep two hundred workers running.
#[test]
fn a_worker_started_only_for_a_read_is_stopped_after() {
    let github = StandInGithub::start();
    let (mut daemon, _gh) = github.daemon_watching(Watchers { pull_requests: true, ..Watchers::NONE });
    let client = daemon.client();
    let (workspace, session) = github.pushed_workspace(&daemon, &client);
    github.say_from(7, Open, workspace.branch.as_str());

    update(&mut daemon);
    let client = daemon.client();
    let _following = following_the_hub(&client);
    wait_until("it to be read", || recorded(&client, &workspace.id) == Some(7));

    wait_until("its worker to stop", || client.hub_status().unwrap().workers == 0);
    client.session_prompt(&session.id, "say:still here", None).unwrap();
    assert!(support::assistant_text(&wait_for_turn_end(&client, &session.id, 1)).ends_with("still here"));
}

#[test]
fn a_worker_started_only_for_a_read_stays_once_a_prompt_wants_it() {
    let github = StandInGithub::start();
    let (mut daemon, _gh) = github.daemon_watching(Watchers { pull_requests: true, ..Watchers::NONE });
    let client = daemon.client();
    let (workspace, session) = github.pushed_workspace(&daemon, &client);
    github.say_from(7, Open, workspace.branch.as_str());
    let asked = github.queries();
    github.hold();

    update(&mut daemon);
    let client = daemon.client();
    let _following = following_the_hub(&client);
    wait_until("it to be read again", || github.queries() > asked);
    client.session_prompt(&session.id, "hang", None).unwrap();
    let mut agent = None;
    wait_until("the prompt's agent to start", || {
        agent = started_pid(&support::read_all(&client, &session.id));
        agent.is_some()
    });
    github.release();
    wait_until("it to be read", || recorded(&client, &workspace.id) == Some(7));

    assert!(is_alive(agent.unwrap()), "the prompt's agent went with the read's worker");
}

/// The last fifth of GitHub's limit is left to agents and to reads someone is waiting on.
#[test]
fn reads_nobody_asked_for_leave_the_last_of_githubs_limit_to_the_rest() {
    let github = StandInGithub::start();
    let (mut daemon, _gh) = github.daemon_watching(Watchers { pull_requests: true, ..Watchers::NONE });
    let client = daemon.client();
    let (workspace, _) = github.pushed_workspace(&daemon, &client);
    github.say_from(7, Open, workspace.branch.as_str());
    github.leave(900);
    let asked = github.queries();

    update(&mut daemon);
    let client = daemon.client();
    let _following = following_the_hub(&client);
    wait_until("GitHub to be asked", || github.queries() > asked);
    wait_until("the worker started for the token to stop", || client.hub_status().unwrap().workers == 0);

    assert_eq!(github.queries(), asked + 1, "it asked only which pull requests the branch has");
    assert_eq!(recorded(&client, &workspace.id), None, "it wasn't read");
    let read = pull_request_on(&client, &workspace.id, |pr| pr.pull_request.number.get() == 7);
    assert_eq!(read.pull_request.summary.state, PrState::Open);
}
