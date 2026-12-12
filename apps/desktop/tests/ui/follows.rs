#![cfg(test)]

use std::sync::Arc;

use gpui_kit::{SharedString, TestAppContext};
use parking_lot::Mutex;
use protocol::model::{PullRequestNumber, PullRequestSelection, SessionStatus};
use protocol::worker::{PullRequestWaitUntil, StartFollow};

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
        client.records().unwrap().repos.iter().any(|repo| repo.origin.url().is_some())
    });

    ui.paste_text("Follow #7 until its required checks pass");
    ui.press("enter");
    let following = || client.session_get(&chat).unwrap().follows.into_iter().next();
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
    assert!(told.contains(&format!("roundhouse://follow/{}", follow.id)), "names the follow: {told}");
    let news = format!("follow-news/prompt/follow:{}:1", follow.id);
    ui.wait("the news's line to say so", |ui| ui.shows_label(&news, "Stopped following #7 \u{b7}\u{a0}by you"));
    ui.wait("the agent's reply", |ui| ui.assistant_text().contains("I've stopped following #7"));
}
