use protocol::capability::Capabilities;
use protocol::capability::context::Keeping;
use protocol::client::{ApiError, ErrorCode};
use protocol::event::EventBody;
use protocol::model::{ClientMessageId, QueueIntent, QueuedCompaction, QueuedPrompt, Seq, SessionStatus};
use protocol::prompt::{Prompt, PromptFrom};
use tokio::sync::oneshot;

use super::super::conversation::Sending;
use super::super::queue::IfOneIsQueued;
use super::super::{LiveSession, LiveState, Origin};
use crate::hub::Hub;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in super::super) enum Unable {
    /// On a turn, or with a prompt it hasn't taken.
    Busy,
    /// It hasn't had a turn, so there's nothing to compact.
    NothingYet,
}

impl Unable {
    pub(in super::super) fn error(self) -> ApiError {
        let why = match self {
            Unable::Busy => "the agent can't compact until it's done with its turn",
            Unable::NothingYet => "there's nothing to compact until the agent has had a turn",
        };
        ApiError::new(ErrorCode::Conflict, why)
    }
}

pub(in super::super) enum Asked {
    Recorded { seq: Seq, duplicate: bool },
    Unable(Unable),
}

impl LiveSession {
    /// The hub names one it queues without a `client_msg_id`.
    pub(super) async fn handle_compact(
        &self,
        client_msg_id: Option<ClientMessageId>,
        keeping: Option<String>,
        reply: oneshot::Sender<Result<(), ApiError>>,
    ) {
        let hub = match self.hub() {
            Ok(hub) => hub,
            Err(e) => {
                let _ = reply.send(Err(e));
                return;
            }
        };
        let said = keeping.as_deref().and_then(said);
        let compaction = QueuedCompaction { keeping: to_keep(said.as_deref(), self.available_claims(&hub).as_ref()) };
        let asked = self.ask_to_compact(&hub, client_msg_id.clone(), &compaction, Sending::Sent { device: None }).await;
        match asked {
            Ok(Asked::Recorded { seq, duplicate }) => {
                let _ = reply.send(Ok(()));
                if !duplicate {
                    self.hand_over_line(seq).await;
                }
            }
            Ok(Asked::Unable(Unable::Busy)) => {
                let text =
                    compaction.keeping.as_ref().map_or_else(|| "/compact".to_string(), |k| format!("/compact {k}"));
                let queued = QueuedPrompt {
                    intent: Some(QueueIntent::PERSON),
                    client_msg_id: client_msg_id.unwrap_or_else(|| uuid::Uuid::new_v4().to_string().into()),
                    prompt: Prompt::new(text),
                    from: PromptFrom::Person,
                    compaction: Some(compaction),
                };
                let _ = reply.send(self.queue_compaction(queued, IfOneIsQueued::Leave).await.map(drop));
            }
            Ok(Asked::Unable(why)) => {
                let _ = reply.send(Err(why.error()));
            }
            Err(e) => {
                let _ = reply.send(Err(e));
            }
        }
    }

    /// Records a `CompactionAsked` unless the agent can't compact now, under the lock everything is recorded under, so
    /// a prompt can't slip in between. One recorded already under `client_msg_id` is returned as a duplicate, so a
    /// request sent again isn't queued once its first has made the agent busy.
    pub(in super::super) async fn ask_to_compact(
        &self,
        hub: &Hub,
        client_msg_id: Option<ClientMessageId>,
        compaction: &QueuedCompaction,
        sending: Sending<'_>,
    ) -> Result<Asked, ApiError> {
        self.can_be_asked(hub).await?;
        let asked =
            EventBody::CompactionAsked { client_msg_id: client_msg_id.clone(), keeping: compaction.keeping.clone() };
        let mut unable = None;
        let refused = |state: &LiveState| {
            if let Some(refused) = sending.refusal(state) {
                return Some(refused);
            }
            unable = unable_to_compact(state);
            unable.map(Unable::error)
        };
        let recorded = self.record_unless(Origin::Hub, asked, None, refused).await;
        match (recorded, unable) {
            (Ok((event, duplicate)), _) => Ok(Asked::Recorded { seq: event.seq, duplicate }),
            (Err(_), Some(why)) => {
                let Some(client_msg_id) = client_msg_id else { return Ok(Asked::Unable(why)) };
                let id = self.id.clone();
                let sent = hub.blocking(move |store| store.sent_at(&id, &client_msg_id)).await?;
                Ok(sent.map_or(Asked::Unable(why), |seq| Asked::Recorded { seq, duplicate: true }))
            }
            (Err(e), None) => Err(e),
        }
    }

    pub(in super::super) fn unable_to_compact(&self) -> Option<Unable> {
        unable_to_compact(&self.state.lock())
    }
}

fn unable_to_compact(state: &LiveState) -> Option<Unable> {
    unable(state.progress.status, state.progress.queue.idle_is_stale(), state.agent_opened)
}

/// The agent would only compact once its turn is done, which may be long after it was wanted, so a busy one waits.
fn unable(status: SessionStatus, untaken: bool, opened: bool) -> Option<Unable> {
    if status.in_turn() || untaken {
        Some(Unable::Busy)
    } else if !opened {
        Some(Unable::NothingYet)
    } else {
        None
    }
}

/// `Some` when the person typed `/compact` with no files, to an agent that compacts when asked. One said out loud is a
/// prompt, since it was talked, not typed.
pub(in super::super) fn read_as_compaction<F>(
    prompt: &Prompt<F>,
    from: &PromptFrom,
    claims: Option<&Capabilities>,
) -> Option<QueuedCompaction> {
    claims?.context.compaction.as_ref()?;
    if !from.is_person() || !prompt.files.is_empty() || prompt.spoken {
        return None;
    }
    let rest = after_compact(&prompt.text)?;
    Some(QueuedCompaction { keeping: to_keep(said(rest).as_deref(), claims) })
}

/// What follows `/compact`, empty for a bare one.
fn after_compact(text: &str) -> Option<&str> {
    let rest = text.trim().strip_prefix("/compact")?;
    (rest.is_empty() || rest.starts_with(char::is_whitespace)).then(|| rest.trim())
}

/// One that doesn't read it, such as Codex, is sent nothing to keep, and the request records none, rather than its
/// being refused.
fn to_keep(keeping: Option<&str>, claims: Option<&Capabilities>) -> Option<String> {
    let reads = claims.and_then(|claims| claims.context.compaction.as_ref());
    keeping.filter(|_| reads.is_some_and(|compaction| compaction.keeping == Keeping::Read)).map(str::to_string)
}

/// Trims `keeping`, or returns `None` if nothing is left, so nothing but space is the same as saying nothing.
fn said(keeping: &str) -> Option<String> {
    let keeping = keeping.trim();
    (!keeping.is_empty()).then(|| keeping.to_string())
}

#[cfg(test)]
mod tests {
    use protocol::capability::context::Compaction;
    use protocol::model::{QueuedCompaction, SessionStatus};
    use protocol::prompt::{Prompt, PromptFrom};

    use super::{Capabilities, Keeping, Unable, after_compact, read_as_compaction, said, to_keep, unable};

    fn compacts(keeping: Keeping) -> Capabilities {
        let mut claims = Capabilities::default();
        claims.context.compaction = Some(Compaction { keeping });
        claims
    }

    #[test]
    fn what_to_keep_is_its_words_and_only_space_is_nothing() {
        assert_eq!(said("  Keep the API design\n").as_deref(), Some("Keep the API design"));
        assert_eq!((said(""), said(" \n ")), (None, None));
    }

    #[test]
    fn what_to_keep_goes_only_to_an_agent_that_reads_it() {
        let kept = |claims: &Capabilities| to_keep(Some("Keep the API design"), Some(claims));

        assert_eq!(kept(&compacts(Keeping::Read)).as_deref(), Some("Keep the API design"));
        assert_eq!(kept(&compacts(Keeping::Ignored)), None, "as Codex doesn't");
        assert_eq!(kept(&compacts(Keeping::Unknown)), None, "from a newer peer");
        assert_eq!(kept(&Capabilities::default()), None);
    }

    #[test]
    fn only_what_is_compact_asks_and_what_follows_it_is_what_to_keep() {
        assert_eq!(after_compact("/compact"), Some(""));
        assert_eq!(after_compact("  /compact  \n"), Some(""), "around it, it's still bare");
        assert_eq!(after_compact("/compact Keep the API design"), Some("Keep the API design"));
        assert_eq!(after_compact("/compact\nKeep the API design"), Some("Keep the API design"));
        assert_eq!(after_compact("/compactly"), None, "another word");
        assert_eq!(after_compact("Please /compact"), None, "said in passing");
    }

    #[test]
    fn a_compaction_is_a_compact_the_person_typed_with_no_files_for_an_agent_that_compacts_when_asked() {
        let claims = compacts(Keeping::Read);
        let read = |prompt: &Prompt<u8>, from: &PromptFrom| read_as_compaction(prompt, from, Some(&claims));
        let person = PromptFrom::Person;
        let keeping = |words: &str| Some(QueuedCompaction { keeping: Some(words.into()) });

        assert_eq!(read(&Prompt::new("/compact The API"), &person), keeping("The API"));
        assert_eq!(read(&Prompt::new(" /compact "), &person), Some(QueuedCompaction { keeping: None }));
        assert_eq!(read(&Prompt::new("Compact it"), &person), None);
        assert_eq!(read(&Prompt::carrying("/compact", vec![1]), &person), None, "it carries a file");
        assert_eq!(read(&Prompt::new("/compact").said_out_loud(), &person), None, "it was said out loud");
        assert_eq!(read(&Prompt::new("/compact"), &PromptFrom::Unknown), None, "the hub wrote it");
        let ignored =
            read_as_compaction(&Prompt::<u8>::new("/compact The API"), &person, Some(&compacts(Keeping::Ignored)));
        assert_eq!(ignored, Some(QueuedCompaction { keeping: None }), "as Codex doesn't read what to keep");
        assert_eq!(read_as_compaction(&Prompt::<u8>::new("/compact"), &person, Some(&Capabilities::default())), None);
        assert_eq!(read_as_compaction(&Prompt::<u8>::new("/compact"), &person, None), None, "nothing says it does");
    }

    #[test]
    fn an_agent_on_a_turn_or_with_a_prompt_on_its_way_compacts_later_and_one_with_no_conversation_never() {
        let busy = |status, untaken| unable(status, untaken, true) == Some(Unable::Busy);

        assert!(busy(SessionStatus::Running, false) && busy(SessionStatus::WaitingApproval, false));
        assert!(busy(SessionStatus::Idle, true), "a prompt it hasn't taken yet");
        assert_eq!(unable(SessionStatus::Idle, false, true), None);
        assert_eq!(unable(SessionStatus::Interrupted, false, true), None);
        assert_eq!(unable(SessionStatus::Background, false, true), None, "work in the background isn't a turn");
        assert_eq!(unable(SessionStatus::Idle, false, false), Some(Unable::NothingYet), "no conversation yet");
        assert!(
            busy(SessionStatus::Running, false) && unable(SessionStatus::Running, false, false) == Some(Unable::Busy)
        );
    }
}
