#![cfg(test)]

//! The proposal tab on proposals the fake hub holds, which a test gives the window as the hub would.

use client_core::fake_hub::Asked;
use client_core::fake_hub::events::{first_turn, mcp, mcp_said, replied, text, user_prompt};
use desktop::workspace_pane::Showing;
use gpui_kit::{AppContext as _, ElementId, SharedString, TestAppContext};
use protocol::model::{Proposal, ProposalId, Record, Rev, RevisionNumber, SessionId, SessionStatus};
use serde_json::json;
use transcript::ProposalView;

use crate::menus::items;
use crate::subagents::showing;
use crate::support::{FakeHub, Ui, one_chat, open_on_the_chat};

pub(crate) fn fake_proposal(
    ui: &Ui<'_>,
    chat: &protocol::model::SessionId,
    (call, id, title): (&str, &str, &str),
    context: &str,
    rev: u64,
) -> Proposal {
    let view = ui.view();
    let session = view.records().session(chat).unwrap();
    let mut first = spec_screens::proposal_chats::first(None);
    first.call = Some(call.into());
    first.proposed.title = title.into();
    first.proposed.context = context.into();
    first.proposed.questions[0].options.truncate(2);
    // Short enough for both cards to show without scrolling.
    first.proposed.questions[0].details = String::new();
    let mut proposal = spec_screens::proposal_chats::proposal(session, vec![first]);
    proposal.id = id.into();
    proposal.rev = Rev::new(rev);
    proposal
}

/// With what the window asks of the hub.
pub(crate) fn open_with_propose_calls<'a>(
    cx: &'a mut TestAppContext,
    calls: &[(&str, &str, &str)],
) -> (FakeHub, Ui<'a>, protocol::model::SessionId, Asked) {
    let mut did = Vec::new();
    for (idx, (call, id, title)) in calls.iter().enumerate() {
        did.push(mcp(&format!("m{idx}"), call, "roundhouse", "propose", json!({ "title": title })));
        did.push(mcp_said(call, &format!("Proposed \"{title}\" as {id}."), false));
    }
    did.extend([text("done", "done"), replied("done", 2, 0.01)]);
    let (world, chat) = one_chat(SessionStatus::Idle, first_turn(user_prompt("propose"), did));
    let asked = world.asked.clone();
    let (fake, ui) = open_on_the_chat(cx, world, &chat);
    (fake, ui, chat, asked)
}

#[spec_link::spec(
    "proposals/the-proposal-tab.md",
    "the-tab-opens-by-itself-for-a-proposal-the-workspace-hasn-t-shown-yet-behind-the-chat-you-re-in"
)]
#[spec_link::spec(
    "proposals/the-proposal-tab.md",
    "the-proposal-tab-covers-the-chat-and-its-composer-until-you-click-a-chat-s-tab"
)]
#[spec_link::spec(
    "proposals/the-proposal-tab.md",
    "a-list-of-the-proposal-s-parts-runs-down-the-left-of-the-page-and-clicking-a-part-scrolls-the-page-to-it"
)]
#[spec_link::spec(
    "proposals/in-the-chat.md",
    "the-open-button-at-the-end-of-a-proposal-s-line-opens-the-proposal-in-the-proposal-tab"
)]
#[spec_link::spec(
    "proposals/the-proposal-tab.md",
    "each-option-is-a-card-with-its-letter-its-label-the-line-that-describes-it-and-its-body"
)]
#[spec_link::spec("proposals.md", "the-agent-carries-on-while-you-read-a-proposal")]
#[spec_link::spec(
    "proposals/in-the-chat.md",
    "the-call-that-made-a-proposal-has-a-line-that-says-proposed-the-proposal-s-title-how-many-options-it-has-and-that-it-s-waiting-for-you"
)]
#[spec_link::spec(
    "proposals/the-proposal-tab.md",
    "the-tab-is-a-page-about-one-proposal-with-a-band-along-its-top-that-names-the-chat-it-s-from-and-the-proposal-s-title"
)]
#[gpui_kit::test]
fn a_proposal_opens_its_tab_behind_the_chat_and_open_brings_it_to_the_front(cx: &mut TestAppContext) {
    let call = ("toolu-p1", "prop-1", "Holding a train");
    let (_fake, mut ui, chat, _) = open_with_propose_calls(cx, &[call]);
    let open = SharedString::from("open-proposal/prop-1");
    let line = open.replace("open-proposal/", "proposed/");
    assert!(!ui.has(open.clone()) && !ui.has(SharedString::from(line.clone())), "not a proposal's line yet");
    assert_eq!(ui.labelled("Propose").len(), 1, "but any tool's call's line, until the record comes");
    let record = fake_proposal(&ui, &chat, call, "Trains wait a minute.", 10);
    ui.view().feed().unwrap().take_record(Record::Proposal(record));
    ui.wait("the line's Open", |ui| ui.has(open.clone()));
    ui.wait("the tab to open by itself", |ui| ui.has("show-proposal-tab"));
    assert_eq!(showing(&ui), Showing::Chat, "behind the chat");
    assert!(ui.has("composer"), "unlike a question, a proposal leaves the composer where it is");
    let proposed = "Proposed Holding a train: 2 options · waiting for you";
    assert_eq!(ui.labelled(proposed).len(), 1, "the line says what the proposal asks, and that it waits");
    ui.click(SharedString::from(line));
    assert_eq!(showing(&ui), Showing::Chat, "the line itself doesn't open the proposal");
    // As Open on an answer's line does before the proposal's record has come.
    let pane = ui.pane().unwrap();
    ui.cx.update_entity(&pane, |pane, cx| pane.open_proposal_tab(chat.clone(), &"not-come-yet".into(), true, cx));
    assert_eq!(showing(&ui), Showing::Chat, "not the tab, with another proposal in it");

    ui.click(open);

    ui.wait("the proposal tab", |ui| showing(ui) == Showing::Proposal);
    assert!(!ui.has("composer"), "the tab covers the composer");
    ui.press("secondary-f");
    assert!(!ui.has("find-bar"), "Find can't be opened over the tab");
    let from = ui.view().records().session(&chat).unwrap().label().to_string();
    assert_eq!(ui.label("proposal-band-chat"), Some(from), "the band names the chat it's from");
    let on_the_page = ui.texts_shown();
    for said in ["Choose A", "The signal counts down", "Choose B", "Nothing new is kept."] {
        assert!(on_the_page.contains(said), "each option's card, with its letter and body: {said:?} in {on_the_page}");
    }
    assert_eq!(items(&ui, "File")[5], "Close Proposal Tab", "⌘W closes the tab, not the chat behind it");
    let outline = |part: u64| ElementId::NamedInteger("proposal-outline".into(), part);
    // The context, the question, its two options and the recommendation.
    assert!(ui.has(outline(4)) && !ui.has(outline(5)), "a part of the outline for each part of the page");
    ui.show_chat(&chat);
    assert_eq!(showing(&ui), Showing::Chat, "a chat's tab shows the chat");
    ui.click("show-proposal-tab");
    assert_eq!(showing(&ui), Showing::Proposal);
    ui.press("secondary-w");
    assert_eq!(showing(&ui), Showing::Chat);
    assert!(!ui.has("show-proposal-tab"));
    let renamed = ("toolu-p1", "prop-1", "Holding a train longer");
    let newer = fake_proposal(&ui, &chat, renamed, "Trains wait two minutes.", 11);
    ui.view().feed().unwrap().take_record(Record::Proposal(newer));
    // The pane passes a record on to the chat's lines as it decides whether to open the tab.
    let renamed_line = "Proposed Holding a train longer: 2 options · waiting for you";
    ui.wait("the pane to have the newer record", |ui| ui.labelled(renamed_line).len() == 1);
    ui.frame();
    assert!(!ui.has("show-proposal-tab"), "a proposal opens the tab by itself once, so a closed tab stays closed");
}

#[spec_link::spec(
    "proposals/the-proposal-tab.md",
    "a-picture-a-video-or-a-diagram-in-the-proposal-shows-on-its-page-as-one-in-a-reply-does"
)]
#[gpui_kit::test]
fn a_diagram_in_a_proposal_is_drawn_on_its_page(cx: &mut TestAppContext) {
    let call = ("toolu-p1", "prop-1", "Holding a train");
    let (_fake, mut ui, chat, _) = open_with_propose_calls(cx, &[call]);
    let context = "Trains wait a minute.\n\n```mermaid\nflowchart TD\n  A[Wait] --> B[Go]\n```";
    let record = fake_proposal(&ui, &chat, call, context, 10);
    ui.view().feed().unwrap().take_record(Record::Proposal(record));
    let open = SharedString::from("open-proposal/prop-1");
    ui.wait("the line's Open", |ui| ui.has(open.clone()));
    ui.click(open);

    ui.wait("the proposal tab", |ui| showing(ui) == Showing::Proposal);
    ui.wait("the diagram", |ui| ui.shown("diagram/").len() == 1);
    let diagram = ui.shown("diagram/").remove(0);
    assert!(ui.bounds(diagram).size.height > gpui_kit::px(80.), "two boxes, one under the other");
}

fn tab_shows(ui: &Ui<'_>) -> Option<ProposalId> {
    ui.cx.read_entity(&ui.pane().unwrap(), desktop::workspace_pane::WorkspacePane::proposal_tab)
}

#[spec_link::spec(
    "proposals/the-proposal-tab.md",
    "a-workspace-has-one-proposal-tab-which-shows-one-proposal-at-a-time"
)]
#[spec_link::spec(
    "proposals/the-proposal-tab.md",
    "the-tab-opens-by-itself-for-a-proposal-the-workspace-hasn-t-shown-yet-behind-the-chat-you-re-in"
)]
#[spec_link::spec("proposals/answering.md", "what-you-choose-and-write-isn-t-saved-before-you-send-it")]
#[gpui_kit::test]
fn a_new_proposal_takes_the_tabs_place_only_where_nothing_is_lost(cx: &mut TestAppContext) {
    let calls = [
        ("toolu-p1", "prop-1", "Holding a train"),
        ("toolu-p2", "prop-2", "Clearing a platform"),
        ("toolu-p3", "prop-3", "Closing a line"),
        ("toolu-p4", "prop-4", "Opening a line"),
    ];
    let (_fake, mut ui, chat, _) = open_with_propose_calls(cx, &calls);
    let send_proposal = |ui: &mut Ui<'_>, idx: usize, rev: u64| -> ProposalId {
        let record = fake_proposal(ui, &chat, calls[idx], "Trains wait a minute.", rev);
        ui.view().feed().unwrap().take_record(Record::Proposal(record));
        calls[idx].1.into()
    };
    send_proposal(&mut ui, 0, 10);
    ui.wait("the tab to open by itself", |ui| ui.has("show-proposal-tab"));

    let second = send_proposal(&mut ui, 1, 11);
    ui.wait("the second to take the place of the first, behind the chat", |ui| tab_shows(ui) == Some(second.clone()));
    let open = SharedString::from(format!("open-proposal/{second}"));
    ui.wait("the second's line, which the record can come before", |ui| ui.has(open.clone()));
    ui.click(open);
    ui.wait("the proposal tab", |ui| showing(ui) == Showing::Proposal);

    let third = send_proposal(&mut ui, 2, 12);
    let pane = ui.pane().unwrap();
    ui.wait("the pane to have the third, with the tab in front", |ui| {
        ui.cx.read_entity(&pane, |pane, _| pane.has_proposal(&chat, &third))
    });
    ui.click("proposal-band-chat");
    ui.wait("the third's line, once the pane has it", |ui| {
        ui.has(SharedString::from(format!("open-proposal/{third}")))
    });
    assert_eq!(tab_shows(&ui), Some(second.clone()), "not over the tab in front");

    ui.click(SharedString::from(format!("open-proposal/{second}")));
    ui.wait("the proposal tab", |ui| showing(ui) == Showing::Proposal);
    ui.click("choose-0-0");
    ui.click("proposal-band-chat");
    ui.wait("the chat", |ui| showing(ui) == Showing::Chat);
    let fourth = send_proposal(&mut ui, 3, 13);
    ui.wait("the fourth's line", |ui| ui.has(SharedString::from(format!("open-proposal/{fourth}"))));
    assert_eq!(tab_shows(&ui), Some(second), "not over what's chosen and not sent");
}

const CALL: (&str, &str, &str) = ("toolu-p1", "prop-1", "Holding a train");

/// The proposal tab in front, on a proposal with two options, A and B, and with what the window asks of the hub.
fn in_the_tab(cx: &mut TestAppContext) -> (FakeHub, Ui<'_>, SessionId, Asked) {
    in_the_tab_on(cx, "Trains wait a minute.")
}

fn in_the_tab_on<'a>(cx: &'a mut TestAppContext, context: &str) -> (FakeHub, Ui<'a>, SessionId, Asked) {
    let (fake, mut ui, chat, asked) = open_with_propose_calls(cx, &[CALL]);
    let record = fake_proposal(&ui, &chat, CALL, context, 10);
    ui.view().feed().unwrap().take_record(Record::Proposal(record));
    let open = SharedString::from("open-proposal/prop-1");
    ui.wait("the line's Open", |ui| ui.has(open.clone()));
    ui.click(open);
    ui.wait("the proposal tab", |ui| showing(ui) == Showing::Proposal);
    (fake, ui, chat, asked)
}

fn buttons(ui: &mut Ui<'_>) -> [Option<String>; 2] {
    [ui.label("choose-0-0"), ui.label("choose-0-1")]
}

fn said(a: &str, b: &str) -> [Option<String>; 2] {
    [Some(a.to_string()), Some(b.to_string())]
}

#[spec_link::spec(
    "proposals/answering.md",
    "each-option-s-card-has-a-choose-button-which-picks-that-option-for-its-question"
)]
#[spec_link::spec(
    "proposals/answering.md",
    "a-bar-at-the-foot-of-the-tab-has-a-box-for-a-note-to-the-agent-what-you-ve-chosen-for-each-question-another-round-and-send"
)]
#[gpui_kit::test]
fn choose_picks_an_option_in_place_of_the_one_before_and_chosen_picks_nothing(cx: &mut TestAppContext) {
    let (_fake, mut ui, _, _) = in_the_tab(cx);
    let send_before = ui.off("send-proposal-answer");
    ui.click("choose-0-0");
    let first = buttons(&mut ui);
    let send_after = ui.on("send-proposal-answer");
    ui.click("choose-0-1");
    let second = buttons(&mut ui);
    ui.click("choose-0-1");

    assert_eq!(first, said("Chosen", "Choose B"));
    assert_eq!(second, said("Choose A", "Chosen"), "B in place of A");
    assert!(send_before && send_after, "Send is on once an option is chosen for the question");
    assert_eq!(buttons(&mut ui), said("Choose A", "Choose B"), "Chosen picks nothing again");
}

#[spec_link::spec(
    "proposals/answering.md",
    "a-bar-at-the-foot-of-the-tab-has-a-box-for-a-note-to-the-agent-what-you-ve-chosen-for-each-question-another-round-and-send"
)]
#[spec_link::spec(
    "proposals/answering.md",
    "another-round-asks-the-agent-to-write-the-proposal-again-without-choosing"
)]
#[gpui_kit::test]
fn enter_in_the_note_sends_the_answer_and_shift_enter_starts_a_new_line(cx: &mut TestAppContext) {
    let (_fake, mut ui, _, asked) = in_the_tab(cx);
    let round_before = ui.off("another-round");
    ui.click("proposal-note");
    ui.input("Hold it");
    let round_with_a_note = ui.on("another-round");
    ui.press("enter");
    let unchosen = asked.count("proposal_answer");
    ui.click("choose-0-1");
    let round_with_a_choice = ui.on("another-round");
    ui.click("proposal-note");
    ui.press("end");

    ui.press("shift-enter");
    ui.input("while the platform clears.");
    ui.press("enter");

    ui.wait("the answer, asked of the hub", |_| asked.count("proposal_answer") == 1);
    assert!(round_before && round_with_a_note, "Another round is on once a note is written");
    assert!(round_with_a_choice, "whatever's chosen");
    assert_eq!(unchosen, 0, "nothing's sent until an option is chosen for each question");
    let answer = asked.last("proposal_answer").unwrap();
    assert_eq!(answer["chosen"], json!([1]), "{answer}");
    assert_eq!(answer["note"], "Hold it\nwhile the platform clears.", "{answer}");
}

#[spec_link::spec("proposals/answering.md", "what-you-choose-and-write-isn-t-saved-before-you-send-it")]
#[gpui_kit::test]
fn whats_chosen_is_lost_once_the_tab_shows_another_proposal_or_closes(cx: &mut TestAppContext) {
    let calls = [CALL, ("toolu-p2", "prop-2", "Clearing a platform")];
    let (_fake, mut ui, chat, _) = open_with_propose_calls(cx, &calls);
    for (rev, call) in (10..).zip(calls) {
        let record = fake_proposal(&ui, &chat, call, "Trains wait a minute.", rev);
        ui.view().feed().unwrap().take_record(Record::Proposal(record));
    }
    let open = |id: &str| SharedString::from(format!("open-proposal/{id}"));
    ui.wait("both lines' Open", |ui| ui.has(open("prop-1")) && ui.has(open("prop-2")));
    let show = |ui: &mut Ui<'_>, id: &str| {
        if showing(ui) == Showing::Proposal {
            ui.click("proposal-band-chat");
        }
        ui.click(open(id));
        ui.wait("the proposal tab", |ui| showing(ui) == Showing::Proposal && tab_shows(ui) == Some(id.into()));
    };
    show(&mut ui, "prop-1");
    ui.click("choose-0-0");
    let chosen = buttons(&mut ui);

    show(&mut ui, "prop-2");
    show(&mut ui, "prop-1");
    let after_another = buttons(&mut ui);
    ui.click("choose-0-0");
    ui.press("secondary-w");
    show(&mut ui, "prop-1");

    assert_eq!(chosen, said("Chosen", "Choose B"));
    assert_eq!(after_another, said("Choose A", "Choose B"), "lost once another proposal showed in the tab");
    assert_eq!(buttons(&mut ui), said("Choose A", "Choose B"), "lost once the tab closed");
}

#[spec_link::spec(
    "proposals/revising-and-withdrawing.md",
    "the-banner-s-button-such-as-show-revision-2-shows-the-newer-revision-from-its-top-and-so-does-the-open-button-on-a-line-of-the-proposal-in-the-chat"
)]
#[gpui_kit::test]
fn open_on_a_proposals_line_shows_the_revision_the_tab_held_back(cx: &mut TestAppContext) {
    let (_fake, mut ui, chat, _) = in_the_tab(cx);
    ui.click("choose-0-0");
    ui.click("proposal-note");
    ui.input("While the platform clears too.");
    ui.view().feed().unwrap().take_record(Record::Proposal(revised(&ui, &chat, "Trains wait a minute.")));
    ui.wait("the banner that says a newer revision is there", |ui| ui.has("proposal-revised-since"));
    ui.click("proposal-band-chat");

    ui.click("open-proposal/prop-1");

    ui.wait("the newer revision, without the banner", |ui| {
        showing(ui) == Showing::Proposal && !ui.has("proposal-revised-since")
    });
    let view = ui.cx.read_entity(&ui.pane().unwrap(), |pane, _| pane.proposal_tab_view()).unwrap();
    assert_eq!(ui.cx.read_entity(&view, |view, _| view.proposal().current.number), RevisionNumber(2));
    assert_eq!(ui.cx.read_entity(&view, ProposalView::note_text), "While the platform clears too.");
    assert_eq!(buttons(&mut ui), said("Chosen", "Choose B"), "what was chosen, under the same letter");
}

/// The second revision of the proposal `in_the_tab` shows, which says what changed.
fn revised(ui: &Ui<'_>, chat: &SessionId, context: &str) -> Proposal {
    let mut revised = fake_proposal(ui, chat, CALL, context, 11);
    let first = revised.current.summary();
    revised.current.number = RevisionNumber(2);
    revised.current.changed = "Said what each costs.".into();
    revised.current.call = Some("toolu-p2".into());
    revised.revisions = vec![first, revised.current.summary()];
    revised
}

#[spec_link::spec(
    "proposals/revising-and-withdrawing.md",
    "the-banner-s-button-such-as-show-revision-2-shows-the-newer-revision-from-its-top-and-so-does-the-open-button-on-a-line-of-the-proposal-in-the-chat"
)]
#[gpui_kit::test]
fn the_banners_button_shows_the_newer_revision_from_its_top(cx: &mut TestAppContext) {
    let context = Vec::from_fn(60, |n| format!("Line **{}**.", n + 1)).join("\n\n");
    let (_fake, mut ui, chat, _) = in_the_tab_on(cx, &context);
    ui.click(ElementId::NamedInteger("proposal-outline".into(), 2));
    ui.click("choose-0-0");
    let scrolled_on = !ui.texts_shown().contains("Line 1.");
    ui.view().feed().unwrap().take_record(Record::Proposal(revised(&ui, &chat, &context)));
    ui.wait("the banner that says a newer revision is there", |ui| ui.has("proposal-revised-since"));

    ui.click("show-newest-revision");

    ui.wait("the newer revision", |ui| !ui.has("proposal-revised-since"));
    assert!(scrolled_on, "the page was scrolled on to the first option");
    ui.wait("the page, from its top", |ui| ui.texts_shown().contains("Said what each costs."));
}
