#![cfg(test)]

use client_core::fake_hub::BUILD;
use client_core::fake_hub::events::{next_seq, replied, taken, text, user_prompt};
use gpui_kit::TestAppContext;
use protocol::event::EventBody;
use protocol::model::{Seq, SessionStatus};

use crate::support::{one_chat, open_on_the_chat};

fn started(pid: u32, build: &str, previous_build: Option<&str>) -> EventBody {
    let (build, previous_build) = (Some(build.to_string()), previous_build.map(str::to_string));
    EventBody::AgentStarted { pid, resumed: pid > 1, build, previous_build, capabilities: None }
}

/// As the hub records it: the second prompt, then its agent starting on the new version, then the agent taking it.
#[spec_link::spec("updates/new-version.md", "a-chat-says-where-its-agent-moved-to-a-new-version-with-a-rule-across-it")]
#[gpui_kit::test]
fn the_rule_saying_the_agent_moved_is_above_the_prompt_that_started_it(cx: &mut TestAppContext) {
    let mut events = vec![
        user_prompt("Before the update"),
        started(1, "0.9.0", None),
        taken(Seq::new(1)),
        text("msg-1", "Done."),
        replied("Done.", 1, 0.01),
    ];
    let asked = next_seq(&events);
    events.extend([user_prompt("After the update"), started(2, BUILD, Some("0.9.0")), taken(asked)]);
    let (world, chat) = one_chat(SessionStatus::Idle, events);
    let (_fake, mut ui) = open_on_the_chat(cx, world, &chat);

    let said = format!("Roundhouse chat worker updated from 0.9.0 to {BUILD}");
    ui.wait("the rule", |ui| !ui.labelled(&said).is_empty());

    let [rule] = &ui.shown("updated/")[..] else { panic!("one rule, for the one start on another version") };
    let [before, after] = &ui.shown("bubble/")[..] else { panic!("two prompts") };
    let rule = ui.bounds(rule.clone());
    assert!(ui.bounds(before.clone()).bottom() <= rule.top(), "under the prompt before");
    assert!(rule.bottom() <= ui.bounds(after.clone()).top(), "above the prompt that started the agent");
}
