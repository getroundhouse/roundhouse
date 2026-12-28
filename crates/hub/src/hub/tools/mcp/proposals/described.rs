//! Only the selected revision is expanded. Always say which is newest, since a response can cross a revision.
use protocol::link::Link;
use protocol::model::{
    NamedAnswer, Proposal, ProposalQuestion, ProposalRevision, Proposed, Response, ResponseSummary, RevisionStanding,
    SessionId,
};
use protocol::worker::reads::PendingRead;
use serde_json::{Value, json};

pub(super) fn receipt(p: &Proposal) -> Value {
    let mut body = json!({"proposal":Link::Proposal(p.id.clone()).to_string(),
        "revision":p.current.number,"title":p.current.proposed.title});
    if let Some((number, response)) = p
        .revisions
        .iter()
        .rev()
        .filter(|r| r.number < p.current.number)
        .find_map(|r| Some((r.number, r.response.as_ref()?)))
    {
        body["previous_response"] = previous_response(number, response);
    }
    body
}

pub(super) fn describe(p: &Proposal, revision: Option<&ProposalRevision>, missed: Option<&Response>) -> Value {
    let current = revision.unwrap_or(&p.current);
    let newest = current.number == p.current.number;
    let mut body = if newest {
        receipt(p)
    } else {
        json!({"proposal":Link::Proposal(p.id.clone()).to_string(),"revision":current.number,"title":current.proposed.title})
    };
    body["newest_revision"] = json!(p.current.number);
    details(&mut body, &current.proposed, &current.changed);
    body["status"] = json!(match (newest, p.standing(), &current.response) {
        (true, RevisionStanding::Withdrawn(w), _) => {
            body["why"] = json!(w.why);
            "withdrawn"
        }
        (_, _, Some(response)) => response_fields(&mut body, &current.proposed, response),
        (true, _, None) => "waiting",
        (false, _, None) => "superseded",
    });
    if let Some(missed) = missed {
        let mut reply = json!({"revision":current.number});
        let kind = response_fields(&mut reply, &current.proposed, missed);
        reply["kind"] = json!(if kind == "responded" { "unknown" } else { kind });
        body["undelivered_reply"] = reply;
    }
    body
}

fn response_fields(body: &mut Value, proposed: &Proposed, response: &Response) -> &'static str {
    match response {
        Response::Unknown => "responded",
        Response::AnotherRound(round) => {
            body["note"] = json!(round.note);
            "another_round"
        }
        Response::Replied(reply) => reply_fields(body, &reply.named(proposed), &reply.note, reply.by.as_ref()),
        Response::Chose(choice) => {
            let answers = proposed.chosen(choice).into_iter().map(NamedAnswer::Chosen).collect::<Vec<_>>();
            body["answers"] = answers_json(&answers);
            if !choice.note.is_empty() {
                body["note"] = json!(choice.note);
            }
            "answered"
        }
    }
}

pub(in crate::hub::tools::mcp) fn pending(p: &PendingRead) -> Value {
    let mut item = json!({
        "proposal":Link::Proposal(p.at.proposal.clone()).to_string(), "revision":p.at.revision, "title":p.proposed.title
    });
    details(&mut item, &p.proposed, &p.changed);
    if let Some((revision, response)) = &p.previous {
        item["previous_response"] = previous_response(*revision, response);
    }
    item
}

fn details(body: &mut Value, proposed: &Proposed, changed: &str) {
    body["context"] = json!(proposed.context);
    if !changed.is_empty() {
        body["changed"] = json!(changed);
    }
    body["questions"] = Value::Array(proposed.questions.iter().enumerate().map(|(at, q)| question(at, q)).collect());
}

fn answers_json(answers: &[NamedAnswer]) -> Value {
    let items = answers.iter().enumerate().filter_map(|(at, answer)| {
        let question = at + 1;
        match answer {
            NamedAnswer::Chosen(c) => {
                Some(json!({"question":question,"header":c.header,"letter":c.letter,"label":c.label}))
            }
            NamedAnswer::Written { header, text } => Some(json!({"question":question,"header":header,"text":text})),
            NamedAnswer::Undecided { .. } | NamedAnswer::Unknown => None,
        }
    });
    Value::Array(items.collect())
}

fn reply_fields(body: &mut Value, answers: &[NamedAnswer], note: &str, by: Option<&SessionId>) -> &'static str {
    if let Some(chat) = by {
        body["replied_by"] = json!(Link::Session(chat.clone()).to_string());
    }
    body["answers"] = answers_json(answers);
    if !note.is_empty() {
        body["note"] = json!(note);
    }
    if answers.iter().any(NamedAnswer::answered) { "answered" } else { "replied" }
}

fn previous_response(revision: protocol::model::RevisionNumber, response: &ResponseSummary) -> Value {
    let mut previous = match response {
        ResponseSummary::Chose { chosen, note, .. } => {
            let answers = chosen.iter().cloned().map(NamedAnswer::Chosen).collect::<Vec<_>>();
            json!({"kind":"answered","note":note,"answers":answers_json(&answers)})
        }
        ResponseSummary::Replied { answers, note, by, .. } => {
            let mut body = json!({});
            let kind = reply_fields(&mut body, answers, note, by.as_ref());
            body["kind"] = json!(kind);
            body
        }
        ResponseSummary::AnotherRound { note, .. } => json!({"kind":"another_round","note":note}),
        ResponseSummary::Unknown => json!({"kind":"unknown"}),
    };
    previous["revision"] = json!(revision);
    previous
}

fn question(at: usize, q: &ProposalQuestion) -> Value {
    let options: Vec<_> = q
        .places()
        .filter_map(|i| q.named(i))
        .map(|(letter, o)| {
            json!({
                "letter":letter,"label":o.label,"description":o.description,"body":o.body
            })
        })
        .collect();
    let mut item = json!({"number":at+1,"header":q.header,"question":q.text,"options":options});
    if !q.details.is_empty() {
        item["details"] = json!(q.details);
    }
    if let Some(recommendation) = &q.recommended
        && let Some(letter) = q.letter(recommendation.option)
    {
        item["recommended"] = json!(letter);
        item["why"] = json!(recommendation.why);
    }
    item
}
