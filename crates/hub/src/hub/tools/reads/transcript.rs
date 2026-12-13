use protocol::capability::turns::OwnTurn;
use protocol::client::{ApiError, ErrorCode};
use protocol::event::{ContentBlock, EventBody, SessionEvent, TurnOutcome};
use protocol::model::{Seq, Session};
use protocol::worker::reads::{
    MOST_TURNS, OwnReason, PartContent, PartRead, ReadPrompts, ReadTranscript, TARGET_ANSWER_BYTES, TranscriptRead,
    TranscriptWindow, TurnEnd, TurnRead,
};

use crate::hub::Hub;
use crate::store::{AgentLog, Store, StoreError};

impl Hub {
    pub(in crate::hub::tools) async fn agent_transcript(
        &self,
        caller: &Session,
        ask: ReadTranscript,
    ) -> Result<TranscriptRead, ApiError> {
        self.read_window(caller, ask.window, Selection::Conversation { passages: ask.passages }).await
    }

    pub(in crate::hub::tools) async fn agent_prompts(
        &self,
        caller: &Session,
        ask: ReadPrompts,
    ) -> Result<TranscriptRead, ApiError> {
        self.read_window(caller, ask.0, Selection::Prompts).await
    }

    async fn read_window(
        &self,
        caller: &Session,
        ask: TranscriptWindow,
        selection: Selection,
    ) -> Result<TranscriptRead, ApiError> {
        if !(1..=MOST_TURNS).contains(&ask.turns) || ask.before.is_some_and(|n| n.get() == 0) {
            return Err(ApiError::new(ErrorCode::InvalidRequest, "Invalid transcript window."));
        }
        let chat = self.target_chat(caller, ask.chat).await?;
        self.blocking(move |store| read(store, chat, ask.before, ask.turns, selection)).await
    }
}

#[derive(Clone, Copy)]
enum Selection {
    Prompts,
    Conversation { passages: bool },
}

struct Window {
    turns: Vec<TurnRead>,
    limit: usize,
    bytes: usize,
    earlier: bool,
    /// Reading backwards, a turn boundary counts only when the turn has something to show.
    pending: Option<TurnRead>,
    /// Only the final passage can be a duplicate of the reply.
    reply: Option<String>,
}

fn read(
    store: &Store,
    chat: Session,
    before: Option<Seq>,
    turns: u32,
    selection: Selection,
) -> Result<TranscriptRead, StoreError> {
    let snapshot = chat.last_seq.next();
    let log = match selection {
        // A prompt newer than the chat's last_seq would fall outside its own context.
        Selection::Prompts => AgentLog::Prompts { before: before.map_or(snapshot, |seq| seq.min(snapshot)) },
        Selection::Conversation { .. } => AgentLog::Transcript { before },
    };
    let later = if before.is_some() { store.end_beyond(&chat.id, log)? } else { None };
    let tail = if later.is_some() { TurnEnd::AfterWindow } else { TurnEnd::NotRecorded };
    let context_before =
        matches!(selection, Selection::Prompts).then(|| later.as_ref().map_or(snapshot, |end| end.seq.next()));
    let mut window = Window {
        turns: Vec::new(),
        limit: usize::try_from(turns).unwrap_or(1),
        bytes: 0,
        earlier: false,
        pending: Some(TurnRead { end: tail, end_seq: None, context_before, ended_at_ms: None, parts: vec![] }),
        reply: later.and_then(|end| end.adjacent_reply),
    };
    store.visit_agent_log(&chat.id, log, |event| window.add(event, selection))?;
    for turn in &mut window.turns {
        turn.parts.reverse();
    }
    window.turns.reverse();
    Ok(TranscriptRead { chat: chat.id, title: chat.title, turns: window.turns, earlier: window.earlier })
}

impl Window {
    fn passage(&mut self, blocks: Vec<ContentBlock>, seq: Seq, passages: bool) -> Option<String> {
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

    fn add(&mut self, event: SessionEvent, selection: Selection) -> bool {
        let at_ms = event.ts_ms;
        let seq = event.seq;
        let prompts = matches!(selection, Selection::Prompts);
        #[expect(
            clippy::wildcard_enum_match_arm,
            reason = "only these events are conversation, even if the log gains a new kind"
        )]
        let content = match event.body {
            EventBody::TurnEnded { outcome, only_compacted: false, result, errors, .. } => {
                let mut turn = TurnRead {
                    end: turn_end(outcome),
                    end_seq: Some(seq),
                    context_before: prompts.then(|| seq.next()),
                    ended_at_ms: Some(at_ms),
                    parts: vec![],
                };
                if prompts {
                    self.pending = Some(turn);
                    return true;
                }
                self.reply = result.filter(|r| !r.is_empty());
                let reply = self
                    .reply
                    .clone()
                    .map(|text| PartContent::Reply { text })
                    .or_else(|| (!errors.is_empty()).then(|| PartContent::TurnError { text: errors.join("\n") }));
                if reply.is_some() {
                    turn.ended_at_ms = None;
                }
                self.pending = Some(turn);
                reply
            }
            EventBody::Assistant { subagent: None, blocks, .. } => {
                let Selection::Conversation { passages } = selection else { return true };
                let Some(text) = self.passage(blocks, seq, passages) else { return true };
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
        self.push(content.map(|content| PartRead { seq, at_ms, content }))
    }

    fn push(&mut self, part: Option<PartRead>) -> bool {
        if (self.pending.is_some() && self.turns.len() >= self.limit) || self.bytes >= TARGET_ANSWER_BYTES {
            // When a second turn is only partly read, leave the whole turn for the next call.
            if self.pending.is_none() && self.turns.len() > 1 {
                self.turns.pop();
            }
            self.earlier = true;
            return false;
        }
        if let Some(turn) = self.pending.take() {
            self.turns.push(turn);
        }
        if let (Some(part), Some(turn)) = (part, self.turns.last_mut()) {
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
