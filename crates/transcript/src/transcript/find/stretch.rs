//! Each stretch is put in a new log, counted the way the log's own rows are, and let go, so the transcript never holds
//! more than it would anyway.

use std::collections::BTreeSet;

use client_core::Stretch;
use client_core::session_log::{Position, SessionLog, Settled};
use gpui_kit::{AppContext as _, Context, Task};
use protocol::event::SessionEvent;
use protocol::find::Needle;
use protocol::model::Place;

use super::is_loaded;
use crate::rows::{found_in_row, rows_to_count};
use crate::transcript::{AtWork, Model, SubagentRecords, Transcript};

impl Transcript {
    /// Events the log holds are counted as they're drawn, from the log. `known` is what the chat's log knows, so the
    /// stretch draws what the chat does.
    pub(super) fn count_stretch(stretch: Stretch, needle: Needle, known: Known, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            let Stretch { events, holding } = stretch;
            let (holding, counted) = cx
                .background_spawn(async move {
                    let counted = counted_in(events, &holding, &needle, known);
                    (holding, counted)
                })
                .await;
            let _ = this.update(cx, |t, cx| t.counted_stretch(holding, counted, cx));
        })
    }

    fn counted_stretch(&mut self, holding: Vec<Position>, counted: Vec<(usize, usize)>, cx: &mut Context<Self>) {
        let counted: Vec<(usize, usize)> = counted.into_iter().filter(|(row, _)| !is_loaded(&self.log, *row)).collect();
        let Some(query) = self.query_mut() else { return };
        query.counting = None;
        query.candidates.extend(holding);
        for (row, count) in counted {
            query.counts.set(row, count);
        }
        self.find_news(cx);
    }
}

/// Copied to go to the thread that counts.
#[derive(Default)]
pub(super) struct Known {
    pub(super) records: SubagentRecords,
    pub(super) settled: Settled,
    pub(super) diagnostics: Option<DiagnosticLabels>,
}

pub(super) struct DiagnosticLabels {
    pub(super) clock: look::LocalClock,
    pub(super) snapshot: client_core::records::Snapshot,
}

/// A prompt settled past the end of the stretch is drawn in a row it doesn't hold, so it counts once that row is
/// loaded.
pub(super) fn counted_in(
    events: Vec<SessionEvent>,
    holding: &[Position],
    needle: &Needle,
    known: Known,
) -> Vec<(usize, usize)> {
    let Known { records, settled, diagnostics } = known;
    let mut log = SessionLog::new(Place::default()).knowing(settled);
    for event in events {
        log.apply_event(event);
    }
    // The transcript's model remembers where calls are in its own log.
    let mut m = Model::with(AtWork::default());
    m.subagents = records;
    let mut rows: BTreeSet<usize> = holding.iter().flat_map(|position| rows_to_count(&log, *position)).collect();
    if let Some(DiagnosticLabels { clock, snapshot }) = diagnostics {
        m.records = snapshot;
        m.diagnostics = Some(crate::diagnostics::Timeline::new(&log, clock));
        m.add_diagnostic_matches(&log, needle, 0..log.row_count(), &mut rows);
    }
    rows.into_iter()
        .map(|row| (row, found_in_row(&log, &m, needle, row).iter().map(|found| found.matches).sum()))
        .collect()
}
