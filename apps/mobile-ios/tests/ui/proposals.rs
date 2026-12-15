#![cfg(test)]

use gpui_kit::TestAppContext;
use protocol::model::{OptionPlace, ProposalPart, Response, SessionStatus};
use spec_screens::proposal_chats;
use test_hub::TestHub;

use crate::support::{Phone, a_workspace};

#[gpui_kit::test]
fn a_proposal_chip_in_a_reply_opens_the_other_chats_proposal(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let workspace = a_workspace(&hub);
    let other = hub.chat(&workspace.id, SessionStatus::Idle, proposal_chats::events());
    let proposal = proposal_chats::proposal(&hub.session(&other).unwrap(), vec![proposal_chats::first(None)]);
    hub.add_proposal(&proposal);
    hub.advance_clock(1_000);
    let link = protocol::link::Link::Proposal(proposal.id);
    hub.chat(
        &workspace.id,
        SessionStatus::Idle,
        vec![
            test_hub::events::user_prompt("What’s next?"),
            test_hub::events::text("reply", &format!("See [the decision]({link}).")),
        ],
    );
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&workspace);
    phone.tap_starting("chip/roundhouse://proposal/");
    phone.wait("the proposal over its chat", |phone| {
        phone.chat_shown().as_ref() == Some(&other) && phone.has("send-proposal-answer")
    });
    phone.tap("back");
    phone.wait("the proposal’s chat", |phone| phone.chat_shown().as_ref() == Some(&other) && phone.has("composer"));
}

#[gpui_kit::test]
fn a_written_proposal_answer_on_the_phone_leaves_the_other_question_undecided(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let workspace = a_workspace(&hub);
    let chat = hub.chat(&workspace.id, SessionStatus::Idle, proposal_chats::events());
    let session = hub.session(&chat).unwrap();
    let proposal = proposal_chats::proposal(&session, vec![proposal_chats::short_proposal()]);
    hub.add_proposal(&proposal);
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&workspace);
    phone.tap_starting("open-proposal/");
    phone.wait("the proposal", |phone| phone.has("proposal-written-0"));
    phone.type_into("proposal-written-0", "Ask dispatch.");
    hub.set_diff(
        &workspace.id,
        protocol::model::GitDiff {
            base_commit: "a7d378cf7011e611b1c610006e4b09a883d20c12".into(),
            patch: "diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1 +1 @@\n-a\n+b\n".into(),
            truncated: false,
        },
    );
    phone.tap("back");
    phone.wait("the changes row", |phone| phone.has("changes"));
    phone.tap("changes");
    phone.wait("the diff", |phone| phone.has("diff-lines"));
    phone.tap("diff-chat");
    phone.tap_starting("open-proposal/");
    phone.wait("the proposal again", |phone| phone.has("proposal-written-0"));
    phone.tap("send-proposal-answer");
    phone.wait("the reply", |phone| !phone.has("send-proposal-answer"));
    let response = hub.proposal(&proposal.id).unwrap().current.response;
    let Some(Response::Replied(reply)) = response else { panic!("{response:?}") };
    assert_eq!(reply.answers, [ProposalPart::Written { text: "Ask dispatch.".into() }, ProposalPart::Undecided]);
    assert!(reply.note.is_empty());
}

#[gpui_kit::test]
fn answers_a_proposal_over_the_chat_keeping_what_was_chosen_while_back_in_the_chat(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let workspace = a_workspace(&hub);
    let chat = hub.chat(&workspace.id, SessionStatus::Idle, proposal_chats::events());
    // Short enough that its options are all on the screen.
    let mut revision = proposal_chats::first(None);
    let proposed = &mut revision.proposed;
    proposed.context = "Trains wait a minute.".into();
    proposed.questions[0].details.clear();
    proposed.questions[0].options.truncate(2);
    hub.add_proposal(&proposal_chats::proposal(&hub.session(&chat).unwrap(), vec![revision]));
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&workspace);
    phone.tap_starting("open-proposal/");
    phone.wait("the proposal", |phone| phone.has("send-proposal-answer") && !phone.has("composer"));
    phone.tap("choose-0-1");

    phone.tap("back");
    phone.wait("the chat again", |phone| phone.has("composer"));
    phone.tap_starting("open-proposal/");
    phone.wait("the proposal again", |phone| phone.has("send-proposal-answer"));
    // Send does nothing until something's chosen, so the answer going is what was chosen being kept.
    phone.tap("send-proposal-answer");
    phone.wait("the answer, after which only what was chosen says so", |phone| !phone.has("choose-0-0"));
    let answered = hub.proposal(&proposal_chats::ID.into()).and_then(|p| p.current.choice().cloned());
    assert_eq!(answered.map(|answer| answer.chosen), Some(vec![OptionPlace(1)]), "as the hub has it");
}

#[gpui_kit::test]
fn a_proposal_reply_on_the_phone_opens_the_proposal_in_its_chat(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let workspace = a_workspace(&hub);
    let (_, asked) = test_hub::answers::answering(&hub, &workspace.id);
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&workspace);
    phone.tap_starting("open-answered-proposal/");
    phone.wait("the proposal that received this reply", |phone| {
        phone.chat_shown().as_ref() == Some(&asked) && phone.has("proposal-answer")
    });
}
