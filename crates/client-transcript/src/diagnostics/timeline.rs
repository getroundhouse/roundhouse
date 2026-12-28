use std::collections::HashMap;

use ::diagnostics::{Entry, History};
use client_core::session_log::SessionLog;
use gpui_kit::component::v_flex;
use gpui_kit::{AnyElement, App, IntoElement as _, ParentElement as _, Styled as _, WeakEntity, Window};
use protocol::client::reader::{Document, Item};
use protocol::model::{Place, Seq};

use super::row::DiagnosticRow;
use crate::folds::Fold;
use crate::item_key::ItemKey;
use crate::transcript::{Model, Transcript};

pub(crate) struct Timeline {
    document: Document,
    entries: HashMap<Seq, Entry>,
}

impl Timeline {
    pub(crate) fn new(document: Document, log: &SessionLog) -> Self {
        let mut timeline = Self { document, entries: HashMap::new() };
        timeline.update(log);
        timeline
    }

    pub(crate) fn update(&mut self, log: &SessionLog) {
        self.entries.clear();
        // A prompt can move to its settlement. Compare evidence in recording order.
        let mut groups: Vec<_> = log.items().chunk_by(|a, b| a.order.id.seq == b.order.id.seq).collect();
        groups.sort_unstable_by_key(|group| group[0].place);
        let mut last = Place::default();
        let mut history = History::default();
        for group in groups {
            let place = group[0].place;
            // A missing page could contain a renewal.
            if last.next() != place {
                history = History::default();
            }
            last = place;
            if let Some(entry) = Entry::from_items(&self.document, group).and_then(|entry| history.record(entry)) {
                self.entries.insert(entry.seq, entry);
            }
        }
    }
}

impl Model {
    /// After a switch, the current agent may have had nothing to do with this event.
    pub(crate) fn recorded_agent(&self, item: &Item) -> Option<&str> {
        Some(&self.records.agents().of(item.agent?)?.name)
    }
}

/// A prompt and its settlement can share a row. Each keeps its own copy action.
pub(crate) fn with_row(
    model: &Model,
    log: &SessionLog,
    ix: usize,
    drawn: AnyElement,
    this: &WeakEntity<Transcript>,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let Some(timeline) = &model.diagnostics else { return drawn };
    let groups = log.items_at(ix).chunk_by(|a, b| a.order.id.seq == b.order.id.seq);
    let diagnostics = groups.filter_map(|group| {
        let item = &group[0];
        let seq = item.order.id.seq;
        let entry = timeline.entries.get(&seq)?;
        let key = ItemKey::Diagnostic(seq);
        let open = model.folds.is_open(&key, Fold::Output);
        let agent = model.recorded_agent(item);
        let row = DiagnosticRow { chat: &timeline.document.chat, agent, entry, open };
        let this = this.clone();
        let diagnostic = row.draw(
            move |cx| {
                let _ = this.update(cx, |transcript, cx| {
                    transcript.set_open(seq, key.clone(), Fold::Output, !open, cx);
                });
            },
            window,
            cx,
        );
        Some(diagnostic.pb(look::Space::Small))
    });
    let mut diagnostics = diagnostics.peekable();
    if diagnostics.peek().is_none() {
        return drawn;
    }
    v_flex().w_full().child(drawn).children(diagnostics).into_any_element()
}

#[cfg(test)]
mod tests {
    use protocol::capability::account::CredentialRequests;
    use protocol::capability::{Capabilities, Claimed};
    use protocol::client::reader::{Body, Delivery};
    use protocol::event::diagnostic::{LoginSource, SuppliedLogin};
    use protocol::event::{FailureKind, RequestFailure};
    use protocol::fixtures::item;
    use protocol::model::RunId;
    use protocol::prompt::{Prompt, PromptFrom};

    use super::*;

    #[test]
    fn moving_a_prompt_preserves_the_recording_history_but_a_missing_item_breaks_it() {
        let document = Document { chat: "chat".into(), child: None };
        let mut claims = Capabilities::default();
        claims.account.credential_requests = Some(CredentialRequests::default());
        claims.account.credential_delivery = Some(Claimed {});
        let mut start = item(
            Seq::FIRST,
            Body::AgentStarted {
                pid: 1,
                resumed: false,
                build: None,
                previous_build: None,
                login: Some(SuppliedLogin { source: LoginSource::HubChatgpt, expires_at_ms: Some(10) }),
                capabilities: Some(Box::new(claims)),
            },
        );
        start.run = Some(RunId::new(1));
        let mut prompt = item(
            Seq::new(2),
            Body::UserPrompt { client_msg_id: None, prompt: Prompt::new("Another question"), from: PromptFrom::Person },
        );
        prompt.delivery = Delivery::Taken(Seq::new(4));
        prompt.order.position = Place::new(4);
        let failure = RequestFailure {
            kind: FailureKind::Refused,
            http_status: Some(400),
            message: "Failed".into(),
            resets_at_ms: None,
        };
        let mut failed = item(Seq::new(3), Body::RequestFailed { failure, again: None, tries: Vec::new() });
        failed.run = start.run;
        failed.recorded_at_ms = 20;
        let taken = item(Seq::new(4), Body::PromptTaken { prompt: Seq::new(2) });
        let log = SessionLog::from_items(&document, vec![start.clone(), failed.clone(), prompt, taken]);
        let gap = SessionLog::from_items(&document, vec![start, failed]);

        let mut timeline = Timeline::new(document, &log);
        assert_eq!(timeline.entries.len(), 4);
        assert_eq!(timeline.entries[&Seq::new(3)].derived.unwrap().last_supply_seq, Seq::FIRST);
        timeline.update(&gap);
        assert_eq!(timeline.entries.len(), 2);
        assert!(timeline.entries[&Seq::new(3)].derived.is_none());
    }
}
