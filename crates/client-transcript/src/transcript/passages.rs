use std::collections::{HashMap, HashSet};
use std::num::NonZeroU32;
use std::rc::Rc;

use client_core::transcript_log::{Row, TranscriptLog};
use gpui_kit::{AppContext as _, Context, Task};
use protocol::client::reader::{Field, Item, ItemId, Part, PartRead, Span};
use protocol::event::ContentBlock;

use super::{Model, Transcript, TranscriptEvent};
use crate::folds::Fold;
use crate::item_key::ItemKey;
use crate::rows::key_of;

#[derive(Default)]
pub(super) struct Passages {
    /// None after a failure, to avoid trying again on every frame.
    reading: HashMap<Part, Option<Task<()>>>,
    selecting: Option<Part>,
    finding: Option<(Part, Span, Task<()>)>,
    /// Only an explicit click should expand a whole command output while navigating matches.
    opened: HashSet<ItemKey>,
}

fn bytes(log: &TranscriptLog, part: &Part) -> Option<u64> {
    let item = log.item(part.item)?;
    item.partials.iter().find(|p| p.field == part.field && p.version == part.version).map(|p| p.bytes)
}

fn folded_under(item: &Item, field: Field) -> Option<Fold> {
    match (field, item.block()) {
        (Field::Output | Field::Report, _) => Some(Fold::Output),
        (_, Some(block @ ContentBlock::Thinking { .. })) => Some(Fold::of(block)),
        _ => None,
    }
}

impl Passages {
    #[cfg(any(test, feature = "testing"))]
    pub(super) fn reading(&self) -> bool {
        self.finding.is_some() || self.reading.values().any(Option::is_some)
    }

    pub(super) fn pause(&mut self) {
        self.reading.clear();
        self.finding = None;
    }

    pub(super) fn retry(&mut self, seq: protocol::model::Seq) {
        self.reading.retain(|part, task| part.item.seq != seq || task.is_some());
    }

    pub(super) fn close(&mut self, log: &TranscriptLog, key: &ItemKey, fold: Fold) {
        if fold == Fold::Output {
            self.opened.remove(key);
        }
        // Find can need a field before opening its fold. Keep that read until it has the match.
        self.reading.retain(|part, _| {
            self.selecting.as_ref() == Some(part)
                || log
                    .item(part.item)
                    .is_some_and(|item| folded_under(item, part.field) != Some(fold) || key_of(item) != *key)
        });
    }

    pub(super) fn retain(&mut self, log: &TranscriptLog) {
        if self.selecting.as_ref().is_some_and(|part| bytes(log, part).is_none()) {
            self.selecting = None;
        }
        self.reading.retain(|part, _| bytes(log, part).is_some());
        if let Some((part, _, _)) = &self.finding
            && bytes(log, part).is_none()
        {
            self.finding = None;
        }
    }

    fn needs_full_text(&self, model: &Model, item: &Item, field: Field, finding: bool) -> bool {
        let Some(fold) = folded_under(item, field) else { return true };
        let key = key_of(item);
        if finding && field == Field::Output && item.command_output() && !self.opened.contains(&key) {
            return false;
        }
        model.folds.is_open(&key, fold)
    }
}

impl Model {
    pub(crate) fn matched_output(&self, item: &Item) -> Option<&str> {
        let (part, _, text) = self.partial_match.as_ref()?;
        (part.item == item.order.id && item.version(part.field) == Some(part.version)).then_some(text)
    }
}

impl Transcript {
    pub(super) fn open_output_during_find(&mut self, key: &ItemKey, cx: &mut Context<Self>) {
        let matched = self
            .model
            .borrow()
            .partial_match
            .as_ref()
            .is_some_and(|(part, _, _)| self.log.item(part.item).is_some_and(|item| key_of(item) == *key));
        if matched {
            self.clear_output_match(cx);
        }
        self.passages.opened.insert(key.clone());
    }

    /// Measuring a row outside the viewport must not start a read.
    pub(super) fn read_visible(&mut self, cx: &mut Context<Self>) {
        let log = self.log.clone();
        let finding = self.find_bar_open();
        for item in self.list.shown().filter_map(|ix| log.row(ix)).flat_map(Row::items) {
            if item.partials.is_empty() || item.paired.is_some() || item.said_in.is_some() {
                continue;
            }
            for partial in &item.partials {
                if self.passages.needs_full_text(&self.model.borrow(), item, partial.field, finding) {
                    let part = Part {
                        document: self.reader.document(),
                        item: item.order.id,
                        field: partial.field,
                        version: partial.version,
                    };
                    self.read_full(part, cx);
                }
            }
        }
    }

    pub(crate) fn read_output(&mut self, part: Part, cx: &mut Context<Self>) {
        self.passages.retry(part.item.seq);
        self.passages.selecting = Some(part.clone());
        self.read_full(part, cx);
    }

    fn read_full(&mut self, part: Part, cx: &mut Context<Self>) {
        let Some(length) = bytes(&self.log, &part) else { return };
        if self.passages.reading.contains_key(&part) {
            return;
        }
        let Some(reader) = self.reader.active() else { return };
        let reader = Rc::downgrade(reader);
        let reading = self.hub.read_full_part(part.clone(), length);
        let key = part.clone();
        let task = cx.spawn(async move |this, cx| match reading.recv().await {
            Ok(text) => {
                let Some(reader) = reader.upgrade().map(|current| current.as_ref().clone()) else { return };
                cx.background_spawn(async move { reader.restore(&part, text) }).await;
            }
            Err(error) => {
                let _ = this.update(cx, |t, cx| {
                    if reader.upgrade().is_none() {
                        return;
                    }
                    if t.passages.selecting.as_ref() == Some(&part) {
                        t.find_read_failed(cx);
                    }
                    t.passages.reading.insert(part, None);
                    cx.emit(TranscriptEvent::Error(client_core::refusals::couldnt("read the text", &error)));
                });
            }
        });
        self.passages.reading.insert(key, Some(task));
    }

    pub(crate) fn select_output_match(&mut self, item: ItemId, range: Option<Span>, cx: &mut Context<Self>) {
        let same = |part: &Part, span: Span| part.item == item && Some(span) == range;
        if self.passages.finding.as_ref().is_some_and(|(part, span, _)| same(part, *span))
            || self.model.borrow().partial_match.as_ref().is_some_and(|(part, span, _)| same(part, *span))
        {
            return;
        }
        self.clear_output_match(cx);
    }

    pub(crate) fn clear_output_match(&mut self, cx: &mut Context<Self>) {
        if !self.find_bar_open() {
            self.passages.opened.clear();
        }
        self.passages.finding = None;
        self.passages.selecting = None;
        let previous = self.model.borrow_mut().partial_match.take();
        if let Some((part, _, _)) = previous {
            self.redraw(part.item.seq, cx);
        }
    }

    pub(crate) fn read_output_at(&mut self, part: Part, range: Span, cx: &mut Context<Self>) {
        if self.passages.finding.as_ref().is_some_and(|(p, at, _)| p == &part && *at == range) {
            return;
        }
        self.clear_output_match(cx);
        let Some(total) = bytes(&self.log, &part) else {
            self.local_match(part, range, cx);
            return;
        };
        let budget = NonZeroU32::new(1024 * 1024).unwrap_or(NonZeroU32::MAX);
        let Some(reader) = self.reader.active().map(Rc::downgrade) else { return };
        let reading = self.hub.read_part(part.clone(), range, budget);
        let key = part.clone();
        let task = cx.spawn(async move |this, cx| {
            let result = reading.recv().await;
            let _ = this.update(cx, |t, cx| {
                if reader.upgrade().is_none() {
                    return;
                }
                t.passages.finding = None;
                if t.log.item(part.item).is_none() {
                    return;
                }
                match result {
                    Ok(PartRead::Slice { part: got, start, text, total_bytes })
                        if got == part
                            && total_bytes == total
                            && start == range.start
                            && start.checked_add(text.len() as u64) == Some(range.end) =>
                    {
                        let seq = part.item.seq;
                        t.model.borrow_mut().partial_match = Some((part, range, text));
                        t.redraw(seq, cx);
                        t.go_on(cx);
                    }
                    Ok(PartRead::Changed | PartRead::Missing) => t.find_read_failed(cx),
                    Ok(PartRead::Slice { .. } | PartRead::LimitTooSmall) => {
                        t.find_read_failed(cx);
                        cx.emit(TranscriptEvent::Error("Couldn’t read the match.".into()));
                    }
                    Err(error) => {
                        t.find_read_failed(cx);
                        cx.emit(TranscriptEvent::Error(client_core::refusals::couldnt("read the match", &error)));
                    }
                }
            });
        });
        self.passages.finding = Some((key, range, task));
    }

    fn local_match(&mut self, part: Part, range: Span, cx: &mut Context<Self>) {
        let Some(item) = self.log.item(part.item) else { return };
        let Some(text) = local_passage(item, &part, range) else {
            self.find_read_failed(cx);
            return;
        };
        let seq = part.item.seq;
        self.model.borrow_mut().partial_match = Some((part, range, text.to_owned()));
        self.redraw(seq, cx);
        let this = cx.weak_entity();
        cx.defer(move |cx| {
            let _ = this.update(cx, Self::go_on);
        });
    }
}

// An already expanded command must use the same match boundaries as a remote read.
fn local_passage<'a>(item: &'a Item, part: &Part, range: Span) -> Option<&'a str> {
    if item.version(part.field)? != part.version {
        return None;
    }
    item.text(part.field)?.get(usize::try_from(range.start).ok()?..usize::try_from(range.end).ok()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_closed_output_stays_a_preview_and_only_the_chosen_member_opens() {
        use protocol::capability::calls::Call;
        use protocol::capability::calls::output::Ended;
        use protocol::client::reader::{Body, Document, ItemId, Partial, Reply};
        use protocol::fixtures::{command_output, item, typed_call, typed_command};
        use protocol::model::Seq;

        let doc = Document { chat: "chat".into(), child: Some("child".into()) };
        let mut items = Vec::new();
        for member in 0..2 {
            let call = typed_call(&format!("call-{member}"), Call::Command(typed_command("echo")));
            let body = Body::Assistant {
                message_id: Some("message".into()),
                model: None,
                first_index: Some(3),
                block: Some(call),
            };
            let mut saved = item(Seq::FIRST, body);
            saved.order.id.member = member;
            saved.reply = Some(Box::new(Reply {
                source: ItemId { seq: Seq::new(7), member },
                output: command_output("preview", Some(0), Ended::Exited),
                is_error: false,
                denied: None,
                images: Vec::new(),
            }));
            saved.partials.push(Partial { field: Field::Output, version: Seq::new(7), bytes: 500_000 });
            items.push(saved);
        }
        let log = TranscriptLog::from_items(&doc, items);
        let mut model = Model::default();
        let second = &log.loaded_items()[1];
        let mut passages = Passages::default();
        let key = key_of(second);
        assert!(!passages.needs_full_text(&model, second, Field::Output, false));
        model.folds.choose(key.clone(), Fold::Output, true);
        assert!(passages.needs_full_text(&model, second, Field::Output, false));
        assert!(!passages.needs_full_text(&model, &log.loaded_items()[0], Field::Output, false));
        assert!(!passages.needs_full_text(&model, second, Field::Output, true), "Find opens the card");
        passages.opened.insert(key.clone());
        assert!(passages.needs_full_text(&model, second, Field::Output, true), "a click opens the output");
        passages.close(&log, &key, Fold::Output);
        assert!(!passages.needs_full_text(&model, second, Field::Output, true), "Find opens it again after a close");
        let mut part = Part { document: doc, item: second.order.id, field: Field::Output, version: Seq::new(7) };
        assert_eq!(bytes(&log, &part), Some(500_000));
        model.partial_match = Some((part.clone(), Span { start: 42, end: 49 }, "excerpt".to_owned()));
        assert_eq!(model.matched_output(second), Some("excerpt"));
        assert_eq!(model.matched_output(&log.loaded_items()[0]), None);
        part.version = Seq::new(8);
        assert_eq!(bytes(&log, &part), None);
        model.partial_match = Some((part, Span { start: 0, end: 8 }, "obsolete".to_owned()));
        assert_eq!(model.matched_output(second), None);
    }

    #[test]
    fn an_open_command_uses_exactly_the_selected_utf8_passage() {
        use protocol::capability::calls::output::Ended;
        use protocol::client::reader::{Body, Document};
        use protocol::fixtures::{command_output, item, typed_result};
        use protocol::model::Seq;

        let before = "🚆.".repeat(5_000);
        let text = format!("{before}hit🚆hit{before}");
        let output = command_output(&text, Some(0), Ended::Exited);
        let block = typed_result("call", output, false);
        let result = item(Seq::FIRST, Body::AgentUser { block: Some(block) });
        let document = Document { chat: "chat".into(), child: None };
        let mut part = Part { document, item: result.order.id, field: Field::Output, version: Seq::FIRST };
        let start = before.len() as u64;
        let range = Span { start, end: start + 7 };

        assert_eq!(local_passage(&result, &part, range), Some("hit🚆"));
        assert_eq!(local_passage(&result, &part, Span { start, end: start + 4 }), None);
        part.version = Seq::new(9);
        assert_eq!(local_passage(&result, &part, range), None);
    }
}
