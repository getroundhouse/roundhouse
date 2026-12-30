//! The mixed view adds text only to the tool answer. The shared diagnostic entries, their
//! logs and the desktop copy action never hold a prompt, error message or reply.

use std::collections::BTreeMap;

use diagnostics::{Category, Entry, Fact};
use protocol::event::EventBody;
use protocol::model::{ChatId, RunId, Seq};
use protocol::prompt::PromptFrom;
use protocol::worker::reads::TARGET_ANSWER_BYTES;
use serde_json::{Value, json};

use super::super::calls::problem;
use super::super::input::{Input, invalid};
use super::super::search;
use super::super::values::{piece, shorten_with_omissions, size, time};
use super::page::{self, BlockCursor};
use super::window::{Filter, Page, Position, Window};
use crate::hub::tools::mcp::Caller;
use crate::hub::tools::reads::passage_text;
use crate::store::{Store, StoreError};

pub(in crate::hub::tools::mcp::reads) async fn events(
    caller: &Caller<'_>,
    input: &Input<'_>,
    messages: bool,
) -> Result<Value, Value> {
    let hub = caller.hub;
    let chat_error = |e| problem("chat", &e);
    let chat = hub.target_chat(input.chat(&caller.chat.chat_id)?).await.map_err(chat_error)?;
    let id = chat.id;
    let target = id.clone();
    let end = hub.blocking(move |store| store.end_of_log(&target)).await.map_err(chat_error)?;
    let through = input.field("through_seq")?.unwrap_or(end);
    if through > end {
        return Err(invalid("through_seq"));
    }
    if let Some(cursor) = input.field::<BlockCursor>("block_cursor")? {
        input.only(&["view", "chat", "through_seq", "block_cursor"])?;
        if cursor.seq() > through {
            return Err(invalid("block_cursor"));
        }
        return hub
            .blocking(move |store| {
                let rows = store.read_events(&id, cursor.seq(), 1, u64::MAX, false)?;
                Ok(rows.first().and_then(Entry::recorded).and_then(|row| cursor.continue_at(&id, through, &row, time)))
            })
            .await
            .map_err(chat_error)?
            .ok_or_else(|| invalid("block_cursor"));
    }
    let window = window(input, through)?;
    hub.blocking(move |store| read(store, &id, through, window, messages)).await.map_err(chat_error)
}

fn window(input: &Input<'_>, through: Seq) -> Result<Window, Value> {
    if input.field::<Value>("turns")?.is_some() {
        let message = "Omit turns for diagnostics and timeline. Use limit to choose how many events to read.";
        return Err(json!({"code":"invalid_input","field":"turns","message":message}));
    }
    let mut position = Position::Latest;
    for (field, at) in
        [("before", Position::Before as fn(Seq) -> Position), ("after", Position::After), ("around", Position::Around)]
    {
        if let Some(seq) = input.field::<Seq>(field)? {
            if seq < Seq::FIRST || seq > through || position != Position::Latest {
                return Err(invalid(field));
            }
            position = at(seq);
        }
    }
    let run = input
        .field::<&str>("run")?
        .map(|s| {
            let n = s.strip_prefix('r').and_then(|n| n.parse::<u64>().ok()).filter(|n| *n > 0 && format!("r{n}") == s);
            n.map(RunId::new).ok_or_else(|| invalid("run"))
        })
        .transpose()?;
    let date = |name| input.field::<&str>(name)?.map(|t| search::millis(t).ok_or_else(|| invalid(name))).transpose();
    let since_ms = date("since")?;
    let until_ms = date("until")?;
    if since_ms.zip(until_ms).is_some_and(|(a, b)| a >= b) {
        return Err(invalid("until"));
    }
    let kinds = input.field::<Vec<String>>("kinds")?;
    if kinds.as_ref().is_some_and(|v| v.is_empty() || v.iter().any(|k| !Fact::KINDS.contains(&k.as_str()))) {
        return Err(invalid("kinds"));
    }
    let categories = input
        .field::<Vec<&str>>("categories")?
        .map(|keys| {
            if keys.is_empty() {
                return Err(invalid("categories"));
            }
            keys.into_iter()
                .map(|key| Category::parse(key).ok_or_else(|| invalid("categories")))
                .collect::<Result<Vec<_>, _>>()
        })
        .transpose()?;
    let filter = Filter {
        run,
        kinds: kinds.unwrap_or_default(),
        categories: categories.unwrap_or_default(),
        since_ms,
        until_ms,
    };
    Window::new(through, filter, position, input.field("limit")?.unwrap_or(Window::DEFAULT))
        .ok_or_else(|| invalid("limit"))
}

fn read(store: &Store, id: &ChatId, through: Seq, mut window: Window, messages: bool) -> Result<Value, StoreError> {
    let mut text = Messages::default();
    let history = store.diagnostics(
        id,
        through,
        Some(&mut |entry, body| {
            let (seq, top_level) = (entry.seq, !entry.subagent);
            let discarded = window.push(entry);
            if messages && top_level {
                text.observe(seq, body, discarded != Some(seq));
            }
            if let Some(old) = discarded {
                text.by_seq.remove(&old);
                text.titles.remove(&old);
            }
        }),
    )?;
    if messages {
        store.visit_dropped_prompts(id, |seq| {
            text.by_seq.remove(&seq);
        })?;
    }
    let render = |page: &Page| {
        let mut result = page::page(page, id, &history, &time);
        for (index, entry) in page.events.iter().enumerate() {
            if let Some(message) = text.by_seq.get(&entry.seq) {
                result["events"][index]["text"] = json!(message.text);
            } else if let Some(details) = text.titles.get(&entry.seq) {
                result["events"][index]["title_check"] = details.clone();
            }
        }
        result
    };
    let page = window.page(|p| size(&render(p)) <= TARGET_ANSWER_BYTES);
    let mut result = render(&page);
    let bytes = size(&result);
    if bytes > TARGET_ANSWER_BYTES
        && let Some(entry) = page.events.front()
        && let Some(message) = text.by_seq.get(&entry.seq)
    {
        let event = &mut result["events"][0];
        let budget = TARGET_ANSWER_BYTES.saturating_sub(bytes - size(&event["text"]) + 2);
        shorten_with_omissions(event, "text", budget, message.suffix, message.omitted);
    }
    Ok(result)
}

#[derive(Default)]
struct Messages {
    by_seq: BTreeMap<Seq, Message>,
    titles: BTreeMap<Seq, Value>,
    last_passage: Option<String>,
}

struct Message {
    text: String,
    omitted: usize,
    suffix: bool,
}

impl Messages {
    /// Follow the last passage even outside the window so a repeated final result never
    /// appears on a second page. Keep the text on the sequence where the agent first said it.
    #[expect(clippy::wildcard_enum_match_arm, reason = "only top-level conversation text belongs here")]
    fn observe(&mut self, seq: Seq, body: EventBody, keep: bool) {
        let suffix = !matches!(body, EventBody::UserPrompt { .. });
        let text = match body {
            EventBody::ChatTitleChecked(check) if keep => {
                self.titles.insert(
                    seq,
                    json!({
                        "previous_title":check.previous_title,
                        "previous_source":check.previous_source,
                        "proposed_title":check.proposed_title,
                        "context":check.context,
                    }),
                );
                return;
            }
            EventBody::Assistant { blocks, .. } => {
                let passage = passage_text(blocks);
                if passage.is_empty() {
                    return;
                }
                self.last_passage.insert(passage).as_str()
            }
            EventBody::TurnEnded { only_compacted: false, ref result, ref errors, .. } => {
                let previous = self.last_passage.take();
                if let Some(reply) = result.as_deref().filter(|r| !r.is_empty()) {
                    if previous.as_deref() == Some(reply) {
                        return;
                    }
                    reply
                } else {
                    if keep && !errors.is_empty() {
                        self.by_seq.insert(seq, Message::new(&errors.join("\n"), suffix));
                    }
                    return;
                }
            }
            EventBody::UserPrompt { from: PromptFrom::Follow { .. }, .. } => return,
            EventBody::UserPrompt { ref prompt, .. } => &prompt.text,
            EventBody::RequestFailed { ref failure, .. } => &failure.message,
            _ => return,
        };
        if keep && !text.is_empty() {
            self.by_seq.insert(seq, Message::new(text, suffix));
        }
    }
}

impl Message {
    fn new(text: &str, suffix: bool) -> Self {
        let part = piece(text, TARGET_ANSWER_BYTES, suffix);
        let omitted = if part.len() == text.len() { 0 } else { text.chars().count() - TARGET_ANSWER_BYTES };
        Self { text: part.to_owned(), omitted, suffix }
    }
}
