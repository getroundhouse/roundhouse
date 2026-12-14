use protocol::event::EventBody;
use protocol::fixtures::events::{first_turn, mcp, mcp_said, replied, text, user_prompt};
use protocol::model::{
    OptionPlace, Proposal, ProposalOption, ProposalQuestion, ProposalRevision, Proposed, Recommendation, Response,
    RevisionNumber, Session,
};
use serde_json::json;

pub const CALL: &str = "toolu-p1";
pub const ID: &str = "8d0c6a5e-proposal";

/// `revisions` are oldest first.
pub fn proposal(session: &Session, mut revisions: Vec<ProposalRevision>) -> Proposal {
    for revision in &mut revisions {
        revision.made_at_ms = session.created_at_ms;
    }
    Proposal {
        id: ID.into(),
        workspace_id: session.workspace_id.clone(),
        session_id: session.id.clone(),
        current: revisions.last().unwrap().clone(),
        revisions: revisions.iter().map(ProposalRevision::summary).collect(),
        withdrawn: None,
        created_at_ms: session.created_at_ms,
        rev: protocol::model::Rev::new(1),
    }
}

pub fn first(response: Option<Response>) -> ProposalRevision {
    ProposalRevision {
        number: RevisionNumber::FIRST,
        changed: String::new(),
        call: Some(CALL.into()),
        proposed: proposed(),
        made_at_ms: 0,
        response,
        images: Vec::new(),
    }
}

pub fn linked_proposals(session: &Session) -> [Proposal; 3] {
    use protocol::model::{Choice, Withdrawal};

    let waiting = proposal(session, vec![first(None)]);
    let choice = Choice { chosen: vec![OptionPlace(0)], note: String::new(), at_ms: session.created_at_ms };
    let mut answered = proposal(session, vec![first(Some(Response::Chose(choice)))]);
    answered.id = "signals".into();
    answered.current.call = None;
    answered.current.proposed.title = "Signal timing".into();
    let mut withdrawn = waiting.clone();
    withdrawn.id = "bypass".into();
    withdrawn.current.call = None;
    withdrawn.current.proposed.title = "Bypass track".into();
    withdrawn.withdrawn =
        Some(Withdrawal { why: "We can use the loop.".into(), call: None, at_ms: session.created_at_ms });
    [waiting, answered, withdrawn]
}

/// A reply linking to each place the person can open.
pub fn linked(other: &Session) -> Vec<EventBody> {
    use protocol::link::Link;

    let workspace = Link::Workspace(other.workspace_id.clone());
    let chat = Link::Session(other.id.clone());
    let proposal = Link::Proposal(ID.into());
    let reply = format!(
        "I asked [the other chat]({chat}) in [the workspace]({workspace}) to check what happens when a train arrives late.\n\n\
         I couldn’t find [the old timetable](roundhouse://workspace/old).\n\n\
         [A decision]({proposal}) is waiting for you. You answered [the first one](roundhouse://proposal/signals) and I withdrew [another](roundhouse://proposal/bypass)."
    );
    crate::chats::answered("Where did we leave things?", &reply)
}

pub fn events() -> Vec<EventBody> {
    first_turn(
        user_prompt("Trains should be able to wait at a signal for longer than a minute. Work out how first."),
        [
            text("m1", "I read how the controller holds a train at a signal, and how long it waits now."),
            text("m2", "Three ways would work, and they differ in where the wait is kept. I've written them up."),
            mcp("m3", CALL, "roundhouse", "propose", json!({ "title": "Holding a train" })),
            mcp_said(CALL, &format!("Proposed \"Holding a train\" as {ID}."), false),
            text("m4", "I'd go with A. Ask me anything about them here first, if you like."),
            replied("I'd go with A. Ask me anything about them here first, if you like.", 74, 0.41),
        ],
    )
}

pub fn proposed() -> Proposed {
    let option = |label: &str, description: &str, body: &str| ProposalOption {
        label: label.into(),
        description: description.into(),
        body: body.into(),
        letter: None,
    };
    let question = ProposalQuestion {
        header: "Holding".into(),
        text: "Where does a held train's wait live?".into(),
        details: "| | A · The signal | B · The train | C · The timetable |\n|---|---|---|---|\n\
                  | Survives a restart | Yes | No | Yes |\n| New state | One field | None | One table |\n\
                  | Work | About a day | Half a day | About three days |"
            .into(),
        options: vec![
            option(
                "The signal",
                "Each signal keeps how long it's held its train.",
                "The signal counts down, and lets the train go when it reaches zero.\n\n\
                 - **Costs:** one field on `Signal`, written as it changes.\n- **Risk:** none found.",
            ),
            option("The train", "Each train remembers how long it's been waiting.", "Nothing new is kept."),
            option("The timetable", "Holds go in the timetable, beside the stops.", "A table of holds, by stop."),
        ],
        recommended: Some(Recommendation {
            option: OptionPlace(0),
            why: "It's the smallest change that still holds a train across a restart.".into(),
        }),
    };
    Proposed {
        title: "Holding a train".into(),
        context: "A train held at a signal is let go after a minute, whatever the signal says. Dispatch wants to hold \
                  one for longer, such as while a platform is cleared."
            .into(),
        questions: vec![question],
    }
}
