#![cfg(test)]

use std::sync::Arc;

use client_core::{Connection, RecordsFeed, View};
use protocol::client::proposals::{ProposalAnotherRound, ProposalAnswer};
use protocol::event::{ChatEvent, ContentBlock, EventBody};
use protocol::model::{
    ChatId, ClientMessageId, OptionPlace, Proposal, ResponseSummary, RevisionNumber, RevisionStanding, ToolUseId,
};
use protocol::prompt::PromptFrom;

use crate::support::{TestDaemon, related_records, wait_until};

pub(super) const PROPOSE: &str = r#"mcp:propose {"title":"Search","context":"Find what was said.","questions":[{"header":"Index","question":"Where does it live?","options":[{"label":"The hub's database","description":"FTS5","body":"**In step** after a crash."},{"label":"The logs","description":"Nothing kept"}],"recommended":"A","why":"It's fast."}]}"#;

fn record(text: &str) -> serde_json::Value {
    serde_json::from_str(text).unwrap_or_else(|e| panic!("{e} in {text}"))
}

fn calls(
    daemon: &TestDaemon,
    client: &Connection,
    chat: &ChatId,
    script: &str,
    turn: usize,
) -> Vec<(String, String, bool)> {
    client.chat_prompt(chat, script, None).unwrap();
    let events = daemon.wait_for_turn_end(client, chat, turn);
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

fn blocks(events: &[ChatEvent]) -> impl Iterator<Item = &ContentBlock> {
    events.iter().flat_map(|event| match &event.body {
        EventBody::AgentUser { blocks, .. } => blocks.as_slice(),
        _ => &[],
    })
}

fn proposals(feed: &RecordsFeed, chat: &ChatId) -> Vec<Arc<Proposal>> {
    feed.snapshot().proposals(chat).to_vec()
}

#[test]
fn a_proposal_is_kept_for_the_call_that_made_it_shown_to_a_client_following_its_chat_and_read_back() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, chat) = daemon.workspace(&client);
    let hub = daemon.hub();
    let feed = hub.hub().records().unwrap();
    // The chat open, as a client that shows it has it, which follows its chat, and with it the chat's records.
    let _open = hub.hub().open_transcript(&chat.id, View::Own);
    wait_until("the feed to follow", || feed.connected());

    let proposed = calls(&daemon, &client, &chat.id, PROPOSE, 1);

    let [(call, text, false)] = proposed.as_slice() else { panic!("one call that worked: {proposed:?}") };
    wait_until("the feed to be told of it", || !proposals(&feed, &chat.id).is_empty());
    let [kept] = proposals(&feed, &chat.id).try_into().unwrap();
    assert_eq!(record(text)["proposal"], format!("roundhouse://proposal/{}", kept.id));

    assert_eq!(kept.current.call.as_ref().map(ToolUseId::as_str), Some(call.as_str()), "drawn as its call's line");
    let question = &kept.current.proposed.questions[0];
    let recommended = question.recommended.as_ref().and_then(|r| question.letter(r.option)).map(|l| l.to_string());
    assert_eq!((question.options.len(), recommended.as_deref()), (2, Some("A")));

    let read = calls(
        &daemon,
        &client,
        &chat.id,
        &format!(r#"mcp:get_proposal {{"proposal":"roundhouse://proposal/{}"}}"#, kept.id),
        2,
    );

    let [(_, text, false)] = read.as_slice() else { panic!("one call that worked: {read:?}") };
    let q = &record(text)["questions"][0];
    assert_eq!(q["options"][0]["body"], "**In step** after a crash.");
    assert_eq!(q["recommended"], "A");
    assert_eq!(q["why"], "It's fast.");
}

#[test]
fn a_proposal_the_hub_refuses_says_why_and_keeps_nothing() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, chat) = daemon.workspace(&client);
    let one_option = r#"mcp:propose {"title":"Search","questions":[{"header":"Index","question":"Where?","options":[{"label":"The hub"}]}]}"#;

    let refused = calls(&daemon, &client, &chat.id, one_option, 1);

    let [(_, text, true)] = refused.as_slice() else { panic!("one call that failed: {refused:?}") };
    assert_eq!(record(text)["code"], "refused");

    assert!(related_records(&client, &chat.id).proposals.is_empty());
}

#[test]
fn an_answer_tells_the_agent_what_was_chosen_once_and_the_agent_reads_the_note() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, chat) = daemon.workspace(&client);
    calls(&daemon, &client, &chat.id, PROPOSE, 1);
    let [proposal] = related_records(&client, &chat.id).proposals.try_into().unwrap();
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
    daemon.wait_for_turn_end(&client, &chat.id, 2);
    let again = answer(1, "Keep it small.", "r1").unwrap();
    let events = daemon.events(&chat.id);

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
        "I chose B, The logs, in your proposal \"Search\" (roundhouse://proposal/{}). I wrote a note with it, which get_proposal reads.",
        proposal.id
    );
    let [(message, from, said)] = told.as_slice() else { panic!("the agent is told once: {told:?}") };
    let for_it =
        PromptFrom::ProposalResponse { by: None, proposal: proposal.id.clone(), revision: RevisionNumber::FIRST };
    assert_eq!(*from, &for_it, "by the hub, for the proposal's revision");
    assert_eq!(*said, expected);
    assert!(message.is_some_and(|message| message != "r1"), "an ID the hub made, not the request's: {message:?}");
    let otherwise = answer(0, "", "r2").unwrap_err();
    assert!(otherwise.to_string().contains("answered already"), "{otherwise}");

    let read = calls(
        &daemon,
        &client,
        &chat.id,
        &format!(r#"mcp:get_proposal {{"proposal":"roundhouse://proposal/{}"}}"#, proposal.id),
        3,
    );

    let [(_, text, false)] = read.as_slice() else { panic!("one call that worked: {read:?}") };
    assert_eq!(record(text)["answers"][0]["letter"], "B");
    assert_eq!(record(text)["note"], "Keep it small.");
}

#[test]
fn another_round_tells_the_agent_which_reads_the_note_and_revises() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, chat) = daemon.workspace(&client);
    calls(&daemon, &client, &chat.id, PROPOSE, 1);
    let [proposal] = related_records(&client, &chat.id).proposals.try_into().unwrap();
    let round = ProposalAnotherRound {
        id: proposal.id.clone(),
        revision: proposal.current.number,
        note: "Could the logs keep their own index?".into(),
        client_request_id: "r1".into(),
    };

    client.proposal_another_round(round).unwrap();
    let events = daemon.wait_for_turn_end(&client, &chat.id, 2);
    let read = calls(
        &daemon,
        &client,
        &chat.id,
        &format!(r#"mcp:get_proposal {{"proposal":"roundhouse://proposal/{}"}}"#, proposal.id),
        3,
    );
    let revise = PROPOSE.replace(
        "mcp:propose {",
        &format!(
            r#"mcp:revise_proposal {{"proposal":"roundhouse://proposal/{}","changed":"Gave the logs an index.","#,
            proposal.id
        ),
    );
    let revised = calls(&daemon, &client, &chat.id, &revise, 4);

    let told = events.iter().find_map(|event| match &event.body {
        EventBody::UserPrompt { prompt, from: PromptFrom::ProposalResponse { .. }, .. } => Some(prompt.text.as_str()),
        _ => None,
    });
    assert!(told.is_some_and(|told| told.starts_with("I'd like another round of your proposal")), "{told:?}");
    let [(_, text, false)] = read.as_slice() else { panic!("one call that worked: {read:?}") };
    assert_eq!(record(text)["note"], "Could the logs keep their own index?");

    let [(_, _, false)] = revised.as_slice() else { panic!("one call that worked: {revised:?}") };
    let [newest] = related_records(&client, &chat.id).proposals.try_into().unwrap();
    assert_eq!((newest.current.number, newest.current.standing()), (RevisionNumber(2), RevisionStanding::Waiting));
    assert!(matches!(newest.revisions[0].response, Some(ResponseSummary::AnotherRound { .. })), "{newest:?}");
}

#[test]
fn a_proposal_keeps_each_linked_image_once_from_the_callers_worktree() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (workspace, chat) = daemon.workspace(&client);
    let worktree = std::path::PathBuf::from(workspace.path.unwrap());
    std::fs::create_dir_all(worktree.join("docs")).unwrap();
    let svg = b"<svg width=\"4\" height=\"4\"/>";
    std::fs::write(worktree.join("docs/flow.svg"), svg).unwrap();
    let png = crate::attachments::png(300);
    std::fs::write(worktree.join("right now.png"), &png).unwrap();
    let prompt = PROPOSE.replace("Find what was said.", r"![Flow][flow]\n\n[flow]: docs/flow.svg").replace(
        "**In step** after a crash.",
        "![Missing](gone.png) ![Now](right%20now.png) ![Again](docs/flow.svg) ![Alias](<right now.png>)",
    );

    let proposed = calls(&daemon, &client, &chat.id, &prompt, 1);
    assert!(matches!(proposed.as_slice(), [(_, _, false)]), "{proposed:?}");
    std::fs::remove_file(worktree.join("right now.png")).unwrap();

    let records = related_records(&client, &chat.id);
    let images = &records.proposals[0].current.images;
    let addresses: Vec<_> = images.iter().map(|image| image.address.as_str()).collect();
    assert_eq!(addresses, ["docs/flow.svg", "right%20now.png", "right now.png"]);
    assert_eq!(images[1].attachment, images[2].attachment);
    assert_eq!(client.attachment_read(&chat.id, &images[0].attachment.id).unwrap(), svg);
    assert_eq!(client.attachment_read(&chat.id, &images[1].attachment.id).unwrap(), png);
}
