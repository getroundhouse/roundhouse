#![cfg(test)]

use desktop::pull_request::Lookup;
use gpui_kit::{AppContext as _, TestAppContext};
use look::Work;
use protocol::client::workspaces::WorkspaceArchive;
use protocol::fixtures::pull_request;
use protocol::model::{
    GithubLoginKind, GithubRepositoryName, Local, OwnPullRequest, PrState, RepositoryUnseen, SessionStatus,
    WorkspaceId, WorkspaceStatus,
};
use test_hub::{Asked, TestHub};

use crate::support::Ui;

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

fn open_workspace(
    cx: &mut TestAppContext,
    prepare: impl FnOnce(&TestHub, &WorkspaceId),
) -> (TestHub, Ui<'_>, Asked, WorkspaceId) {
    let hub = TestHub::new();
    let asked = hub.asked();
    let project = hub.project("signals");
    let id = hub.workspace(&project, "ledger");
    hub.chat(&id, SessionStatus::Idle, Vec::new());
    prepare(&hub, &id);
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the workspace", |ui| ui.pane().is_some());
    (hub, ui, asked, id)
}

#[gpui_kit::test]
fn the_pull_request_showing_is_what_the_hub_last_read(cx: &mut TestAppContext) {
    let (hub, mut ui, asked, id) = open_workspace(cx, |_, _| {});
    ui.wait("it to have no pull request", |ui| lookup(ui, |lookup| *lookup == Lookup::Found(None)));

    hub.set_pull_request(&id, Some(&own_pr(7, PrState::Open)));
    ui.wait("the open pull request", |ui| state(ui) == Some(PrState::Open));

    hub.set_pull_request(&id, Some(&own_pr(7, PrState::Merged)));
    ui.wait("it to merge", |ui| state(ui) == Some(PrState::Merged));
    assert_eq!(asked.count("workspace_pull_request"), 0, "the app asks nothing itself");
}

/// GitHub hiding the repository says nothing of whether the branch has a pull request, so the bar doesn't offer to
/// create one.
#[gpui_kit::test]
fn a_repository_github_doesnt_show_has_a_bar_that_says_so_and_opens_git(cx: &mut TestAppContext) {
    let unseen = RepositoryUnseen {
        account: None,
        repository: GithubRepositoryName::named("railworks/roundhouse"),
        username: "ada".into(),
        login: GithubLoginKind::Gh,
        installation: None,
        said: "Could not resolve to a Repository with the name 'railworks/roundhouse'.".into(),
        approve_at: None,
    };
    let (_hub, mut ui, _asked, _id) = open_workspace(cx, |hub, id| {
        hub.set_repository_unseen(id, unseen);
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
    let (_hub, mut ui, asked, id) = open_workspace(cx, |hub, id| {
        hub.set_pull_request(id, Some(&own_pr(7, PrState::Merged)));
    });
    // The header stands in for the bar until the diff loads, so this waits for the bar itself.
    ui.wait("the bar to offer Archive", |ui| ui.shows_label("pull-request-bar", "Archive"));
    assert_eq!(ui.labelled("Archive").len(), 1, "only the bar offers it, and the header has none");

    ui.press("secondary-shift-b");
    assert!(!ui.changes_open());
    assert!(ui.shows_label("pull-request-controls", "Archive"), "the header offers it in the bar's place");
    ui.click("pull-request-action");

    ui.wait("the hub to be asked to archive it", |_| {
        asked.last_input::<(WorkspaceArchive,)>("Workspaces.archive").is_some_and(|(request,)| request.id == id)
    });
    ui.wait("it to be archived", |ui| {
        ui.view().records().workspaces().iter().any(|w| w.id == id && w.status == WorkspaceStatus::Archived)
    });
}

fn work_shown(ui: &mut Ui<'_>, id: &WorkspaceId) -> Option<Work> {
    let view = ui.view.clone();
    ui.cx.update(|cx| view.read(cx).work_shown(id, cx))
}

#[gpui_kit::test]
fn a_rows_pull_request_shows_without_it_being_opened_and_at_once_when_the_app_opens_again(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let asked = hub.asked();
    let project = hub.project("signals");
    let first = hub.workspace(&project, "ledger");
    hub.chat(&first, SessionStatus::Idle, Vec::new());
    let second = hub.workspace(&project, "points");
    hub.chat(&second, SessionStatus::Idle, Vec::new());
    hub.set_pull_request(&first, Some(&own_pr(7, PrState::Open)));
    hub.set_pull_request(&second, Some(&own_pr(8, PrState::Open)));
    let mut ui = Ui::open_on(cx, &hub);

    let both = |ui: &mut Ui| [&first, &second].iter().all(|id| work_shown(ui, id) == Some(Work::Open));
    ui.wait("both rows to show it, the other unopened", both);
    assert!(!ui.view().panes.contains_key(&first), "the other workspace was never opened");
    ui.wait("the bar to show it", |ui| state(ui) == Some(PrState::Open));
    assert_eq!(asked.count("workspace_pull_request"), 0);
}
