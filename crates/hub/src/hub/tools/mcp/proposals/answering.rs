use std::num::NonZeroUsize;

use protocol::client::{ApiError, ErrorCode};
use protocol::link::Link;
use protocol::model::{
    MAX_QUESTIONS, OptionLetter, ProposalPart, ProposalResponse, Proposed, Response, RevisionNumber,
};
use protocol::worker::ReadProposal;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::super::schema::{link, object, positive, text};
use super::super::{Caller, call_of, messages};
use super::{input, output};
use crate::hub::new_id;
use crate::store::operations::Saved;

pub(in crate::hub::tools::mcp) const ANSWER: &str = "answer_chat_proposal";

pub(super) fn definition() -> Value {
    let choice = object(&["question", "letter"], json!({"question":positive(),"letter":output::letter()}));
    let written = object(&["question", "text"], json!({"question":positive(),"text":text()}));
    let mut input = object(
        &["proposal", "revision"],
        json!({
            "proposal":link("proposal"),"revision":positive(),
            "answers":{"type":"array","maxItems":MAX_QUESTIONS,"items":{"oneOf":[choice,written]}},
            "note":text()
        }),
    );
    input["if"] = json!({"not":{"required":["note"]}});
    input["then"] = json!({"required":["answers"],"properties":{"answers":{"minItems":1}}});
    let output = object(
        &["proposal", "chat", "workspace", "revision", "title", "question_count", "answer_count", "with_note"],
        json!({
            "proposal":link("proposal"),"chat":link("chat"),"workspace":link("workspace"),
            "revision":positive(),"title":text(),"question_count":positive(),
            "answer_count":{"type":"integer","minimum":0},"with_note":{"type":"boolean"},
            "letter":output::letter(),"label":text()
        }),
    );
    json!({
        "name":ANSWER, "title":"Answer another chat’s proposal",
        "description":"Reply to the current revision of a proposal in another open chat on this hub. Use \
            get_proposal for its revision, question numbers and option letters. Each answer takes a question number \
            and either letter or text. Omitted questions stay undecided. A note applies to the whole proposal. \
            Even a note alone uses the one reply for that revision. Success means the hub recorded the reply. \
            The agent may read it later.",
        "inputSchema":input,"outputSchema":output,
        "annotations":{"readOnlyHint":false,"destructiveHint":false,"idempotentHint":false,"openWorldHint":false}
    })
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Reply {
    proposal: String,
    revision: RevisionNumber,
    #[serde(default)]
    answers: Vec<Part>,
    #[serde(default)]
    note: String,
}

#[derive(Deserialize, Serialize)]
#[serde(untagged, deny_unknown_fields)]
enum Part {
    Choose { question: NonZeroUsize, letter: OptionLetter },
    Write { question: NonZeroUsize, text: String },
}

fn invalid(message: impl Into<String>) -> ApiError {
    ApiError::new(ErrorCode::InvalidRequest, message.into())
}

impl Reply {
    fn parts(&self, proposed: &Proposed) -> Result<Vec<ProposalPart>, ApiError> {
        let mut parts = vec![ProposalPart::Undecided; proposed.questions.len()];
        for part in &self.answers {
            let (Part::Choose { question, .. } | Part::Write { question, .. }) = part;
            let at = question.get() - 1;
            let Some(answer) = parts.get_mut(at) else {
                return Err(invalid(format!("There is no question {question}.")));
            };
            if answer.answered() {
                return Err(invalid(format!("Give one answer for question {question}.")));
            }
            *answer = match part {
                Part::Choose { letter, .. } => {
                    let place = proposed.questions[at]
                        .place_of(*letter)
                        .ok_or_else(|| invalid(format!("Question {question} has no option {letter}.")))?;
                    ProposalPart::Chosen { place }
                }
                Part::Write { text, .. } => ProposalPart::Written { text: text.trim().to_owned() },
            };
        }
        Ok(parts)
    }
}

pub(in crate::hub::tools::mcp) async fn answer(
    caller: &Caller<'_>,
    params: &Map<String, Value>,
) -> Result<Value, ApiError> {
    let args: Reply = messages::args(params)?;
    let id = input::proposal_id(&args.proposal).map_err(invalid)?;
    let revision = args.revision;
    if revision.0 == 0 {
        return Err(invalid("Give a positive revision number."));
    }
    // A retry still describes the same questions after a later revision or a retraction from the queue.
    let read = ReadProposal { id: id.clone(), revision: Some(revision) };
    let (record, _) = caller.hub.read_proposal_revision(caller.session.id.clone(), read).await?;
    let proposed = &record.revision.as_deref().unwrap_or(&record.proposal.current).proposed;
    let answers = args.parts(proposed)?;
    let mut receipt = json!({
        "workspace":Link::Workspace(record.proposal.workspace_id.clone()).to_string(),
        "chat":Link::Session(record.proposal.session_id.clone()).to_string(),
        "proposal":Link::Proposal(id).to_string(),"revision":revision,"title":proposed.title,
        "question_count":answers.len(),"answer_count":args.answers.len(),"with_note":!args.note.trim().is_empty()});
    if let [ProposalPart::Chosen { place }] = answers.as_slice()
        && let Some((letter, option)) = proposed.questions[0].named(*place)
    {
        receipt["letter"] = json!(letter);
        receipt["label"] = json!(option.label);
    }
    caller
        .write_chat(ANSWER, call_of(params).as_ref(), args, async |args, operation| {
            messages::target(caller, &record.proposal.session_id).await?;
            let response = Response::Replied(ProposalResponse {
                by: Some(caller.session.id.clone()),
                answers,
                note: args.note.trim().to_owned(),
                at_ms: caller.hub.now_ms(),
            });
            let kept =
                operation.run(caller.hub.record_response(record.proposal, revision, response, new_id().into())).await?;
            Ok(Saved::Proposal(kept.id))
        })
        .await?;
    Ok(receipt)
}
