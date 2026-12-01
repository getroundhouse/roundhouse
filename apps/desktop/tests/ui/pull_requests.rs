//! The pull request's bar, from a fake hub holding what GitHub says of each workspace's pull request.

#![cfg(test)]

use client_core::fake_hub::{Asked, World};
use desktop::pull_request::Lookup;
use gpui_kit::{AppContext as _, TestAppContext};
use look::Work;
use protocol::fixtures::{observed, pull_request};
use protocol::model::{
    GithubLoginKind, GithubRepositoryName, Local, Observation, OwnPullRequest, OwnPullRequestDetail,
    OwnPullRequestSaid, OwnSummary, PrState, PullRequestDetail, Record, RepositoryUnseen, Rev, SessionStatus,
    WorkspaceId, WorkspaceStatus,
};

use crate::support::{FakeHub, Ui, open_on_the_world};

/// What `read` makes of the pull request as the pane showing has it.
fn lookup<T>(ui: &Ui<'_>, read: impl FnOnce(&Lookup<'_>) -> T) -> T {
    ui.cx.read_entity(&ui.pane().unwrap(), |p, _| read(&p.pull_request()))
}

fn state(ui: &Ui<'_>) -> Option<PrState> {
    lookup(ui, |lookup| lookup.pull_request().map(|pr| pr.summary.state))
}

fn own_pr(number: u64, state: PrState) -> OwnPullRequest {
    let mut pr = pull_request(number);
    pr.summary.said.state = state;
    OwnPullRequest { pull_request: pr, local: Local::default() }
}

/// Opens on a fake hub with one workspace (and its chat), returning the hub, UI, asked log, workspace ID, and a
/// revision past the hub's initial list.
fn open_workspace(
    cx: &mut TestAppContext,
    prepare: impl FnOnce(&mut World, &WorkspaceId),
) -> (FakeHub, Ui<'_>, Asked, WorkspaceId, Rev) {
    let mut world = World::default();
    let asked = world.asked.clone();
    let repo = world.repo("signals");
    let id = world.workspace(&repo, "ledger");
    world.chat(&id, SessionStatus::Idle, Vec::new());
    prepare(&mut world, &id);
    let later = world.after();
    let (fake, mut ui) = open_on_the_world(cx, world);
    ui.wait("the workspace", |ui| ui.pane().is_some());
    (fake, ui, asked, id, later)
}

/// The hub reads the pull request showing as often as the app shows it, so the app asks nothing itself, and shows
/// what each read finds, whatever made it, as the hub sends it.
#[gpui_kit::test]
fn the_pull_request_showing_is_what_the_hub_last_read(cx: &mut TestAppContext) {
    let (_fake, mut ui, asked, id, later) = open_workspace(cx, |_, _| {});
    ui.wait("it to have no pull request", |ui| lookup(ui, |lookup| *lookup == Lookup::Found(None)));
    let feed = ui.view().feed().unwrap();

    let send = |pr: &OwnPullRequest, rev: Rev| {
        feed.take_observation(Observation::WorkspacePullRequest {
            workspace_id: id.clone(),
            pull_request: observed::current(OwnPullRequestSaid { pull_request: Some(OwnSummary::of(pr)) }),
            rev,
        });
        feed.take_observation(Observation::WorkspacePullRequestDetail {
            workspace_id: id.clone(),
            detail: observed::current(OwnPullRequestDetail {
                pull_request: Some(PullRequestDetail::of(&pr.pull_request)),
            }),
            rev,
        });
    };

    send(&own_pr(7, PrState::Open), later);
    ui.wait("the open pull request", |ui| state(ui) == Some(PrState::Open));

    send(&own_pr(7, PrState::Merged), Rev::new(later.get() + 1));
    ui.wait("it to merge", |ui| state(ui) == Some(PrState::Merged));
    assert_eq!(asked.count("workspace_pull_request"), 0, "the app asks nothing itself");
}

/// GitHub showing the default no repository, once the project is linked to it, says nothing of whether the branch has a
/// pull request, so the hub knows none, and the bar says it can't see it, rather than offer to create one. Its action
/// opens Git in Settings, where an account that can see it is connected, and so does the warning in the workspace's
/// card.
#[gpui_kit::test]
fn a_repository_github_doesnt_show_has_a_bar_that_says_so_and_opens_git(cx: &mut TestAppContext) {
    let unseen = RepositoryUnseen {
        repository: GithubRepositoryName::named("railworks/roundhouse"),
        username: "ada".into(),
        login: GithubLoginKind::Gh,
        installation: None,
        said: "Could not resolve to a Repository with the name 'railworks/roundhouse'.".into(),
        approve_at: None,
    };
    let (_fake, mut ui, _asked, _id, _) = open_workspace(cx, |world, id| {
        world.github_says.unseen.insert(id.clone(), unseen);
    });

    ui.wait("unseen", |ui| lookup(ui, |lookup| matches!(lookup, Lookup::Unseen(_))));
    assert!(ui.shows_label("pull-request-bar", "Open Settings"), "and offers no Create PR");
    ui.click("pull-request-action");
    ui.wait("Git in Settings", |ui| ui.has("git-connect"));
    ui.click("settings-back");
    ui.hover("workspace-title");
    ui.wait_out_a_tooltip();
    ui.click("warning-open-git");
    ui.wait("Git in Settings from the card", |ui| ui.has("git-connect"));
}

#[gpui_kit::test]
fn a_merged_pull_request_offers_archive_in_its_bar_and_in_the_header_while_the_bar_is_hidden(cx: &mut TestAppContext) {
    let (_fake, mut ui, asked, id, later) = open_workspace(cx, |world, id| {
        world.github_says.pull_requests.insert(id.clone(), own_pr(7, PrState::Merged));
    });
    // The header stands in for the bar until the diff loads, so this waits for the bar itself.
    ui.wait("the bar to offer Archive", |ui| ui.shows_label("pull-request-bar", "Archive"));
    assert_eq!(ui.labelled("Archive").len(), 1, "only the bar offers it, and the header has none of its own");

    ui.press("secondary-shift-b");
    assert!(!ui.changes_open());
    assert!(ui.shows_label("pull-request-controls", "Archive"), "the header offers it in the bar's place");
    ui.click("pull-request-action");

    ui.wait("the hub to be asked to archive it", |_| {
        asked.last("workspace_archive").and_then(|v| v.get("id")?.as_str().map(str::to_string)) == Some(id.to_string())
    });
    let mut archived = ui.view().records().workspace(&id).unwrap().clone();
    archived.status = WorkspaceStatus::Archived;
    archived.rev = later;
    ui.view().feed().unwrap().take_record(Record::Workspace(archived));
    ui.wait("it to be archived", |ui| {
        ui.view().records().workspaces().iter().any(|w| w.id == id && w.status == WorkspaceStatus::Archived)
    });
}

fn work_shown(ui: &mut Ui<'_>, id: &WorkspaceId) -> Option<Work> {
    let view = ui.view.clone();
    ui.cx.update(|cx| view.read(cx).work_shown(id, cx))
}

/// The hub keeps every workspace's pull request on its record, so a row shows it without its workspace being opened,
/// and, as after an update, what the hub found is there the moment the app connects, even with GitHub out of reach.
#[gpui_kit::test]
fn a_rows_pull_request_shows_without_it_being_opened_and_at_once_when_the_app_opens_again(cx: &mut TestAppContext) {
    let mut world = World::default();
    let asked = world.asked.clone();
    let repo = world.repo("signals");
    let first = world.workspace(&repo, "ledger");
    world.chat(&first, SessionStatus::Idle, Vec::new());
    let second = world.workspace(&repo, "points");
    world.chat(&second, SessionStatus::Idle, Vec::new());
    world.github_says.pull_requests.insert(first.clone(), own_pr(7, PrState::Open));
    world.github_says.pull_requests.insert(second.clone(), own_pr(8, PrState::Open));
    let (_fake, mut ui) = open_on_the_world(cx, world);

    let both = |ui: &mut Ui| [&first, &second].iter().all(|id| work_shown(ui, id) == Some(Work::Open));
    ui.wait("both rows to show it, the other unopened", both);
    assert!(!ui.view().panes.contains_key(&first), "the other workspace was never opened");
    // The bar of the one showing has it from the feed's observation too, without asking the hub to read GitHub.
    ui.wait("the bar to show it", |ui| state(ui) == Some(PrState::Open));
    assert_eq!(asked.count("workspace_pull_request"), 0);
}
