//! The marker view is independent of conversation text. The hub authenticates the caller
//! before each read, even when continuing a large message.

use diagnostics::{Block, Entry, History, export};
use protocol::link::Link;
use protocol::model::{Seq, SessionId};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::window::Page;

// Even a result with all numeric fields filled fits alongside the event header
// and its coverage. No individual block contains user text.
const BLOCKS: usize = 24;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct BlockCursor {
    chat: SessionId,
    through_seq: Seq,
    seq: Seq,
    offset: usize,
}

pub(super) fn page(page: &Page, chat: &SessionId, history: &History, time: &impl Fn(i64) -> String) -> Value {
    let mut coverage = json!({});
    let mut events = Vec::with_capacity(page.events.len());
    for row in &page.events {
        if let Some(run) = row.run
            && let Some(login) = history.login(run)
        {
            coverage[format!("r{run}")] = export::coverage(login.coverage, time);
        }
        let blocks = row.fact.blocks();
        let mut event = export::event_with_block_limit(row, BLOCKS, time);
        if blocks.len() > BLOCKS {
            event["block_count"] = json!(blocks.len());
            event["block_cursor"] =
                json!(BlockCursor { chat: chat.clone(), through_seq: page.through_seq, seq: row.seq, offset: BLOCKS });
        }
        events.push(event);
    }
    let mut body = json!({
        "chat":Link::Session(chat.clone()).to_string(),"through_seq":page.through_seq,
        "coverage":coverage,"events":events,
    });
    if let Some(before) = page.before {
        body["before"] = json!(before);
    }
    if let Some(after) = page.after {
        body["after"] = json!(after);
    }
    body
}

impl BlockCursor {
    pub(super) fn seq(&self) -> Seq {
        self.seq
    }

    pub(super) fn continue_at(
        &self,
        chat: &SessionId,
        through: Seq,
        row: &Entry,
        time: impl Fn(i64) -> String,
    ) -> Option<Value> {
        if &self.chat != chat
            || self.seq != row.seq
            || self.through_seq != through
            || self.seq > through
            || self.offset == 0
            || !self.offset.is_multiple_of(BLOCKS)
        {
            return None;
        }
        let blocks = row.fact.blocks();
        let remaining = blocks.get(self.offset..).filter(|tail| !tail.is_empty())?;
        let page: &[Block] = &remaining[..BLOCKS.min(remaining.len())];
        let mut result = json!({
            "chat":Link::Session(chat.clone()).to_string(),"through_seq":through,
            "seq":self.seq,"blocks":export::blocks(page, &time),"block_count":blocks.len(),
        });
        if page.len() < remaining.len() {
            result["block_cursor"] = json!(Self { offset: self.offset + page.len(), ..self.clone() });
        }
        Some(result)
    }
}

#[cfg(test)]
mod tests {
    use diagnostics::Fact;
    use protocol::capability::calls::CallKind;
    use protocol::event::diagnostic::Report;
    use protocol::model::RunId;
    use protocol::worker::reads::TARGET_ANSWER_BYTES;

    use super::super::window::{Filter, Position, Window};
    use super::*;

    fn transcript(through: Seq, rows: impl IntoIterator<Item = Entry>) -> Value {
        let mut window = Window::new(through, Filter::default(), Position::Latest, Window::MAX).unwrap();
        let mut history = History::default();
        for row in rows {
            if row.seq > through {
                break;
            }
            if let Some(entry) = history.record(row) {
                window.push(entry);
            }
        }
        let render = |p: &Page| page(p, &"chat".into(), &history, &|ms| ms.to_string());
        let page = window.page(|page| serde_json::to_vec(&render(page)).unwrap().len() <= TARGET_ANSWER_BYTES);
        render(&page)
    }

    #[test]
    fn a_large_message_keeps_every_block_and_does_not_repeat_the_event() {
        let chat = "chat".into();
        let through = Seq::new(9);
        let blocks = (0..400).map(|index| Block::Call { index, class: CallKind::Command }).collect();
        let row = Entry::new(Seq::new(5), None, 1, Fact::Assistant { blocks });
        let time = |ms: i64| ms.to_string();
        let mut page = transcript(through, [row.clone()]);
        let mut all = page["events"][0]["data"]["blocks"].as_array().unwrap().clone();
        let mut next = page["events"][0]["block_cursor"].take();
        while !next.is_null() {
            let cursor: BlockCursor = serde_json::from_value(next).unwrap();
            assert!(cursor.continue_at(&"another".into(), through, &row, time).is_none());
            assert!(cursor.continue_at(&chat, through.next(), &row, time).is_none());
            let mut more = cursor.continue_at(&chat, through, &row, time).unwrap();
            assert!(more.get("events").is_none());
            all.extend_from_slice(more["blocks"].as_array().unwrap());
            next = more["block_cursor"].take();
        }
        assert_eq!(all.len(), 400);
        for (index, block) in all.iter().enumerate() {
            assert_eq!(*block, json!({"kind":"call","class":"command","index":index}));
        }
    }

    #[test]
    fn the_byte_limit_includes_all_the_coverage_records_and_the_next_position() {
        let rows =
            (1..=101).map(|i| Entry::new(Seq::new(i), Some(RunId::new(i)), 1, Fact::Report(Report::RunRecovered {})));
        let page = transcript(Seq::new(100), rows);
        let events = page["events"].as_array().unwrap();
        assert!(events.len() < 100);
        assert_eq!(events.last().unwrap()["seq"], 100);
        assert_eq!(events[0]["seq"], page["before"]);
        assert_eq!(page["coverage"].as_object().unwrap().len(), events.len());
        assert!(serde_json::to_vec(&page).unwrap().len() <= TARGET_ANSWER_BYTES);
    }
}
