use std::cmp::Reverse;

use client_core::ClientError;
use gpui_kit::{Context, Window};
use protocol::client::log::{
    Exchange, TranscriptGroup, TranscriptGroups, TranscriptPreview, TranscriptScope, TranscriptSearch,
};
use protocol::find::Needle;
use protocol::find::transcript::{TranscriptMode, TranscriptQuery};

use super::{Choice, Palette, choices};

#[derive(Default, PartialEq, Eq)]
pub(super) enum NarrowPane {
    #[default]
    Results,
    Preview,
}

#[derive(Default)]
pub(super) struct Search {
    pub pane: NarrowPane,
    pub matches: Option<Matches>,
    pub keep: Option<Choice>,
    pub error: Option<String>,
    pub offset: u64,
    pub exchange: Option<Exchange>,
    pub open_when_ready: bool,
}

#[derive(PartialEq, Eq)]
enum Ask {
    Groups(TranscriptSearch),
    Preview(TranscriptPreview),
}

enum Answer {
    Groups(TranscriptGroups),
    Preview(Option<Exchange>),
}

pub(super) struct Matches {
    pub query: TranscriptQuery,
    mode: TranscriptMode,
    groups: Vec<TranscriptGroup>,
}

impl Search {
    pub(super) fn rows(&self) -> Vec<Choice> {
        let Some(found) = &self.matches else { return Vec::new() };
        found.groups.iter().map(|g| Choice::Workspace(g.workspace.clone())).collect()
    }
}

impl Palette {
    pub(super) fn group(&self, index: usize) -> Option<&TranscriptGroup> {
        self.search.as_ref()?.matches.as_ref()?.groups.get(index)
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
        if let Some(search) = &mut self.search {
            search.offset = offset;
            search.exchange = None;
            search.open_when_ready = false;
            if search.matches.is_some() {
                search.error = None;
            }
            self.request(cx);
            cx.notify();
        }
    }

    pub(super) fn next_match(&mut self, forward: bool, window: &Window, cx: &mut Context<Self>) {
        self.show_preview(window, cx);
        let (Some(group), Some(search)) = (self.group(self.at), &self.search) else { return };
        if group.count <= 1 {
            return;
        }
        let offset = if forward {
            (search.offset + 1) % group.count
        } else {
            search.offset.checked_sub(1).unwrap_or(group.count - 1)
        };
        self.preview(offset, cx);
    }

    fn wanted(&self) -> Option<Ask> {
        let search = self.search.as_ref()?;
        let query = self.text.trim();
        if search.error.is_some() || query.is_empty() || search.exchange.is_some() {
            return None;
        }
        let Some(found) = &search.matches else {
            let scope = TranscriptScope { project_id: self.project.clone(), archive: self.archive };
            return Some(Ask::Groups(TranscriptSearch { query: query.to_owned(), scope: Some(scope) }));
        };
        let group = self.group(self.at)?;
        Some(Ask::Preview(TranscriptPreview {
            mode: found.mode,
            query: query.to_owned(),
            workspace: group.workspace.clone(),
            newest_ms: group.newest_ms,
            offset: search.offset,
        }))
    }

    pub(super) fn request(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(ask) = self.wanted() else { return };
        if let Ask::Groups(request) = &ask
            && let Err(e) = Needle::new(&request.query)
        {
            self.received(Err(e.to_string()), cx);
            return;
        }
        self.busy = true;
        let hub = self.hub.clone();
        cx.spawn(async move |this, cx| {
            let answer = match &ask {
                Ask::Groups(ask) => hub.ask(ask.clone()).recv().await.map(Answer::Groups),
                Ask::Preview(ask) => hub.ask(ask.clone()).recv().await.map(|p| Answer::Preview(p.exchange)),
            };
            let _ = this.update(cx, |p, cx| {
                p.busy = false;
                if p.wanted().as_ref() == Some(&ask) {
                    p.received(answer.map_err(|e| failure(&e)), cx);
                } else {
                    p.request(cx);
                }
            });
        })
        .detach();
    }

    fn received(&mut self, mut answer: Result<Answer, String>, cx: &mut Context<Self>) {
        // Goes at client protocol 7. Older hubs return unfiltered groups in workspace ID order.
        if let Ok(Answer::Groups(TranscriptGroups { mode: TranscriptMode::Literal, groups })) = &mut answer {
            groups.retain(|g| self.records.workspace(&g.workspace).is_some_and(|w| self.accepts(w)));
            groups.sort_by_key(|g| {
                (self.records.workspace(&g.workspace).is_some_and(choices::archived), Reverse(g.newest_ms))
            });
        }
        let Some(search) = &mut self.search else { return };
        match answer {
            Ok(Answer::Groups(TranscriptGroups { mode, mut groups })) => {
                // A workspace created after the palette opened has no row in its snapshot.
                groups.retain(|g| self.records.workspace(&g.workspace).is_some());
                match mode.parse(self.text.trim()) {
                    Ok(query) => {
                        search.matches = Some(Matches { query, mode, groups });
                        let keep = search.keep.take();
                        self.rebuild(keep.as_ref(), cx);
                    }
                    Err(e) => search.error = Some(e.to_string()),
                }
            }
            Ok(Answer::Preview(Some(exchange))) => {
                search.exchange = Some(exchange);
                if search.open_when_ready {
                    self.open_match(cx);
                }
            }
            Ok(Answer::Preview(None)) => search.error = Some("This match is no longer available.".into()),
            Err(error) => search.error = Some(error),
        }
        cx.notify();
    }
}

fn failure(e: &ClientError) -> String {
    if e.is_unsupported() {
        "Update this hub to search transcripts.".into()
    } else {
        client_core::refusals::couldnt("search transcripts", e)
    }
}
