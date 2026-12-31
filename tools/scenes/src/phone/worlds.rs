//! The chats are those of the desktop's screens, from `spec_screens`, so a chat reads the same in both galleries.

use protocol::capability::Claimed;
use protocol::capability::settings::{Effort, ModelCatalog};
use protocol::fixtures::observed;
use protocol::model::{
    AgentDescription, AgentKind, ChatId, CheckState, Local, OwnPullRequest, PrState, Summary, Title, WorkspaceId,
    WorkspaceStatus,
};
use spec_screens::{chats, directed_chats, follow_chats, model_chats, proposal_chats, question_chats, subagent_chats};
use test_hub::{AgentOffer, GithubAnswer, GithubPullRequests, GithubScript, TestHub, Turn};

/// The fourth workspace made, which each screen about a chat opens.
pub(super) const FOCUS_ROW: &str = "workspace-ws-4";

pub(super) fn empty() -> TestHub {
    let hub = TestHub::new();
    hub.project("roundhouse");
    hub.project("signal-box");
    hub
}

pub(super) fn chat_start() -> TestHub {
    let (hub, focus) = parser_workspace(test_hub::starts::with_reviewer());
    test_hub::starts::reviewing(&hub, &focus);
    hub
}

pub(super) fn workspace_start<T>(seed: impl FnOnce(&TestHub, &WorkspaceId) -> T) -> TestHub {
    let (hub, focus) = parser_workspace(TestHub::new());
    seed(&hub, &focus);
    hub
}

fn parser_workspace(hub: TestHub) -> (TestHub, WorkspaceId) {
    let (hub, focus) = workspaces_in(hub);
    hub.update_workspace(&focus, |workspace| {
        workspace.title = Title::tidied("Parser cleanup");
        workspace.branch = "parser-cleanup".into();
    });
    (hub, focus)
}

pub(super) fn workspaces() -> (TestHub, WorkspaceId) {
    workspaces_in(TestHub::new())
}

fn workspaces_in(hub: TestHub) -> (TestHub, WorkspaceId) {
    let roundhouse = hub.project("roundhouse");
    let signal_box = hub.project("signal-box");
    let made = |project, name: &str, title: Option<&str>| {
        let id = hub.workspace(project, name);
        hub.update_workspace(&id, |w| w.title = title.and_then(Title::tidied));
        id
    };
    let alder = made(&roundhouse, "alder", Some("Fix the login redirect"));
    hub.chat(&alder, Turn::Idle, Vec::new());
    let birch = made(&roundhouse, "birch", Some("Speed up opening a large diff"));
    hub.chat(&birch, Turn::Working, Vec::new());
    let cedar = made(&roundhouse, "cedar", Some("Ask before deleting files"));
    hub.chat(&cedar, Turn::Working, chats::sidebar_approval());
    let focus = made(&roundhouse, "aspen", Some("Show PR state in the sidebar"));
    let elm = made(&signal_box, "elm", Some("Retry a failed setup"));
    hub.chat(&elm, Turn::Interrupted, Vec::new());
    hub.chat(&made(&signal_box, "fir", None), Turn::Idle, Vec::new());
    let archived = made(&signal_box, "hazel", None);
    hub.update_workspace(&archived, |w| w.status = WorkspaceStatus::Archived);

    hub.update_workspace(&focus, |w| w.branch = "sidebar-pr-state".into());
    let found = |change: fn(&mut Summary)| {
        let mut own = open();
        change(&mut own.pull_request.summary.said);
        own
    };
    hub.set_pull_request(&alder, Some(&found(|pr| pr.state = PrState::Merged)));
    hub.set_pull_request(&cedar, Some(&found(|pr| pr.is_draft = true)));
    hub.set_pull_request(&focus, Some(&found(|_| {})));
    (hub, focus)
}

pub(super) const fn outline(name: &'static str, latest: bool) -> super::screens::Screen {
    use super::screens::{Hub, Screen, Step};
    let steps: &'static [Step] = if latest {
        &[Step::OpenChat(FOCUS_ROW), Step::BrowseOutline { latest: true }]
    } else {
        &[Step::OpenChat(FOCUS_ROW), Step::BrowseOutline { latest: false }]
    };
    Screen { name, hub: Hub::Holds(long_chat), steps }
}

fn long_chat() -> TestHub {
    let (hub, focus) = workspaces();
    hub.chat(&focus, Turn::Idle, crate::gallery::long_chats::many_turns());
    hub
}

pub(super) fn hub() -> TestHub {
    finished_chat(workspaces())
}

/// A hub that runs Claude, Codex and Antigravity, with Claude's chat open.
pub(super) fn every_agent() -> TestHub {
    let models = protocol::fixtures::claude_models();
    let offers = agents::descriptions().into_iter().map(|a| AgentOffer::static_models(a, models.clone())).collect();
    finished_chat(workspaces_in(TestHub::builder().agent_offers(offers).build()))
}

fn finished_chat((hub, focus): (TestHub, WorkspaceId)) -> TestHub {
    let chat = hub.chat(&focus, Turn::Idle, chats::finished());
    hub.last_turn_took(&chat, 108_000);
    hub
}

pub(super) fn rerouted() -> TestHub {
    let mut capabilities = protocol::capability::Capabilities::default();
    capabilities.settings.models = Some(Claimed {});
    let codex_models = ModelCatalog {
        offered: vec![protocol::fixtures::offer("gpt-6-luna", "GPT-6 Luna", &[Effort::Xhigh], Effort::Xhigh)],
        default_model: None,
    };
    let codex = AgentDescription {
        kind: AgentKind::Codex,
        name: "Codex".into(),
        managed_version: None,
        usage_heading: "Codex usage".into(),
        sign_in: None,
        login: None,
        capabilities,
    };
    let offers = vec![
        AgentOffer::static_models(protocol::fixtures::claude(), protocol::fixtures::claude_models()),
        AgentOffer::static_models(codex, codex_models),
    ];
    let hub = TestHub::builder().agent_offers(offers).build();
    let (hub, focus) = workspaces_in(hub);
    let change = model_chats::Change::AfterFirstReply;
    let chat = hub.chat(&focus, Turn::Idle, model_chats::finished(change));
    hub.set_agent(&chat, |s| {
        s.selection.agent = AgentKind::Codex;
        s.selection.model = change.codex_model();
    });
    hub.last_turn_took(&chat, 108_000);
    hub
}

#[expect(clippy::unwrap_used, reason = "a broken fixture must stop the capture")]
pub(super) fn planning() -> TestHub {
    let hub = self::hub();
    let chat = hub.last_chat_id().unwrap();
    hub.set_agent(&chat, |s| s.mode = protocol::fixtures::plan_mode());
    hub
}

pub(super) fn working() -> TestHub {
    let (hub, chat) = before_a_reply();
    hub.set_tail(&chat, chats::streaming_tail());
    hub
}

/// The agent works, and has yet to begin its reply.
pub(super) fn before_a_reply() -> (TestHub, ChatId) {
    let (hub, focus) = workspaces();
    let chat = hub.chat(&focus, Turn::Working, chats::streaming());
    hub.working_for(&chat, 12_000);
    (hub, chat)
}

#[expect(clippy::unwrap_used, reason = "a broken fixture must stop the capture")]
pub(super) fn working_with_steps() -> TestHub {
    let hub = working();
    let chat = hub.last_chat_id().unwrap();
    hub.say_todos(&chat, chats::steps_active());
    hub
}

pub(super) fn question_in_chat() -> TestHub {
    let (hub, focus) = workspaces();
    hub.chat(&focus, Turn::Idle, question_chats::in_chat());
    hub
}

pub(super) fn answered_in_chat() -> TestHub {
    let (hub, focus) = workspaces();
    hub.chat(&focus, Turn::Idle, question_chats::answered_in_chat());
    hub
}

pub(super) fn questions_further_up() -> TestHub {
    let (hub, focus) = workspaces();
    hub.chat(&focus, Turn::Working, question_chats::further_up());
    hub
}

pub(super) fn asking() -> TestHub {
    let (hub, focus) = workspaces();
    hub.chat(&focus, Turn::Working, question_chats::question());
    hub
}

pub(super) fn asking_to_run() -> TestHub {
    let (hub, focus) = workspaces();
    hub.chat(&focus, Turn::Working, chats::approval());
    hub
}

pub(super) fn subagents() -> TestHub {
    let (hub, focus) = workspaces();
    hub.chat(&focus, Turn::Idle, subagent_chats::subagents(false));
    hub
}

pub(super) fn proposing() -> TestHub {
    with_proposal(proposal_chats::first(None))
}

pub(super) fn writing() -> TestHub {
    with_proposal(proposal_chats::short_proposal())
}

pub(super) fn replied(note_only: bool) -> TestHub {
    with_proposal(proposal_chats::replied_proposal(note_only))
}

fn with_proposal(revision: protocol::model::ProposalRevision) -> TestHub {
    let (hub, focus) = workspaces();
    let chat = hub.chat(&focus, Turn::Idle, proposal_chats::events());
    let record = hub.chat_row(&chat);
    let revisions = vec![revision];
    let proposal = proposal_chats::proposal(&record, revisions.clone());
    hub.add_proposal_revisions(&proposal, &revisions);
    hub
}

/// Opening the workspace refreshes the pull requests. Keep the checks as the hub last saw them.
fn reading_checks() -> (TestHub, WorkspaceId) {
    let prs = GithubPullRequests::default();
    prs.hold();
    let script = GithubScript {
        users: vec![("gallery", GithubAnswer::user(1, "ada", None))],
        pull_requests: Some(prs),
        ..GithubScript::default()
    };
    let hub = TestHub::builder().github_script(script).build();
    let account = protocol::fixtures::github_account("ada");
    hub.github().add_account_with_token(&account, "gallery");
    hub.observe(observed::username(account.id.clone(), "ada"));
    hub.github().set_default(&account.id);
    workspaces_in(hub)
}

/// Idle once the agent fixed the check the hub told it had failed, as #182's new checks run.
pub(super) fn following() -> TestHub {
    let (hub, focus) = reading_checks();
    let chat = hub.chat(&focus, Turn::Idle, follow_chats::following());
    on_github(&hub, &focus, false);
    let follow = follow_chats::follow(chat.clone(), focus);
    hub.add_wait(&follow);
    hub.observe(observed::wait_read(chat, follow.id, follow_chats::read(5, 2)));
    hub
}

/// #182's required checks passed, which ended the follow, and the agent queued it.
pub(super) fn followed() -> TestHub {
    let (hub, focus) = workspaces();
    hub.chat(&focus, Turn::Idle, follow_chats::followed());
    on_github(&hub, &focus, true);
    hub
}

#[expect(clippy::unwrap_used, reason = "a broken fixture must stop the capture")]
pub(super) fn links() -> TestHub {
    use spec_screens::{proposal_chats as proposals, question_chats};
    let (hub, focus) = workspaces();
    let birch = hub.find_workspace("birch").unwrap();
    let other = hub.chat(&birch, Turn::Working, question_chats::question());
    hub.set_title(&other, Title::tidied("Late arrivals"));
    let record = hub.chat_row(&other);
    for proposal in proposals::linked_proposals(&record) {
        hub.add_proposal(&proposal);
    }
    hub.update_workspace(&birch, |w| w.title = Title::tidied("Timetables"));
    hub.update_workspace(&focus, |w| {
        w.title = Title::tidied("Train delays");
        w.branch = "train-delays".into();
    });
    hub.chat(&focus, Turn::Idle, proposals::linked(&record, hub.project("archive")));
    hub
}

/// A chat another chat's agent directs, with that chat in another workspace, at work.
#[expect(clippy::unwrap_used, reason = "a broken fixture must stop the capture")]
pub(super) fn directed() -> TestHub {
    let (hub, focus) = workspaces();
    let birch = hub.find_workspace("birch").unwrap();
    let directing = hub.chat(&birch, Turn::Working, directed_chats::directing());
    hub.chat(&focus, Turn::Idle, directed_chats::directed(&directing));
    hub
}

/// Links `focus`'s repository to GitHub, where #182 is open, or queued.
#[expect(clippy::unwrap_used, reason = "a broken fixture must stop the capture")]
fn on_github(hub: &TestHub, focus: &WorkspaceId, queued: bool) {
    let project = hub.workspaces().into_iter().find(|workspace| workspace.id == *focus).unwrap().project_id;
    hub.add_reference(follow_chats::on_github(&hub.link_to_github(&project), queued));
}

pub(super) fn several_chats() -> TestHub {
    let (hub, focus) = workspaces();
    let working = hub.chat(&focus, Turn::Working, Vec::new());
    let closed = hub.chat(&focus, Turn::Idle, Vec::new());
    hub.close(&closed, 60);
    let shown = hub.chat(&focus, Turn::Idle, chats::finished());
    hub.last_turn_took(&shown, 108_000);
    for (chat, title) in [
        (&shown, "Where would the sidebar's PR state come from?"),
        (&working, "Which colours does GitHub use for a PR's state?"),
        (&closed, "Why does the hub warn on every reconnect?"),
    ] {
        hub.set_title(chat, Title::tidied(title));
    }
    hub
}

#[expect(clippy::unwrap_used, reason = "a broken fixture must stop the capture")]
fn open() -> OwnPullRequest {
    let mut pull_request = protocol::fixtures::pull_request(182);
    let about = &mut pull_request.summary.said.about;
    about.url = "https://example.com/pull/182".to_string();
    about.title = "Show PR state in the sidebar".to_string();
    for check in &mut pull_request.checks.as_mut().unwrap().said.checks {
        check.state = CheckState::Passed;
    }
    OwnPullRequest { pull_request, local: Local::default() }
}

#[expect(clippy::unwrap_used, reason = "a broken fixture must stop the capture")]
pub(super) fn several_follows() -> TestHub {
    let (hub, focus) = reading_checks();
    let chat = hub.chat(
        &focus,
        Turn::Idle,
        chats::answered("Keep an eye on the five parser PRs.", "I’ll follow each PR until its required checks pass."),
    );
    let project = hub.workspaces().into_iter().find(|w| w.id == focus).unwrap().project_id;
    let repo = hub.link_to_github(&project);
    for (follow, read, reference) in follow_chats::several(&chat, &focus, &repo, 5, Some(1244)) {
        hub.add_wait(&follow);
        hub.observe(observed::wait_read(chat.clone(), follow.id, read));
        hub.add_reference(reference);
    }
    hub
}

pub(super) fn mcp_workspace() -> TestHub {
    let (hub, focus) = workspaces();
    hub.chat(&focus, Turn::Idle, spec_screens::mcp_output::workspace());
    hub
}

pub(super) fn mcp_stations() -> TestHub {
    let (hub, focus) = workspaces();
    hub.chat(&focus, Turn::Idle, spec_screens::mcp_output::stations());
    hub
}

pub(super) fn repeated_calls() -> TestHub {
    let (hub, focus) = workspaces();
    hub.chat(&focus, Turn::Idle, spec_screens::repeated_calls::workspaces());
    hub
}
