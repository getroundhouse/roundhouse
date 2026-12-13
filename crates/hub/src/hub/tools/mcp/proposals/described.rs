//! Only the selected revision is expanded. Always say which is newest, since a response can cross a revision.
use protocol::link::Link;
use protocol::model::{Proposal, ProposalQuestion, ProposalRevision, Proposed, ResponseSummary, RevisionStanding};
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

pub(super) fn describe(p: &Proposal, revision: Option<&ProposalRevision>) -> Value {
    let current = revision.unwrap_or(&p.current);
    let newest = current.number == p.current.number;
    let mut body = if newest {
        receipt(p)
    } else {
        json!({"proposal":Link::Proposal(p.id.clone()).to_string(),"revision":current.number,"title":current.proposed.title})
    };
    body["newest_revision"] = json!(p.current.number);
    details(&mut body, &current.proposed, &current.changed);
    let standing = if newest { p.standing() } else { current.standing() };
    body["status"] = json!(match standing {
        RevisionStanding::Waiting if newest => "waiting",
        RevisionStanding::Waiting => "superseded",
        RevisionStanding::Responded => "responded",
        RevisionStanding::AnotherRound(round) => {
            body["note"] = json!(round.note);
            "another_round"
        }
        RevisionStanding::Withdrawn(w) => {
            body["why"] = json!(w.why);
            "withdrawn"
        }
        RevisionStanding::Chose(choice) => {
            body["answers"] = json!(current.chosen().unwrap_or_default());
            if !choice.note.is_empty() {
                body["note"] = json!(choice.note);
            }
            "answered"
        }
    });
    body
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
    body["questions"] = Value::Array(proposed.questions.iter().map(question).collect());
}

fn previous_response(revision: protocol::model::RevisionNumber, response: &ResponseSummary) -> Value {
    let mut previous = match response {
        ResponseSummary::Chose { chosen, note, .. } => json!({"kind":"answered","note":note,
                "answers":chosen.iter().map(|a|format!("{} — {}, {}",a.header,a.letter,a.label)).collect::<Vec<_>>()}),
        ResponseSummary::AnotherRound { note, .. } => json!({"kind":"another_round","note":note}),
        ResponseSummary::Unknown => json!({"kind":"unknown"}),
    };
    previous["revision"] = json!(revision);
    previous
}

fn question(q: &ProposalQuestion) -> Value {
    let options: Vec<_> = q
        .places()
        .filter_map(|i| q.named(i))
        .map(|(letter, o)| {
            json!({
                "letter":letter,"label":o.label,"description":o.description,"body":o.body
            })
        })
        .collect();
    let mut item = json!({"header":q.header,"question":q.text,"options":options});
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
