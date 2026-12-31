#![cfg(test)]

use gpui_kit::{SharedString, TestAppContext, px, size};
use hub::GithubPullRequestState::{Open, Queued};
use look::Region;
use protocol::client::chat_controls::ChatStatus;
use protocol::model::{
    AddressForm, ChatId, ChecksRollup, GithubRepositoryId, GithubToken, Linking, Observation, Observed, Reference,
    ReferenceLabel, RepoLink, RepoOrigin, RepoUrl, Rev,
};
use serde_json::json;
use spec_screens::{chats, follow_chats};
use test_hub::{GithubAnswer, GithubPullRequests, GithubScript, TestHub, Turn};

use crate::support::{Ui, open_on_the_chat};

const TOKEN: &str = "gho_made_up_for_ada";

fn hub_reading_github() -> (TestHub, GithubPullRequests, ChatId) {
    let pull_requests = GithubPullRequests::default();
    pull_requests.set(7, Open);
    let script = GithubScript {
        users: vec![(TOKEN, GithubAnswer::user(1, "ada", None))],
        pull_requests: Some(pull_requests.clone()),
        ..GithubScript::default()
    };
    let hub = TestHub::builder().scripted_agent().github_script(script).build();
    hub.gh().logged_in("ada", TOKEN);
    hub.connect("setup").unwrap().github_account_connect(GithubToken::new(TOKEN), None).unwrap();
    let project = hub.project("signals");
    let url = RepoUrl::try_from("https://github.com/example/project.git".to_string()).unwrap();
    let repository = url.on_github().unwrap();
    let id = GithubRepositoryId::from(format!("R_{repository}"));
    let link = RepoLink::Github { id: id.clone(), by: AddressForm::of(&url) };
    hub.update_project(&project, |r| {
        r.origin = RepoOrigin::Linked { path: "/src/signals".into(), url: url.clone() };
        r.link = Linking::Linked { link: link.clone() };
    });
    let said = protocol::fixtures::github_repository_said(repository.as_str());
    hub.observe(Observation::GithubRepository { id, said: Observed::Current { value: said }, rev: Rev::default() });
    let workspace = hub.workspace(&project, "ledger");
    let chat = hub.chat(&workspace, Turn::Idle, Vec::new());
    (hub, pull_requests, chat)
}

/// The agent follows #7 until it merges, then reads it again.
fn script_follow_then_read(hub: &TestHub) {
    hub.queue_turn(|mut turn| async move {
        let asked = json!({ "pull_requests": [7], "until": "merged" });
        turn.call_tool("follow_pull_requests", asked).await.unwrap();
        turn.say("I'm following #7 until it merges.");
    });
    hub.queue_turn(|mut turn| async move {
        turn.call_tool("get_pull_requests", json!({ "pull_requests": [7] })).await.unwrap();
        turn.say("#7 is in the queue.");
    });
}

#[gpui_kit::test]
fn a_follows_line_says_where_its_pull_request_stands_until_the_person_stops_it(cx: &mut TestAppContext) {
    let (hub, pull_requests, chat) = hub_reading_github();
    script_follow_then_read(&hub);
    let client = hub.connect("test").unwrap();
    let mut ui: Ui<'_> = open_on_the_chat(cx, &hub, &chat);
    ui.wait("the repository's address", |_| {
        client.records().unwrap().projects.iter().any(|project| project.origin.url().is_some())
    });

    ui.paste_text("Follow #7 until it merges");
    ui.press("enter");
    let following = || test_hub::background(&client, &chat).follows.into_iter().next();
    ui.wait("the follow to start", |_| following().is_some());
    let follow = following().unwrap();
    ui.wait("the turn to end with the follow still open", |ui| {
        ui.chat_status() == Some(ChatStatus::Idle) && ui.turn_drawn_to_its_end()
    });
    let text = format!("follow-text/{}", follow.id);
    ui.wait("the line to say where #7 stands", |ui| ui.shows_label(&text, "Following #7, 1 check running"));
    ui.wait("Send alone in the composer", |ui| ui.has("send") && !ui.has("stop"));
    ui.press("secondary-.");

    pull_requests.set(7, Queued);
    ui.paste_text("Read #7 again");
    ui.press("enter");
    ui.wait("the line to follow", |ui| ui.shows_label(&text, "Following #7, Running checks in the queue"));
    // The end of that turn is drawn above the line and moves it down, so Stop is pressed once it's drawn.
    ui.wait("the read's turn to end", |ui| {
        ui.assistant_text().contains("#7 is in the queue.")
            && ui.chat_status() == Some(ChatStatus::Idle)
            && ui.turn_drawn_to_its_end()
    });

    let stop = SharedString::from(format!("follow-stop/{}", follow.id));
    ui.click(stop.clone());

    // The hub's record first, then the line, so a follow that never ends says which didn't follow.
    ui.wait("the hub to end the follow", |_| following().is_none());
    ui.wait("the line to go with the hub's follow", |ui| !ui.has(stop.clone()));
}

/// A pull request chip on a line is the one a reply draws: once the hub has said what it is, resting on it shows its
/// card alone, and a click opens it. Until then it's the plain chip, so nothing on the line moves as it's read. The
/// follow's line and its news each draw one.
#[gpui_kit::test]
fn a_pull_request_chip_on_a_follows_line_or_its_news_shows_its_card_and_opens_it(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    let repository = hub.link_to_github(&project);
    let chat = hub.chat(&workspace, Turn::Idle, follow_chats::following());
    hub.add_wait(&follow_chats::follow(chat.clone(), workspace));
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.cx.simulate_window_resize(ui.handle, size(px(1200.0), px(640.0)));
    let url = format!("https://github.com/{repository}/pull/{}", follow_chats::PULL_REQUEST);
    let id = follow_chats::ID;
    let line = SharedString::from(format!("reference/#182/follow/{id}"));
    let news = SharedString::from(format!("reference/#182/prompt/follow:{id}:1"));
    let words = SharedString::from(format!("follow-text/{id}"));
    // With no GitHub account, the first refresh changes the progress independently of the chip.
    let progress = "Following #182, couldn't refresh GitHub";
    ui.wait("the follow's first refresh", |ui| ui.shows_label(&words, progress));
    assert!(!ui.has(line.clone()), "the chip is still plain");
    let unread = ui.bounds(words.clone());

    // A card with a long title, checks, a label and a description only fits above the follow.
    let Reference::PullRequest(mut pull) = follow_chats::on_github(&repository, false) else { unreachable!() };
    pull.summary.said.rollup = Some(ChecksRollup::Running);
    let about = &mut pull.summary.said.about;
    about.title = "Show the latest checks for each workspace’s pull request in the sidebar".into();
    about.labels.push(ReferenceLabel { name: "sidebar".into(), color: "0e8a16".into() });
    about.body = "Each row shows how many checks passed, how many failed and how many are still running. \
                  Open the pull request to see which checks failed."
        .into();
    hub.add_reference(Reference::PullRequest(pull));
    ui.wait("the line's chip, once the hub has said what #182 is", |ui| ui.has(line.clone()));
    assert!(ui.shows_label(&words, progress));
    assert_eq!(ui.bounds(words.clone()), unread, "nothing on the line moves as it's read");

    for chip in [line.clone(), news] {
        ui.wait("the chip", |ui| ui.has(chip.clone()));
        ui.hover(chip.clone());
        ui.wait_out_a_tooltip();
        assert!(ui.visible(Region::ReferenceCard.id()), "{chip}: resting on it shows its card");
        assert!(!ui.has("tooltip-words"), "{chip}: and nothing else over it");
        if chip == line {
            let card = ui.bounds(Region::ReferenceCard.id());
            let trigger = ui.bounds(chip.clone());
            assert!(card.bottom() < trigger.top(), "{card:?} should open above {trigger:?}");
        }

        ui.click(chip.clone());
        assert_eq!(ui.cx.opened_url(), Some(url.clone()), "{chip}: a click opens it");

        // Forgets what was opened, so the next chip's click is seen to open it, and moves off the card, so the next
        // chip's is the only one.
        ui.cx.update(|cx| cx.open_url(""));
        ui.hover("send");
        ui.wait_out_a_tooltip();
        ui.wait("the card to go", |ui| !ui.has(Region::ReferenceCard.id()));
    }
}

#[gpui_kit::test]
fn a_group_chip_opens_the_pr_and_the_count_opens_the_follows_to_stop_one(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    let repo = hub.link_to_github(&project);
    // The two tasks and three follows fit separately, but together they cross the shared limit.
    // Keep the turn open so the news about Stop waits until this manually driven worker is ready for it.
    let chat = hub.chat(&workspace, Turn::Working, chats::started_in_background());
    for (follow, read, reference) in follow_chats::several(&chat, &workspace, &repo, 3, None) {
        hub.add_wait(&follow);
        hub.observe(protocol::fixtures::observed::wait_read(chat.clone(), follow.id, read));
        hub.add_reference(reference);
    }
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    let header = "several/tasks/follows";
    let chip = "reference/#1241/follow/follow-1241";
    let stop = "follow-stop/follow-1241";
    ui.wait("the grouped follows", |ui| ui.has(header) && ui.has(chip));
    ui.click(chip);
    assert_eq!(ui.cx.opened_url(), Some(format!("https://github.com/{repo}/pull/1241")));
    assert!(!ui.has(stop));
    ui.click(header);
    ui.wait("the individual follows", |ui| ui.has(stop));
    ui.click(header);
    ui.wait("the preview again", |ui| ui.has(chip) && !ui.has(stop));
    ui.click(header);
    ui.wait("the Stop button", |ui| ui.has(stop));
    ui.click(stop);
    ui.wait("the two tasks and two remaining follows each have a line", |ui| {
        !ui.has(header)
            && !ui.has(stop)
            && ui.has("background-b1")
            && ui.has("background-b2")
            && ui.has("follow-stop/follow-1242")
            && ui.has("follow-stop/follow-1243")
    });
}

#[gpui_kit::test]
fn a_group_can_show_a_workspace_start_beside_pull_requests(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let source = hub.workspace(&project, "ledger");
    let repo = hub.link_to_github(&project);
    let (caller, target) = test_hub::starts::starting(&hub, &source);
    hub.update_workspace(&target, |record| record.title = None);
    for (follow, read, reference) in follow_chats::several(&caller, &source, &repo, 4, None) {
        hub.add_wait(&follow);
        hub.observe(protocol::fixtures::observed::wait_read(caller.clone(), follow.id, read));
        hub.add_reference(reference);
    }
    let mut ui = open_on_the_chat(cx, &hub, &caller);
    let header = "several/tasks/follows";
    let preview = "follow-preview/parser";
    ui.wait("the workspace among the grouped follows", |ui| ui.has(header) && ui.has(preview));
    ui.click(header);
    ui.wait("Stop for both kinds of follow", |ui| ui.has("follow-stop/parser") && ui.has("follow-stop/follow-1241"));
    ui.click(header);
    ui.wait("the workspace chip again", |ui| ui.has(preview));
    let chat = hub.chat(&target, Turn::Idle, Vec::new());
    ui.click(preview);
    ui.wait("the new workspace", |ui| ui.transcript().is_some() && ui.active_chat() == chat);
}

#[gpui_kit::test]
fn brief_commands_never_group_three_follows_and_a_build_appears_after_a_second_and_a_half(cx: &mut TestAppContext) {
    use std::time::Duration;

    use protocol::event::{AgentTask, InferredCommand};
    use test_hub::events::undescribed;

    let hub = TestHub::new();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    let repo = hub.link_to_github(&project);
    let chat = hub.chat(&workspace, Turn::Working, Vec::new());
    for (follow, _, _) in follow_chats::several(&chat, &workspace, &repo, 3, None) {
        hub.add_wait(&follow);
    }
    let command = |id, text, elapsed_ms| AgentTask {
        inferred_command: Some(InferredCommand { elapsed_ms }),
        ..undescribed(id, text)
    };
    let build = command("build", "cargo build", 500);
    hub.set_tasks(&chat, vec![build, command("read", "cat README.md", 0), command("list", "ls", 0)]);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    let stop = "follow-stop/follow-1241";
    let line = "background-task-build";
    ui.wait("the three separate follows", |ui| ui.has(stop));

    ui.cx.executor().advance_clock(Duration::from_millis(999));
    ui.frame();
    assert!(ui.has(stop) && !ui.has(line));
    ui.cx.executor().advance_clock(Duration::from_millis(1));
    ui.frame();
    assert!(ui.has(stop) && ui.has(line));

    hub.set_tasks(&chat, Vec::new());
    ui.wait("the build to finish", |ui| !ui.has(line));
    ui.cx.executor().advance_clock(Duration::from_millis(500));
    ui.frame();
    assert!(ui.has(stop) && !ui.has("several/tasks/follows"));
    assert!(!ui.has("background-task-read") && !ui.has("background-task-list"));
}
