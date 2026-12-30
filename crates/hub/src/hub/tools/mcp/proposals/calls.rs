use protocol::client::{ApiError, ErrorCode};
use protocol::model::RevisionNumber;
use protocol::worker::{
    PROPOSE, ProposalRecord, Propose, REVISE_PROPOSAL as REVISE, ReadProposal, Revise, WITHDRAW_PROPOSAL as WITHDRAW,
    Withdraw,
};
use serde_json::{Map, Value, json};

use super::super::{Called, Caller, call_of, key_of};
use super::described::{describe, receipt};
use super::input::{proposal_id, proposed, revise_schema, revised, schema};
use super::{answering, media, output};
use crate::error::internal;
use crate::retries::Attempt;
use crate::store::operations::Saved;

pub(in crate::hub::tools::mcp) const GET: &str = "get_proposal";

/// *Unconfirmed:* the words.
const PROPOSE_DESCRIPTION: &str = "Asks the person to decide something too large for a question, as a proposal they \
    read in a separate tab in Roundhouse and answer when they're ready. Use it rather than asking in the chat, or \
    with a tool that asks questions, when an option needs more than a sentence to describe, or the person needs a \
    comparison, code or a picture to judge the options, such as choosing between architectures. Give it 1 to 4 \
    questions, each with 2 to 4 options, and each option a label, a one-line description and a body in \
    Markdown that says what it is and what it costs. Draw a diagram in Mermaid, in a code block whose language is \
    `mermaid`. To show another picture, such as a screenshot, or a video, such as a recording of a change at work, \
    save it in the worktree and point to it with a Markdown image: Roundhouse keeps a copy with the proposal, as the \
    file is when you propose. A video plays if it's a WebM in VP8 or VP9. Recommend one, and say why, \
    when you have a view. It returns at once. The reply arrives as a prompt that names the chat if another agent \
    replied. Read any written answers and the proposal note with \
    get_proposal for the revision named. Unanswered questions stay undecided. To change the proposal, revise it \
    rather than proposing again. Withdraw it with withdraw_proposal once it's obsolete or you won't use it, so it \
    doesn't wait for the person. Don't ask them the same in the chat, or wait or poll for the answer: carry on with \
    other work, or end your turn.";

/// *Unconfirmed:* the words.
const REVISE_DESCRIPTION: &str = "Writes a new revision of a proposal you made in this chat with the propose tool, \
    by its link, whether or not the person has answered the newest, such as when they asked for changes, you \
    learned something that changes the options, or they want to decide again what they answered. To change a proposal \
    of yours, revise it rather than proposing again, so the decision stays one proposal, whose revisions the person \
    reads in order. Write the whole proposal again, as you would to propose it, and say what changed since the \
    revision before. Give each option you keep the letter it had, where that makes sense, so the person names it as \
    they did: dropping B leaves C as C. The person reads the newest revision in its tab, and an answer to an earlier \
    one they hadn't sent is refused. It returns at once, as propose does.";

/// *Unconfirmed:* the words.
const WITHDRAW_DESCRIPTION: &str = "Withdraws a proposal you made in this chat with the propose tool, by its link, once \
    it's obsolete or you won't use it, such as when the person decided another way in the chat, or the work it was \
    for moved on, so it no longer waits for them. Withdraw every proposal of yours that won't be answered, rather than \
    leave it waiting. Say why in a sentence, which the person reads in its tab. One that has received a reply can't be \
    withdrawn, and a withdrawn one can't be answered or revised: propose again instead.";

const GET_DESCRIPTION: &str = "Reads a proposal and its reply by link from any project on this hub. \
    replied_by links to the other chat when its agent replied. Each answer names its question by number and gives \
    either the choice or a written answer. The note applies to the whole proposal. A reply with only a note has no \
    answers. Read the named revision for the full reply, since previous_response is a preview. Omit revision for \
    the newest. Only the proposing chat sees undelivered_reply. It records a missed reply for reference only. \
    The question still needs a decision.";

pub(in crate::hub::tools::mcp) fn definitions() -> Vec<Value> {
    let get = json!({
        "type": "object",
        "properties": {
            "proposal": { "type": "string", "description": "The proposal's link." },
            "revision": { "type": "integer", "minimum": 1, "description": "Which revision to read. Leave it out for the newest." },
        },
        "required": ["proposal"],
        "additionalProperties": false,
    });
    let withdraw = json!({
        "type": "object",
        "properties": {
            "proposal": { "type": "string", "description": "The proposal's link." },
            "why": { "type": "string", "description": "Why it's withdrawn, in a sentence, which the person reads in its tab." },
        },
        "required": ["proposal", "why"],
        "additionalProperties": false,
    });
    vec![
        json!({
            "name": PROPOSE,
            "outputSchema":output::receipt(),
            "title": "Propose",
            "description": PROPOSE_DESCRIPTION,
            "inputSchema": schema(),
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": false, "openWorldHint": false },
        }),
        json!({
            "name": REVISE,
            "outputSchema":output::receipt(),
            "title": "Revise a proposal",
            "description": REVISE_DESCRIPTION,
            "inputSchema": revise_schema(),
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": false, "openWorldHint": false },
        }),
        json!({
            "name": WITHDRAW,
            "outputSchema":output::receipt(),
            "title": "Withdraw a proposal",
            "description": WITHDRAW_DESCRIPTION,
            "inputSchema": withdraw,
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false },
        }),
        json!({
            "name": GET,
            "outputSchema":output::detail(),
            "title": "Get a proposal",
            "description": GET_DESCRIPTION,
            "inputSchema": get,
            "annotations": { "readOnlyHint": true, "openWorldHint": false },
        }),
        answering::definition(),
    ]
}

/// Keyed by the agent's call when its CLI names it, so a hub asked again makes it once, and carrying the images it
/// points to in its worktree, as they are now.
pub(in crate::hub::tools::mcp) async fn propose(caller: &Caller<'_>, params: &Map<String, Value>) -> Called {
    let proposed = match proposed(params) {
        Ok(proposed) => proposed,
        Err(problem) => return Called::error("invalid_input", &problem),
    };
    let call = call_of(params);
    let key = key_of(call.as_ref(), &caller.key);
    let input = (&proposed, &call);
    let attempt = match caller.attempt(&caller.hub.proposal_writes, "propose", &key, &input) {
        Ok(attempt) => attempt,
        Err(e) => return refused(&e),
    };
    let write = async {
        let (images, attachments) = media::collect(caller, &proposed).await?;
        let asked = Propose { proposed, call, key, images, attachments };
        caller.hub.propose(&caller.chat.workspace_id, caller.chat.chat_id.clone(), asked).await
    };
    written(caller, attempt, write).await
}

/// Keyed, and carrying images, as `propose` is. Its reply says when the person had responded to the revision before,
/// since the prompt that says so may not have reached the agent yet.
pub(in crate::hub::tools::mcp) async fn revise(caller: &Caller<'_>, params: &Map<String, Value>) -> Called {
    let (id, changed, proposed) = match revised(params) {
        Ok(revised) => revised,
        Err(problem) => return Called::error("invalid_input", &problem),
    };
    let call = call_of(params);
    let key = key_of(call.as_ref(), &caller.key);
    let input = (&id, &proposed, &changed, &call);
    let attempt = match caller.attempt(&caller.hub.proposal_writes, "revise", &key, &input) {
        Ok(attempt) => attempt,
        Err(e) => return refused(&e),
    };
    let write = async {
        let (images, attachments) = media::collect(caller, &proposed).await?;
        let asked = Revise { id, proposed, changed, call, key, images, attachments };
        caller.hub.revise(&caller.chat.chat_id, asked).await
    };
    written(caller, attempt, write).await
}

/// A repeat answers with the proposal as it is now.
async fn written(
    caller: &Caller<'_>,
    attempt: Attempt<'_, ProposalRecord>,
    write: impl Future<Output = Result<ProposalRecord, ApiError>>,
) -> Called {
    let replay = async |saved| {
        let Saved::Proposal(id) = saved else { return Err(internal("another call's receipt")) };
        let proposal = caller.hub.blocking(move |store| store.get_proposal(&id)).await?;
        Ok(ProposalRecord { proposal, revision: None })
    };
    match caller.commit(attempt, async |operation| operation.run(write).await, replay).await {
        Ok(ProposalRecord { proposal, .. }) => sent(&proposal),
        Err(e) => refused(&e),
    }
}

fn sent(p: &protocol::model::Proposal) -> Called {
    let mut body = receipt(p);
    body["message"] =
        json!("The person's answer comes as a prompt. Carry on with other work or end your turn without polling.");
    Called::record(body)
}

fn refused(e: &ApiError) -> Called {
    if e.code == ErrorCode::NotFound {
        return Called::error("not_found", "No such proposal or revision is available to this chat.");
    }
    Called::error("refused", &e.message)
}

/// Keyed by nothing, since withdrawing again leaves it as it was.
pub(in crate::hub::tools::mcp) async fn withdraw(caller: &Caller<'_>, params: &Map<String, Value>) -> Called {
    let arguments = params.get("arguments");
    let read = |name: &str| arguments.and_then(|args| args.get(name)).and_then(Value::as_str).map(str::trim);
    let id = match proposal_id(read("proposal").unwrap_or_default()) {
        Ok(id) => id,
        Err(e) => return Called::error("invalid_link", &e),
    };
    let Some(why) = read("why").filter(|why| !why.is_empty()) else {
        return Called::error("invalid_input", "Say why you're withdrawing it, in a sentence the person reads.");
    };
    let asked = Withdraw { id, why: why.to_string(), call: call_of(params) };
    match caller.hub.withdraw(&caller.chat.chat_id, asked).await {
        Ok(ProposalRecord { proposal, .. }) => {
            let mut body = receipt(&proposal);
            body["withdrawn"] = json!(true);
            Called::record(body)
        }
        Err(e) => refused(&e),
    }
}

pub(in crate::hub::tools::mcp) async fn get(caller: &Caller<'_>, params: &Map<String, Value>) -> Called {
    let id = params.get("arguments").and_then(|args| args.get("proposal")).and_then(Value::as_str);
    let id = match proposal_id(id.unwrap_or_default()) {
        Ok(id) => id,
        Err(e) => return Called::error("invalid_link", &e),
    };
    let revision = match params.get("arguments").and_then(|args| args.get("revision")) {
        None => None,
        Some(v) => match v.as_u64().and_then(|n| u32::try_from(n).ok()).filter(|n| *n > 0) {
            Some(n) => Some(RevisionNumber(n)),
            None => return Called::error("invalid_input", "Give a positive revision number."),
        },
    };
    match caller.hub.read_proposal_revision(caller.chat.chat_id.clone(), ReadProposal { id, revision }).await {
        Ok((ProposalRecord { proposal, revision }, missed)) => {
            Called::record(describe(&proposal, revision.as_deref(), missed.as_ref()))
        }
        Err(e) => refused(&e),
    }
}
