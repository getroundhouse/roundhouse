use protocol::model::{PromptDrop, QueueOrigin, SessionId};
use protocol::prompt::PromptFrom;
use protocol::worker::sessions::PromptFailure;
use rusqlite::Transaction;

use super::super::drafts::let_go;
use super::super::proposals::take_back_answer_on;
use super::super::starts::{StartEnded, prompt_ended_on};
use super::super::{Judged, StoreError};
use crate::scheduling::{Attempt, Disposition, Ending, PromptRecord};

/// Follows up a prompt that has just left the queue, once its disposition is written. `why` says why its agent never
/// got it, if it didn't. One withdrawn while its delivery is unknown is followed up once that's known.
///
/// A chat's question isn't, since the prompt's entries in the log close and reopen it.
pub(in super::super) fn settled_on(
    tx: &Transaction<'_>,
    chat: &SessionId,
    prompt: &PromptRecord,
    why: PromptDrop,
    at_ms: i64,
) -> Result<Judged, StoreError> {
    let Some(ended) = ended(&prompt.disposition, why) else { return Ok(Judged::default()) };
    // The person answers again only if the agent can't have the answer already.
    let undelivered = matches!(ended, StartEnded::Dropped(why) if why != PromptDrop::Unconfirmed);
    let mut judged = prompt_ended_on(tx, chat, &prompt.id, ended, at_ms)?;
    if undelivered && let PromptFrom::ProposalResponse { proposal, revision, .. } = &prompt.from {
        judged.proposals.push(take_back_answer_on(tx, proposal, *revision)?);
    }
    // A chat keeps its own files for its composer. Those another chat brought are copies. The log still shows the
    // files of a prompt it has.
    if undelivered && prompt.logged.is_none() && prompt.origin == QueueOrigin::Chat {
        let mut let_go_of = Vec::new();
        for file in &prompt.prompt.files {
            if let_go(tx, chat, &file.id)? {
                let_go_of.push(file.id.clone());
            }
        }
        if !let_go_of.is_empty() {
            judged.files.chats.push((chat.clone(), let_go_of));
        }
    }
    Ok(judged)
}

fn ended(disposition: &Disposition, why: PromptDrop) -> Option<StartEnded> {
    match disposition {
        Disposition::Queued
        | Disposition::Pending
        | Disposition::Ended { how: Ending::Withdrawn(Attempt::Unknown) } => None,
        Disposition::Delivered | Disposition::Ended { how: Ending::Withdrawn(Attempt::Accepted) } => {
            Some(StartEnded::Taken)
        }
        Disposition::Ended {
            how:
                Ending::Failed(PromptFailure::Unconfirmed(_))
                | Ending::Withdrawn(Attempt::Failed(PromptFailure::Unconfirmed(_))),
        } => Some(StartEnded::Dropped(PromptDrop::Unconfirmed)),
        Disposition::Ended {
            how:
                Ending::Removed
                | Ending::Failed(PromptFailure::Rejected(_) | PromptFailure::Launch(_))
                | Ending::Withdrawn(
                    Attempt::NotDelivered | Attempt::Failed(PromptFailure::Rejected(_) | PromptFailure::Launch(_)),
                ),
        } => Some(StartEnded::Dropped(why)),
    }
}
