use protocol::capability::turns::OwnTurn;
use protocol::client::{ApiError, ErrorCode};
use protocol::event::{ContentBlock, EventBody, SessionEvent, TurnOutcome};
use protocol::model::Session;
use protocol::worker::reads::{
    MOST_TURNS, OwnReason, PartContent, PartRead, ReadTranscript, TARGET_ANSWER_BYTES, TranscriptRead, TurnEnd,
    TurnRead,
};

use crate::hub::Hub;
use crate::store::{AgentLog, Store, StoreError};

impl Hub {
    pub(in crate::hub::tools) async fn agent_transcript(
        &self,
        caller: &Session,
        ask: ReadTranscript,
    ) -> Result<TranscriptRead, ApiError> {
        if !(1..=MOST_TURNS).contains(&ask.turns) || ask.before.is_some_and(|n| n.get() == 0) {
            return Err(ApiError::new(ErrorCode::InvalidRequest, "Invalid transcript window."));
        }
        let chat = self.target_chat(caller, ask.chat.clone()).await?;
        self.blocking(move |store| read(store, chat, &ask)).await
    }
}

struct Window {
    turns: Vec<TurnRead>,
    bytes: usize,
    earlier: bool,
    /// Only the final passage can be a duplicate of the reply.
    reply: Option<String>,
    tail: TurnEnd,
}

fn read(store: &Store, chat: Session, ask: &ReadTranscript) -> Result<TranscriptRead, StoreError> {
    let later = ask.before.map(|seq| store.end_beyond(&ask.chat, seq)).transpose()?.flatten();
    let tail = if later.is_some() { TurnEnd::AfterWindow } else { TurnEnd::NotRecorded };
    let reply = later.and_then(|end| end.adjacent_reply);
    let mut window = Window { turns: Vec::new(), bytes: 0, earlier: false, tail, reply };
    let log = AgentLog::Transcript { before: ask.before };
    store.visit_agent_log(&ask.chat, log, |event| window.add(event, ask))?;
    for turn in &mut window.turns {
        turn.parts.reverse();
    }
    window.turns.reverse();
    Ok(TranscriptRead { chat: ask.chat.clone(), title: chat.title, turns: window.turns, earlier: window.earlier })
}

impl Window {
    fn passage(&mut self, blocks: Vec<ContentBlock>, seq: protocol::model::Seq, passages: bool) -> Option<String> {
        let text = blocks
            .into_iter()
            .filter_map(|b| if let ContentBlock::Text { text, .. } = b { Some(text) } else { None })
            .collect::<Vec<_>>()
            .join("\n");
        if text.is_empty() {
            return None;
        }
        if self.reply.take().is_some_and(|reply| reply == text) {
            // Adjacent copies share one position. Never cross an intervening prompt to move the cursor.
            if let Some(t) = self.turns.last_mut()
                && let [part] = t.parts.as_mut_slice()
                && matches!(part.content, PartContent::Reply { .. })
            {
                part.seq = seq;
            }
            return None;
        }
        let ended = self.turns.last().is_some_and(|t| !matches!(t.end, TurnEnd::AfterWindow | TurnEnd::NotRecorded));
        (passages || !ended).then_some(text)
    }

    fn add(&mut self, event: SessionEvent, ask: &ReadTranscript) -> bool {
        let at_ms = event.ts_ms;
        let seq = event.seq;
        let mut end = None;
        #[expect(
            clippy::wildcard_enum_match_arm,
            reason = "only these events are conversation, even if the log gains a new kind"
        )]
        let content = match event.body {
            EventBody::TurnEnded { outcome, only_compacted: false, result, errors, .. } => {
                end = Some(turn_end(outcome));
                self.reply = result.filter(|r| !r.is_empty());
                self.reply
                    .clone()
                    .map(|text| PartContent::Reply { text })
                    .or_else(|| (!errors.is_empty()).then(|| PartContent::TurnError { text: errors.join("\n") }))
            }
            EventBody::Assistant { subagent: None, blocks, .. } => {
                let Some(text) = self.passage(blocks, seq, ask.passages) else { return true };
                Some(PartContent::Passage { text })
            }
            EventBody::UserPrompt { prompt, from, .. } => Some(PartContent::Prompt {
                from,
                text: prompt.text,
                files: prompt.files.into_iter().map(|f| f.name).collect(),
            }),
            EventBody::OwnTurn(why) => Some(own(why)),
            EventBody::RequestFailed { subagent: None, failure, .. } => {
                Some(PartContent::RequestFailed { text: failure.message })
            }
            _ => return true,
        };
        let starting = end.is_some() || self.turns.is_empty();
        if (starting && self.turns.len() >= usize::try_from(ask.turns).unwrap_or(1))
            || self.bytes >= TARGET_ANSWER_BYTES
        {
            // When a second turn is only partly read, leave the whole turn for the next call.
            if !starting && self.turns.len() > 1 {
                self.turns.pop();
            }
            self.earlier = true;
            return false;
        }
        if starting {
            self.turns.push(TurnRead {
                end: end.unwrap_or(self.tail),
                end_seq: end.map(|_| seq),
                ended_at_ms: end.and_then(|_| content.is_none().then_some(at_ms)),
                parts: Vec::new(),
            });
        }
        if let (Some(content), Some(turn)) = (content, self.turns.last_mut()) {
            let part = PartRead { seq, at_ms, content };
            self.bytes += serde_json::to_vec(&part).map_or(TARGET_ANSWER_BYTES, |b| b.len());
            turn.parts.push(part);
        }
        true
    }
}

fn own(why: OwnTurn) -> PartContent {
    let mut tasks = Vec::new();
    let reason = match why {
        OwnTurn::TaskEnded { ended } => {
            tasks = ended.into_iter().map(|t| t.task.kind).collect();
            OwnReason::TaskEnded
        }
        OwnTurn::Scheduled => OwnReason::Scheduled,
        OwnTurn::Goal => OwnReason::Goal,
        OwnTurn::SubagentMessage => OwnReason::SubagentMessage,
        OwnTurn::AfterCompaction => OwnReason::AfterCompaction,
        OwnTurn::ServerFailed => OwnReason::ServerFailed,
        OwnTurn::Unknown => OwnReason::Unknown,
    };
    PartContent::OwnTurn { reason, tasks }
}

fn turn_end(outcome: TurnOutcome) -> TurnEnd {
    match outcome {
        TurnOutcome::Success => TurnEnd::Success,
        TurnOutcome::Cancelled => TurnEnd::Cancelled,
        TurnOutcome::Error => TurnEnd::Error,
        TurnOutcome::Unknown => TurnEnd::Unknown,
    }
}
