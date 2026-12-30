use protocol::client::chat_lists::ChatRow;
use protocol::event::EventBody;
use protocol::fixtures::events::{first_turn, mcp, mcp_said, replied, text, user_prompt};
use protocol::model::{
    OptionPlace, ProjectId, Proposal, ProposalOption, ProposalQuestion, ProposalRevision, Proposed, Recommendation,
    Response, RevisionNumber, WorkspaceId,
};
use serde_json::json;

pub const CALL: &str = "toolu-p1";
pub const ID: &str = "8d0c6a5e-proposal";

/// `revisions` are oldest first.
pub fn proposal((workspace, chat): &(WorkspaceId, ChatRow), mut revisions: Vec<ProposalRevision>) -> Proposal {
    for revision in &mut revisions {
        revision.made_at_ms = chat.created_at_ms;
    }
    Proposal {
        id: ID.into(),
        workspace_id: workspace.clone(),
        chat_id: chat.id.clone(),
        current: revisions.last().unwrap().clone(),
        revisions: revisions.iter().map(ProposalRevision::summary).collect(),
        withdrawn: None,
        created_at_ms: chat.created_at_ms,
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

/// A written answer and an undecided question, or a note without any answers.
pub fn replied_proposal(note_only: bool) -> ProposalRevision {
    use protocol::model::{ProposalPart, ProposalResponse};
    let answer = if note_only {
        ProposalPart::Undecided
    } else {
        ProposalPart::Written { text: "Keep the wait on the dispatcher’s board.".into() }
    };
    let note =
        if note_only { "Can we talk through what happens after a restart?" } else { "I’ll check the timetable." };
    let response =
        ProposalResponse { by: None, answers: vec![answer, ProposalPart::Undecided], note: note.into(), at_ms: 0 };
    ProposalRevision { response: Some(Response::Replied(response)), ..short_proposal() }
}

/// Two short questions leave room for the written answer even on a phone.
pub fn short_proposal() -> ProposalRevision {
    let mut revision = first(None);
    revision.proposed.context = "A train can wait at a signal.".into();
    let holding = &mut revision.proposed.questions[0];
    holding.details.clear();
    holding.recommended = None;
    holding.options.truncate(2);
    for option in &mut holding.options {
        option.body.clear();
    }
    let mut warning = holding.clone();
    warning.header = "Warning".into();
    warning.text = "When should the dispatcher get a warning?".into();
    for (option, (label, description)) in
        warning.options.iter_mut().zip([("Right away", "Show every hold."), ("After a minute", "Ignore short holds.")])
    {
        option.label = label.into();
        option.description = description.into();
    }
    revision.proposed.questions.push(warning);
    revision
}

pub fn linked_proposals(record @ (_, chat): &(WorkspaceId, ChatRow)) -> [Proposal; 3] {
    use protocol::model::{Choice, Withdrawal};

    let waiting = proposal(record, vec![first(None)]);
    let choice = Choice { chosen: vec![OptionPlace(0)], note: String::new(), at_ms: chat.created_at_ms };
    let mut answered = proposal(record, vec![first(Some(Response::Chose(choice)))]);
    answered.id = "signals".into();
    answered.current.call = None;
    answered.current.proposed.title = "Signal timing".into();
    let mut withdrawn = waiting.clone();
    withdrawn.id = "bypass".into();
    withdrawn.current.call = None;
    withdrawn.current.proposed.title = "Bypass track".into();
    withdrawn.withdrawn =
        Some(Withdrawal { why: "We can use the loop.".into(), call: None, at_ms: chat.created_at_ms });
    [waiting, answered, withdrawn]
}

/// A reply linking to each place the person can open.
pub fn linked((workspace, other): &(WorkspaceId, ChatRow), archive: ProjectId) -> Vec<EventBody> {
    use protocol::link::Link;

    let project = Link::Project(archive);
    let workspace = Link::Workspace(workspace.clone());
    let chat = Link::Chat(other.id.clone());
    let proposal = Link::Proposal(ID.into());
    let reply = format!(
        "I asked [the other chat]({chat}) in [the workspace]({workspace}) to check what happens when a train arrives late.\n\n\
         I couldn’t find [the old timetable](roundhouse://workspace/old) in [the archive]({project}).\n\n\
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
