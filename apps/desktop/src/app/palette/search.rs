use client_core::refusals::{couldnt_because, couldnt_call};
use client_core::transcripts::Matches;
use client_ui::{QueryTask, replace_query};
use gpui_kit::{Context, Window};
use protocol::client::log::{Exchange, TranscriptGroup, TranscriptScope};
use protocol::client::transcripts::{PreviewOutcome, Search as Lookup, SearchOutcome};
use protocol::find::Needle;
use rrpc::{Error, Query};

use super::{Choice, Palette};

#[derive(Default, PartialEq, Eq)]
pub(super) enum NarrowPane {
    #[default]
    Results,
    Preview,
}

#[derive(Default)]
pub(super) struct Search {
    pub(super) lookup: Option<Query<SearchOutcome>>,
    pub(super) task: Option<QueryTask>,
    pub pane: NarrowPane,
    pub matches: Option<Matches>,
    pub keep: Option<Choice>,
    pub error: Option<String>,
    pub offset: u64,
    pub exchange: Option<Exchange>,
    pub open_when_ready: bool,
}

const UNAVAILABLE: &str = "This match is no longer available.";
const ACTION: &str = "search transcripts";

/// Wraps at either end. A match that went since the last preview can have left `offset` past the last one.
pub(super) fn step(offset: u64, count: u64, forward: bool) -> Option<u64> {
    let last = count.checked_sub(1)?;
    let next = if forward {
        if offset < last { offset + 1 } else { 0 }
    } else {
        offset.min(count).checked_sub(1).unwrap_or(last)
    };
    (next != offset).then_some(next)
}

impl Search {
    pub(super) fn current(&self) -> bool {
        self.lookup.as_ref().is_some_and(Query::current)
    }

    pub(super) fn rows(&self) -> Vec<Choice> {
        let Some(found) = &self.matches else { return Vec::new() };
        found.groups().iter().map(|g| Choice::Workspace(g.workspace.clone())).collect()
    }
}

impl Palette {
    pub(super) fn group(&self, index: usize) -> Option<&TranscriptGroup> {
        self.search.as_ref()?.matches.as_ref()?.groups().get(index)
    }

    pub(super) fn showing_preview(&self, window: &Window) -> bool {
        Self::narrow(window) && self.search.as_ref().is_some_and(|s| s.pane == NarrowPane::Preview)
    }

    pub(super) fn show_preview(&mut self, window: &Window, cx: &mut Context<Self>) {
        if Self::narrow(window)
            && self.group(self.at).is_some()
            && let Some(search) = &mut self.search
        {
            search.pane = NarrowPane::Preview;
            cx.notify();
        }
    }

    pub(super) fn show_results(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(search) = &mut self.search {
            search.pane = NarrowPane::Results;
            search.open_when_ready = false;
            self.field.update(cx, |input, cx| input.focus(window, cx));
            cx.notify();
        }
    }

    pub(super) fn preview(&mut self, offset: u64, cx: &mut Context<Self>) {
        let Some(search) = &mut self.search else { return };
        let Some(found) = &search.matches else { return };
        let Some(mut query) = found.preview(&self.transcripts, self.at, offset) else { return };
        search.offset = offset;
        search.exchange = None;
        search.open_when_ready = false;
        search.error = None;
        replace_query(&mut search.task, &mut query, cx, Self::previewed);
        cx.notify();
    }

    pub(super) fn next_match(&mut self, forward: bool, window: &Window, cx: &mut Context<Self>) {
        self.show_preview(window, cx);
        let (Some(group), Some(search)) = (self.group(self.at), &self.search) else { return };
        if let Some(offset) = step(search.offset, group.count, forward) {
            self.preview(offset, cx);
        }
    }

    pub(super) fn request(&mut self, cx: &mut Context<Self>) {
        let Some(search) = &mut self.search else { return };
        if search.matches.is_some() {
            return self.preview(0, cx);
        }
        let query = self.text.trim();
        if query.is_empty() {
            return;
        }
        if let Err(e) = Needle::new(query) {
            search.error = Some(e.to_string());
            return;
        }
        let scope = TranscriptScope { project_id: self.project.clone(), archive: self.archive };
        let request = Lookup { query: query.to_owned(), scope };
        let lookup = search.lookup.insert(self.transcripts.search(request.clone()));
        replace_query(&mut search.task, lookup, cx, move |p, answer, cx| {
            let Some(search) = &mut p.search else { return };
            cx.notify();
            match answer.and_then(|result| Matches::new(request, result)) {
                Ok(Ok(mut found)) if search.current() => {
                    // A workspace created after the palette opened has no row in its snapshot.
                    found.retain_groups(|g| p.records.workspace(&g.workspace).is_some());
                    search.matches = Some(found);
                    let keep = search.keep.take();
                    p.rebuild(keep.as_ref(), cx);
                }
                Ok(Ok(_)) => {}
                Ok(Err(why)) => search.error = Some(couldnt_because(ACTION, &why.to_string())),
                Err(error) => search.error = Some(failure(error)),
            }
        });
    }

    fn previewed(&mut self, answer: rrpc::Result<PreviewOutcome>, cx: &mut Context<Self>) {
        let Some(search) = &mut self.search else { return };
        cx.notify();
        if !search.current() {
            return;
        }
        let Some(found) = &mut search.matches else { return };
        match answer.and_then(|result| found.apply(self.at, search.offset, result)) {
            Ok(PreviewOutcome::Found { exchange, .. }) => {
                search.exchange = Some(exchange);
                if search.open_when_ready {
                    self.open_match(cx);
                }
            }
            Ok(PreviewOutcome::OutOfRange { .. }) => search.error = Some(UNAVAILABLE.into()),
            Ok(PreviewOutcome::Invalid(why)) => search.error = Some(couldnt_because(ACTION, &why.to_string())),
            Err(error) => search.error = Some(failure(error)),
        }
    }

    pub(super) fn refresh_if_needed(&mut self, cx: &mut Context<Self>) {
        let Some(search) = &self.search else { return };
        let Some(lookup) = &search.lookup else { return };
        if lookup.needs_refresh() || (search.matches.is_some() && !lookup.current()) {
            self.refilter(cx);
        }
    }

    // Closing the dialog leaves the view on screen while it fades.
    pub(in crate::app) fn stop_asking(&mut self) {
        if let Some(search) = &mut self.search {
            search.task = None;
            search.lookup = None;
        }
    }
}

fn failure(error: Error) -> String {
    if matches!(error, Error::Unsupported | Error::Incompatible) {
        "Update this hub to search transcripts.".into()
    } else {
        couldnt_call(ACTION, error)
    }
}
