use std::collections::{BTreeSet, HashMap};
use std::ops::Range;

use ::diagnostics::{Entry, History};
use client_core::session_log::{Position, Row, SessionLog};
use gpui_kit::component::v_flex;
use gpui_kit::{AnyElement, App, IntoElement as _, ParentElement as _, Styled as _, WeakEntity, Window};
use protocol::event::SessionEvent;
use protocol::find::Needle;
use protocol::model::Seq;

use super::row::{self, DiagnosticRow};
use crate::find::Part;
use crate::folds::Fold;
use crate::item_key::ItemKey;
use crate::transcript::{Model, Transcript};

/// Only the loaded window of a chat with diagnostics visible. A missing page could
/// contain a renewal, so never compare a failure with access from across a gap.
pub(crate) struct Timeline {
    clock: look::LocalClock,
    entries: HashMap<Seq, Entry>,
    history: History,
    last: Position,
}

impl Timeline {
    pub(crate) fn new(log: &SessionLog, clock: look::LocalClock) -> Self {
        let mut timeline =
            Self { clock, entries: HashMap::new(), history: History::default(), last: Position::default() };
        timeline.update(log, 0);
        timeline
    }

    pub(crate) fn update(&mut self, log: &SessionLog, from: usize) {
        if from == 0 {
            self.entries.clear();
            self.history = History::default();
            self.last = Position::default();
        }
        for event in log.loaded_from(from) {
            let position = Position::of(event);
            if self.last.next() != position {
                self.history = History::default();
            }
            self.last = position;
            if let Some(entry) = Entry::recorded(event).and_then(|item| self.history.record(item)) {
                self.entries.insert(entry.seq, entry);
            }
        }
    }

    pub(crate) fn words(&self, seq: Seq, agent: Option<&str>) -> Option<[(Part, String); 3]> {
        let entry = self.entries.get(&seq)?;
        Some([
            (Part::Label, self.clock.time_with_seconds(entry.at_ms)),
            (Part::Title, row::title(entry)),
            (Part::Summary, row::summary(entry, agent)),
        ])
    }
}

impl Model {
    /// After a switch, the current agent may have had nothing to do with this event.
    pub(crate) fn recorded_agent(&self, event: &SessionEvent) -> Option<&str> {
        Some(&self.records.agents().of(event.answered_by?)?.name)
    }

    /// Only parse a row's message and Markdown if the row could have a match.
    pub(crate) fn add_diagnostic_matches(
        &self,
        log: &SessionLog,
        needle: &Needle,
        changed: Range<usize>,
        rows: &mut BTreeSet<usize>,
    ) {
        let Some(timeline) = &self.diagnostics else { return };
        let end = Position::of_row(changed.end);
        for event in log.loaded_from(changed.start).take_while(|event| Position::of(event) < end) {
            if let Some(words) = timeline.words(event.seq, self.recorded_agent(event))
                && words.iter().any(|(_, text)| needle.is_in(text))
                && let Some(row) = Position::of(event).row()
            {
                rows.insert(row);
            }
        }
    }
}

/// The ordinary message, even when it is drawn in a different event's row, keeps its
/// text, folds and selection. A diagnostic always belongs to the recorded event.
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
    let Row::Event(event) = log.row(ix) else { return drawn };
    let seq = event.seq;
    let Some(entry) = timeline.entries.get(&seq) else { return drawn };
    let key = ItemKey::Diagnostic(seq);
    let open = model.folds.is_open(&key, Fold::Output);
    let agent = model.recorded_agent(event);
    let row = DiagnosticRow { chat: &event.session_id, agent, entry, open, find: &model.find };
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
    v_flex().w_full().child(drawn).child(diagnostic.pb(look::Space::Small)).into_any_element()
}
