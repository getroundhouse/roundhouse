use protocol::event::EventBody;
use protocol::model::{
    Choice, OptionLetter, OptionPlace, ProposalOption, ProposalRevision, Recommendation, Response, RevisionNumber,
    Round, Session, SessionStatus, Withdrawal,
};
use serde_json::json;
use spec_screens::proposal_chats::{self, ID, events, first, proposed};
use test_hub::TestHub;
use test_hub::events::{mcp, mcp_said, replied, start_turn, text, turn_ending_with, user_prompt};

use super::frame::{CHAT, PROPOSAL};
use super::screens::FOCUS;
use super::steps::{DictateWith, Screen, Step};
use super::worlds::chat_world;

pub(crate) const SCREENS: &[Screen] = &[
    Screen { name: "proposal-line", hub: Some(world), frame: CHAT, steps: &[Step::Select(FOCUS)] },
    Screen {
        name: "proposal-tab",
        hub: Some(world),
        frame: PROPOSAL,
        steps: &[Step::Select(FOCUS), Step::Click("open-proposal/8d0c6a5e-proposal"), Step::MoveAway],
    },
    Screen {
        name: "proposal-choosing",
        hub: Some(world),
        frame: PROPOSAL,
        steps: &[
            Step::Select(FOCUS),
            Step::Click("open-proposal/8d0c6a5e-proposal"),
            Step::Click("choose-0-0"),
            Step::MoveAway,
        ],
    },
    Screen {
        name: "proposal-dictation",
        hub: Some(world),
        frame: PROPOSAL,
        steps: &[
            Step::Select(FOCUS),
            Step::Click("open-proposal/8d0c6a5e-proposal"),
            Step::Click("choose-0-0"),
            Step::Click("proposal-note"),
            Step::Type("The signal, as long as"),
            Step::Dictate {
                with: DictateWith::Keys,
                said: "its count survives a restart of the hub",
                shows: "its count survives a restart of the",
            },
            Step::MoveAway,
        ],
    },
    Screen {
        name: "proposal-held",
        hub: Some(world),
        frame: PROPOSAL,
        steps: &[
            Step::Select(FOCUS),
            Step::Click("open-proposal/8d0c6a5e-proposal"),
            Step::Click("choose-0-0"),
            Step::Click("proposal-note"),
            Step::Type("The signal, as long as its count survives a restart."),
            Step::ProposalRevised(revise_unasked),
            Step::MoveAway,
        ],
    },
    Screen {
        name: "proposal-writing",
        hub: Some(|| with_proposal(events(), [proposal_chats::short_proposal()])),
        frame: PROPOSAL,
        steps: &[
            Step::Select(FOCUS),
            Step::Click("open-proposal/8d0c6a5e-proposal"),
            Step::Click("proposal-written-0"),
            Step::Type("Keep the wait on the dispatcher’s board."),
            Step::MoveAway,
        ],
    },
    Screen {
        name: "proposal-answer-dictation",
        hub: Some(|| with_proposal(events(), [proposal_chats::short_proposal()])),
        frame: PROPOSAL,
        steps: &[
            Step::Select(FOCUS),
            Step::Click("open-proposal/8d0c6a5e-proposal"),
            Step::Click("proposal-written-0"),
            Step::Type("Keep the wait"),
            Step::Dictate {
                with: DictateWith::Keys,
                said: "on the board until the train arrives",
                shows: "on the board until the train",
            },
            Step::MoveAway,
        ],
    },
    Screen {
        name: "proposal-written",
        hub: Some(|| with_proposal(events(), [proposal_chats::replied_proposal(false)])),
        frame: PROPOSAL,
        steps: &[Step::Select(FOCUS), Step::Click("open-proposal/8d0c6a5e-proposal"), Step::MoveAway],
    },
    Screen {
        name: "proposal-note-only",
        hub: Some(|| with_proposal(events(), [proposal_chats::replied_proposal(true)])),
        frame: PROPOSAL,
        steps: &[Step::Select(FOCUS), Step::Click("open-proposal/8d0c6a5e-proposal"), Step::MoveAway],
    },
    Screen { name: "proposal-answered", hub: Some(answered_world), frame: CHAT, steps: &[Step::Select(FOCUS)] },
    Screen {
        name: "proposal-another-round",
        hub: Some(asked_world),
        frame: PROPOSAL,
        steps: &[Step::Select(FOCUS), Step::Click("open-proposal/8d0c6a5e-proposal"), Step::MoveAway],
    },
    Screen { name: "proposal-withdrawn-line", hub: Some(withdrawn_world), frame: CHAT, steps: &[Step::Select(FOCUS)] },
    Screen {
        name: "proposal-withdrawn",
        hub: Some(withdrawn_world),
        frame: PROPOSAL,
        steps: &[Step::Select(FOCUS), Step::Click("open-proposal/8d0c6a5e-proposal"), Step::MoveAway],
    },
    Screen { name: "proposal-revised-line", hub: Some(revised_world), frame: CHAT, steps: &[Step::Select(FOCUS)] },
    Screen {
        name: "proposal-revised",
        hub: Some(revised_world),
        frame: PROPOSAL,
        steps: &[Step::Select(FOCUS), Step::Click("open-proposal/8d0c6a5e-proposal/2"), Step::MoveAway],
    },
];

const REVISED: &str = "toolu-p2";

/// The prompt that answered the proposal, by its message ID, which the proposal's answer names.
const TOLD: &str = "answer-1";

pub(super) fn world() -> TestHub {
    with_proposal(events(), [first(None)])
}

const NOTE: &str = "None of these: a hold has to survive a restart, and I'd rather the signal kept no state. Could the \
    dispatcher's board own it?";

fn another_round() -> Response {
    Response::AnotherRound(Round { note: NOTE.into(), at_ms: 0 })
}

fn asked_events() -> Vec<EventBody> {
    let mut events = events();
    let told = format!(
        "I'd like another round of your proposal \"Holding a train\" ({ID}), without choosing yet. My note says what \
         to change, which get_proposal reads. Then revise it with revise_proposal."
    );
    let from = protocol::prompt::PromptFrom::ProposalResponse {
        by: None,
        proposal: ID.into(),
        revision: RevisionNumber::FIRST,
    };
    let prompt = protocol::prompt::Prompt::new(told);
    start_turn(&mut events, EventBody::UserPrompt { client_msg_id: Some("round-1".into()), prompt, from });
    events
}

fn asked_world() -> TestHub {
    with_proposal(asked_events(), [first(Some(another_round()))])
}

fn revised_world() -> TestHub {
    let mut events = asked_events();
    events.extend([
        text("m5", "I'll drop B, which can't survive a restart, and write up the dispatcher's board."),
        mcp("m6", REVISED, "roundhouse", "revise_proposal", json!({ "title": "Holding a train" })),
        mcp_said(REVISED, &format!("Revised \"Holding a train\" as revision 2 of {ID}."), false),
        replied("I'll drop B, which can't survive a restart, and write up the dispatcher's board.", 63, 0.31),
    ]);
    let first = first(Some(another_round()));
    let second = second(&first);
    with_proposal(events, vec![first, second])
}

#[expect(clippy::unwrap_used, reason = "a broken fixture must stop the capture")]
fn revise_unasked(hub: &TestHub) {
    let session = hub.session(&hub.last_session_id().unwrap()).unwrap();
    let first = first(None);
    let second = second(&first);
    seed_proposal(hub, &session, vec![first, second], None);
}

fn second(first: &ProposalRevision) -> ProposalRevision {
    let mut proposed = proposed();
    let question = &mut proposed.questions[0];
    let board = ProposalOption {
        label: "The dispatcher's board".into(),
        description: "The board that sets holds keeps them, and tells the signal.".into(),
        body: "Holds are kept where dispatch sets them, and survive a restart, as the board's state does.".into(),
        letter: OptionLetter::read("D"),
    };
    question.options.remove(1);
    question.options[1].letter = OptionLetter::read("C");
    question.options.push(board);
    question.details = "| | A · The signal | C · The timetable | D · The dispatcher's board |\n|---|---|---|---|\n\
                        | Survives a restart | Yes | Yes | Yes |\n| New state | One field | One table | One field |\n\
                        | Work | About a day | About three days | About two days |"
        .into();
    question.recommended = Some(Recommendation {
        option: OptionPlace(2),
        why: "It keeps the signal free of state, as you asked, and survives a restart.".into(),
    });
    ProposalRevision {
        number: RevisionNumber(2),
        changed:
            "Dropped B, the train, which loses a hold on a restart. Added D, the dispatcher's board, as you asked. \
                  A and C are as they were."
                .into(),
        call: Some(REVISED.into()),
        proposed,
        response: None,
        ..first.clone()
    }
}

fn answered_world() -> TestHub {
    let mut events = events();
    let told = format!(
        "I chose A, The signal, in your proposal \"Holding a train\" ({ID}). I wrote a note with it, which get_proposal reads."
    );
    let from = protocol::prompt::PromptFrom::ProposalResponse {
        by: None,
        proposal: ID.into(),
        revision: RevisionNumber::FIRST,
    };
    let prompt = protocol::prompt::Prompt::new(told);
    let going = "Going with the signal. I'll keep the countdown on `Signal`, and say in the PR that it's one field.";
    turn_ending_with(
        &mut events,
        EventBody::UserPrompt { client_msg_id: Some(TOLD.into()), prompt, from },
        [text("m5", going)],
        replied("Going with the signal.", 41, 0.22),
    );
    let answered =
        Choice { chosen: vec![OptionPlace(0)], note: "Hold it while the platform clears too.".into(), at_ms: 0 };
    with_proposal(events, [first(Some(Response::Chose(answered)))])
}

const WITHDREW: &str = "toolu-p9";

#[expect(clippy::unwrap_used, reason = "a broken fixture must stop the capture")]
fn withdrawn_world() -> TestHub {
    let mut events = events();
    let why = "Dispatch decides where holds live now, in the timetable service.";
    turn_ending_with(
        &mut events,
        user_prompt("Dispatch just moved holds into the timetable service, so drop that one."),
        [
            mcp("m5", WITHDREW, "roundhouse", "withdraw_proposal", json!({ "proposal": ID, "why": why })),
            mcp_said(WITHDREW, &format!("Withdrew \"Holding a train\" ({ID})."), false),
            text("m6", "Withdrawn. I'll leave holding to the timetable service."),
        ],
        replied("Withdrawn. I'll leave holding to the timetable service.", 12, 0.05),
    );
    let hub = chat_world(SessionStatus::Idle, events);
    let session = hub.session(&hub.last_session_id().unwrap()).unwrap();
    let withdrawal = Withdrawal { why: why.into(), call: Some(WITHDREW.into()), at_ms: session.created_at_ms };
    seed_proposal(&hub, &session, vec![first(None)], Some(withdrawal));
    hub
}

#[expect(clippy::unwrap_used, reason = "a broken fixture must stop the capture")]
fn with_proposal(events: Vec<EventBody>, revisions: impl Into<Vec<ProposalRevision>>) -> TestHub {
    let hub = chat_world(SessionStatus::Idle, events);
    let session = hub.session(&hub.last_session_id().unwrap()).unwrap();
    seed_proposal(&hub, &session, revisions.into(), None);
    hub
}

fn seed_proposal(
    hub: &TestHub,
    session: &Session,
    mut revisions: Vec<ProposalRevision>,
    withdrawn: Option<Withdrawal>,
) {
    for revision in &mut revisions {
        revision.made_at_ms = session.created_at_ms;
    }
    let mut proposal = proposal_chats::proposal(session, revisions.clone());
    proposal.withdrawn = withdrawn;
    hub.add_proposal_revisions(&proposal, &revisions);
}
