use protocol::event::EventBody;
use protocol::model::{Place, Seq};
use protocol::prompt::PromptFrom;
use protocol::worker::reads::{MessageKind, Speaker};
use rusqlite::Row;

use crate::store::{ByColumn, columns, json_from, seq_of};

columns! {
    pub(super) struct MessageColumns { seq = "e.seq", at = "e.ts_ms", body = "e.body" }
}

pub(super) struct Message {
    pub seq: Seq,
    pub at_ms: i64,
    pub question: Option<(Seq, Place)>,
    pub kind: MessageKind,
    pub from: Speaker,
    pub text: String,
}

impl Message {
    /// A scan and an index lookup check the same text. In particular the assistant event
    /// just before a turn ends can repeat its result or contain tool calls.
    pub(super) fn read(row: &Row<'_>) -> rusqlite::Result<Option<Self>> {
        let c = MessageColumns::at(0);
        let body = json_from(c.body, row.borrowed_at(c.body)?.as_str().map_err(rusqlite::Error::from)?)?;
        let mut question = None;
        #[expect(clippy::wildcard_enum_match_arm, reason = "only prompts and completed replies are searchable")]
        let (kind, from, text) = match body {
            EventBody::UserPrompt { prompt, from, .. } => {
                let (kind, sender) = match from {
                    PromptFrom::Person => (MessageKind::Prompt, Speaker::Person),
                    PromptFrom::QuestionReply { asked, asked_at, reply, .. } => {
                        question = Some((asked, asked_at));
                        let speaker = if reply.by.is_some() { Speaker::Agent } else { Speaker::Person };
                        (MessageKind::Prompt, speaker)
                    }
                    PromptFrom::ProposalResponse { by, .. } => {
                        let speaker = if by.is_some() { Speaker::Agent } else { Speaker::Person };
                        (MessageKind::ProposalResponse, speaker)
                    }
                    PromptFrom::Session { .. } => (MessageKind::Prompt, Speaker::Agent),
                    PromptFrom::Follow { .. } | PromptFrom::FreshContext | PromptFrom::Unknown => return Ok(None),
                };
                (kind, sender, prompt.text)
            }
            EventBody::TurnEnded { only_compacted: false, result: Some(text), .. } => {
                (MessageKind::Reply, Speaker::Agent, text)
            }
            _ => return Ok(None),
        };
        Ok(Some(Self { question, seq: seq_of(row, c.seq)?, at_ms: row.at(c.at)?, kind, from, text }))
    }
}
