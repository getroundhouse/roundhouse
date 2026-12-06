#![cfg(test)]

use std::sync::Arc;

use client_core::{Connection, RecordsFeed, View};
use protocol::client::proposals::{ProposalAnotherRound, ProposalAnswer};
use protocol::event::{ContentBlock, EventBody, SessionEvent};
use protocol::model::{
    ClientMessageId, OptionPlace, Proposal, ResponseSummary, RevisionNumber, RevisionStanding, SessionId, ToolUseId,
};
use protocol::prompt::PromptFrom;

use crate::support::{Stack, read_all, session_records, wait_for_turn_end, wait_until};

const PROPOSE: &str = r#"mcp:propose {"title":"Search","context":"Find what was said.","questions":[{"header":"Index","question":"Where does it live?","options":[{"label":"The hub's database","description":"FTS5","body":"**In step** after a crash."},{"label":"The logs","description":"Nothing kept"}],"recommended":"A","why":"It's fast."}]}"#;

fn calls(client: &Connection, chat: &SessionId, script: &str, turn: usize) -> Vec<(String, String, bool)> {
    client.session_prompt(chat, script, None).unwrap();
    let events = wait_for_turn_end(client, chat, turn);
    let since = events.iter().rposition(|event| matches!(event.body, EventBody::UserPrompt { .. })).unwrap();
    blocks(&events[since..])
        .filter_map(|block| match block {
            ContentBlock::CallResult { tool_use_id, output, is_error, .. } => {
                Some((tool_use_id.to_string(), client_core::calls::typed::output(output), *is_error))
            }
            _ => None,
        })
        .collect()
}

fn blocks(events: &[SessionEvent]) -> impl Iterator<Item = &ContentBlock> {
    events.iter().flat_map(|event| match &event.body {
        EventBody::AgentUser { blocks, .. } => blocks.as_slice(),
        _ => &[],
    })
}

fn proposals(feed: &RecordsFeed, chat: &SessionId) -> Vec<Arc<Proposal>> {
    feed.snapshot().proposals(chat).to_vec()
}

#[spec_link::spec(
    "proposals.md",
    "a-proposal-has-a-title-its-context-and-one-to-four-questions-each-with-two-to-four-options"
)]
#[spec_link::spec("proposals.md", "the-agent-carries-on-while-you-read-a-proposal")]
#[test]
fn a_proposal_is_kept_for_the_call_that_made_it_shown_to_a_client_following_its_chat_and_read_back() {
    let stack = Stack::start();
    let client = stack.client();
    let (_, chat) = stack.workspace(&client);
    let hub = stack.hub();
    let feed = hub.hub().records().unwrap();
    // The chat open, as a client that shows it has it, which follows its session, and with it the session's records.
    let _open = hub.hub().open_session(&chat, View::Own);
    wait_until("the feed to follow", || feed.connected());

    let proposed = calls(&client, &chat.id, PROPOSE, 1);

    let [(call, text, false)] = proposed.as_slice() else { panic!("one call that worked: {proposed:?}") };
    wait_until("the feed to be told of it", || !proposals(&feed, &chat.id).is_empty());
    let [kept] = proposals(&feed, &chat.id).try_into().unwrap();
    assert!(text.starts_with(&format!("Proposed \"Search\" as {}.", kept.id)), "{text}");
    assert_eq!(kept.current.call.as_ref().map(ToolUseId::as_str), Some(call.as_str()), "drawn as its call's line");
    let question = &kept.current.proposed.questions[0];
    let recommended = question.recommended.as_ref().and_then(|r| question.letter(r.option)).map(|l| l.to_string());
    assert_eq!((question.options.len(), recommended.as_deref()), (2, Some("A")));

    let read = calls(&client, &chat.id, &format!(r#"mcp:get_proposal {{"proposal":"{}"}}"#, kept.id), 2);

    let [(_, text, false)] = read.as_slice() else { panic!("one call that worked: {read:?}") };
    assert!(text.contains("A. The hub's database: FTS5\n**In step** after a crash."), "{text}");
    assert!(text.contains("You recommended A. It's fast."), "{text}");
}

#[spec_link::spec(
    "proposals/in-the-chat.md",
    "until-a-proposal-reaches-the-app-the-call-that-made-it-is-drawn-as-any-other-tool-s-call-is"
)]
#[test]
fn a_proposal_the_hub_refuses_says_why_and_keeps_nothing() {
    let stack = Stack::start();
    let client = stack.client();
    let (_, chat) = stack.workspace(&client);
    let one_option = r#"mcp:propose {"title":"Search","questions":[{"header":"Index","question":"Where?","options":[{"label":"The hub"}]}]}"#;

    let refused = calls(&client, &chat.id, one_option, 1);

    let [(_, text, true)] = refused.as_slice() else { panic!("one call that failed: {refused:?}") };
    assert!(text.starts_with("Roundhouse couldn't make the proposal:"), "{text}");
    assert!(session_records(&client, &chat.id).proposals.is_empty());
}

#[spec_link::spec("proposals.md", "your-answer-reaches-the-agent-as-a-prompt-from-the-hub-which-says-what-you-chose")]
#[spec_link::spec("proposals.md", "your-answer-goes-to-the-agent-at-once-even-while-it-s-working")]
#[spec_link::spec(
    "proposals/answering.md",
    "if-the-hub-couldn-t-take-your-answer-the-bar-says-why-and-send-sends-the-same-answer-again"
)]
#[test]
fn an_answer_tells_the_agent_what_was_chosen_once_and_the_agent_reads_the_note() {
    let stack = Stack::start();
    let client = stack.client();
    let (_, chat) = stack.workspace(&client);
    calls(&client, &chat.id, PROPOSE, 1);
    let [proposal] = session_records(&client, &chat.id).proposals.try_into().unwrap();
    let answer = |chosen, note: &str, request: &str| {
        client.proposal_answer(ProposalAnswer {
            id: proposal.id.clone(),
            revision: proposal.current.number,
            chosen: vec![OptionPlace(chosen)],
            note: note.into(),
            client_request_id: request.into(),
        })
    };

    let answered = answer(1, "Keep it small.", "r1").unwrap();
    wait_for_turn_end(&client, &chat.id, 2);
    let again = answer(1, "Keep it small.", "r1").unwrap();
    let events = read_all(&client, &chat.id);

    assert_eq!(again, answered, "the same request reads it back");
    let told: Vec<(Option<&str>, &PromptFrom, &str)> = events
        .iter()
        .filter_map(|event| match &event.body {
            EventBody::UserPrompt { client_msg_id, prompt, from } if prompt.text.starts_with("I chose") => {
                Some((client_msg_id.as_ref().map(ClientMessageId::as_str), from, prompt.text.as_str()))
            }
            _ => None,
        })
        .collect();
    let expected = format!(
        "I chose B, The logs, in your proposal \"Search\" ({}). I wrote a note with it, which get_proposal reads.",
        proposal.id
    );
    let [(message, from, said)] = told.as_slice() else { panic!("the agent is told once: {told:?}") };
    let for_it = PromptFrom::ProposalResponse { proposal: proposal.id.clone(), revision: RevisionNumber::FIRST };
    assert_eq!(*from, &for_it, "by the hub, for the proposal's revision");
    assert_eq!(*said, expected);
    assert!(message.is_some_and(|message| message != "r1"), "an ID the hub made, not the request's: {message:?}");
    let otherwise = answer(0, "", "r2").unwrap_err();
    assert!(otherwise.to_string().contains("answered already"), "{otherwise}");

    let read = calls(&client, &chat.id, &format!(r#"mcp:get_proposal {{"proposal":"{}"}}"#, proposal.id), 3);

    let [(_, text, false)] = read.as_slice() else { panic!("one call that worked: {read:?}") };
    assert!(text.ends_with("The person chose B, The logs, and wrote:\nKeep it small."), "{text}");
}

#[spec_link::spec(
    "proposals/answering.md",
    "another-round-asks-the-agent-to-write-the-proposal-again-without-choosing"
)]
#[spec_link::spec(
    "proposals/revising-and-withdrawing.md",
    "the-agent-revises-a-proposal-rather-than-proposing-it-again-whether-or-not-you-ve-answered-it"
)]
#[test]
fn another_round_tells_the_agent_which_reads_the_note_and_revises() {
    let stack = Stack::start();
    let client = stack.client();
    let (_, chat) = stack.workspace(&client);
    calls(&client, &chat.id, PROPOSE, 1);
    let [proposal] = session_records(&client, &chat.id).proposals.try_into().unwrap();
    let round = ProposalAnotherRound {
        id: proposal.id.clone(),
        revision: proposal.current.number,
        note: "Could the logs keep their own index?".into(),
        client_request_id: "r1".into(),
    };

    client.proposal_another_round(round).unwrap();
    wait_for_turn_end(&client, &chat.id, 2);
    let events = read_all(&client, &chat.id);
    let read = calls(&client, &chat.id, &format!(r#"mcp:get_proposal {{"proposal":"{}"}}"#, proposal.id), 3);
    let revise = PROPOSE.replace(
        "mcp:propose {",
        &format!(r#"mcp:revise_proposal {{"proposal":"{}","changed":"Gave the logs an index.","#, proposal.id),
    );
    let revised = calls(&client, &chat.id, &revise, 4);

    let told = events.iter().find_map(|event| match &event.body {
        EventBody::UserPrompt { prompt, from: PromptFrom::ProposalResponse { .. }, .. } => Some(prompt.text.as_str()),
        _ => None,
    });
    assert!(told.is_some_and(|told| told.starts_with("I'd like another round of your proposal")), "{told:?}");
    let [(_, text, false)] = read.as_slice() else { panic!("one call that worked: {read:?}") };
    assert!(text.ends_with("and wrote what to change:\nCould the logs keep their own index?"), "{text}");
    let [(_, _, false)] = revised.as_slice() else { panic!("one call that worked: {revised:?}") };
    let [newest] = session_records(&client, &chat.id).proposals.try_into().unwrap();
    assert_eq!((newest.current.number, newest.current.standing()), (RevisionNumber(2), RevisionStanding::Waiting));
    assert!(matches!(newest.revisions[0].response, Some(ResponseSummary::AnotherRound { .. })), "{newest:?}");
}
