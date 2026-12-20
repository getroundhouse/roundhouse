#![cfg(test)]

use std::sync::Arc;

use gpui_kit::{SharedString, TestAppContext, px, size};
use look::Region;
use parking_lot::Mutex;
use protocol::model::{
    ChecksRollup, Level, PullRequestNumber, PullRequestSelection, Reference, ReferenceLabel, SessionStatus,
};
use protocol::worker::{PullRequestWaitUntil, StartFollow};
use spec_screens::{chats, follow_chats};
use test_hub::TestHub;

use crate::support::{Ui, open_on_the_chat};
use crate::waits::hub_reading_github;

/// The agent follows #7 until its required checks pass, then hears whatever the hub tells it next, which it keeps.
fn script_follow_then_hear(hub: &test_hub::TestHub) -> Arc<Mutex<Option<String>>> {
    hub.queue_turn(|mut turn| async move {
        let seven = PullRequestSelection::from(PullRequestNumber::try_from(7).unwrap());
        let asked = StartFollow {
            pull_requests: seven,
            until: PullRequestWaitUntil::RequiredChecks,
            timeout_seconds: None,
            call: None,
            key: "follow-7".into(),
        };
        turn.ask_hub(asked).await.unwrap();
        turn.say("I'm following #7 until its required checks pass.");
    });
    let heard = Arc::new(Mutex::new(None));
    let hearing = Arc::clone(&heard);
    hub.queue_turn(move |mut turn| {
        let hearing = Arc::clone(&hearing);
        async move {
            *hearing.lock() = Some(turn.text().to_string());
            turn.say("I've stopped following #7, and left it as it is.");
        }
    });
    heard
}

#[gpui_kit::test]
fn the_persons_stop_ends_a_follow_and_the_agent_hears_of_it_as_its_news_line_says(cx: &mut TestAppContext) {
    let (hub, _, chat) = hub_reading_github();
    let heard = script_follow_then_hear(&hub);
    let client = hub.connect("test").unwrap();
    let mut ui: Ui<'_> = open_on_the_chat(cx, &hub, &chat);
    ui.wait("the repository's address", |_| {
        client.records().unwrap().projects.iter().any(|project| project.origin.url().is_some())
    });

    ui.paste_text("Follow #7 until its required checks pass");
    ui.press("enter");
    let following = || test_hub::listed_session(&client, &chat).follows.into_iter().next();
    ui.wait("the follow to start", |_| following().is_some());
    let follow = following().unwrap();
    ui.wait("the turn to end with the follow still open", |ui| {
        ui.session_status() == Some(SessionStatus::Idle) && ui.turn_drawn_to_its_end()
    });
    let text = format!("follow-text/{}", follow.id);
    ui.wait("the line to say where #7 stands", |ui| ui.shows_label(&text, "Following #7, 1 required check running"));

    let stop = SharedString::from(format!("follow-stop/{}", follow.id));
    ui.click(stop.clone());

    // The hub's record first, then the line, so a follow that never ends says which didn't follow.
    ui.wait("the hub to end the follow", |_| following().is_none());
    ui.wait("the line to go with the hub's follow", |ui| !ui.has(stop.clone()));
    ui.wait("the agent to hear", |_| heard.lock().is_some());
    let told = heard.lock().clone().unwrap();
    let news: serde_json::Value = serde_json::from_str(&told).unwrap();
    assert_eq!(news["follow_id"], follow.id.as_str());
    assert_eq!(news["happened"], "stopped_by_person");
    assert!(news.get("follow").is_none());
    let news = format!("follow-news/prompt/follow:{}:1", follow.id);
    ui.wait("the news's line to say so", |ui| ui.shows_label(&news, "Stopped following #7 \u{b7}\u{a0}by you"));
    ui.wait("the agent's reply", |ui| ui.assistant_text().contains("I've stopped following #7"));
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
    let chat = hub.chat(&workspace, SessionStatus::Idle, follow_chats::following());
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

/// The chip a follow's news has in the chat's queue is the one a reply draws too: resting on it shows its card, and a
/// click opens it. The row still shows its buttons under the pointer, and nothing in it moves as #182 is read. The hub
/// reads #182 while the queue shows it, and not while another chat or Home is in front. Nothing else in the chat names
/// #182.
#[gpui_kit::test]
fn a_pull_request_chip_in_the_queue_shows_its_card_and_opens_it_and_its_row_its_buttons(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    let repository = hub.link_to_github(&project);
    let chat = hub.chat(&workspace, SessionStatus::Idle, chats::stopped());
    let other = hub.chat(&workspace, SessionStatus::Idle, chats::stopped());
    let queued = follow_chats::queued(1);
    hub.update_session(&chat, |session| {
        session.queued = vec![queued.clone()];
        session.queue_held = true;
    });
    let following = hub.following();
    let shows_it =
        move || following.any(|level| matches!(level, Level::Reference { reference } if reference.number.get() == 182));
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    let url = format!("https://github.com/{repository}/pull/{}", follow_chats::PULL_REQUEST);
    let named = |name: &str| SharedString::from(format!("{name}{}", queued.client_msg_id));
    let (row, chip) = (named("queued-"), named("reference/#182/queued/"));
    let (remove, send) = (named("remove-queued-"), named("send-queued-"));
    ui.wait("the news in the queue", |ui| ui.visible(row.clone()));
    let unread = ui.bounds(row.clone());

    hub.add_reference(follow_chats::on_github(&repository, false));
    ui.wait("its chip, once the hub has said what #182 is", |ui| ui.has(chip.clone()));
    assert_eq!(ui.bounds(row.clone()), unread, "nothing in the row moves as it's read");
    assert!(!ui.visible(send.clone()), "its buttons only with the pointer over it");

    ui.hover(chip.clone());
    ui.wait_out_a_tooltip();
    assert!(ui.visible(Region::ReferenceCard.id()), "resting on it shows its card");
    assert!(ui.visible(remove) && ui.visible(send), "and its row's buttons");

    ui.click(chip);
    assert_eq!(ui.cx.opened_url(), Some(url), "a click opens it");
    assert!(shows_it(), "the hub reads it while it's shown");

    ui.activate_chat(&other);
    ui.wait("#182 to be read no more, with another chat's queue in front", |_| !shows_it());
    ui.activate_chat(&chat);
    ui.wait("#182 to be read again", |_| shows_it());
    ui.click("home");
    ui.wait("#182 to be read no more, with Home in front", |_| !shows_it());
}

#[gpui_kit::test]
fn a_group_chip_opens_the_pr_and_the_count_opens_the_follows_to_stop_one(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    let repo = hub.link_to_github(&project);
    // The two tasks and three follows fit separately, but together they cross the shared limit.
    let chat = hub.chat(&workspace, SessionStatus::Background, chats::background());
    // Keep the news of Stop in the queue. A new agent turn would replace the two tasks we seeded.
    hub.update_session(&chat, |session| session.queue_held = true);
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
        ui.has("queued-follow:follow-1241:1")
            && !ui.has(header)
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
    let chat = hub.chat(&target, SessionStatus::Idle, Vec::new());
    ui.click(preview);
    ui.wait("the new workspace", |ui| ui.transcript().is_some() && ui.active_chat() == chat);
}
