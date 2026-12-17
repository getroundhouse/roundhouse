use std::cmp::Reverse;

use client_core::ClientError;
use client_core::transcripts::Matches;
use gpui_kit::{Context, Window};
use protocol::client::log::{Exchange, TranscriptGroup, TranscriptScope};
use protocol::client::transcripts::Search as Lookup;
use protocol::find::Needle;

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

const UNAVAILABLE: &str = "This match is no longer available.";

pub(super) enum Pending {
    Idle,
    Waiting,
    Superseded,
}

enum Answer {
    Groups(Matches),
    Preview(Option<Exchange>),
}

impl Search {
    pub(super) fn rows(&self) -> Vec<Choice> {
        let Some(found) = &self.matches else { return Vec::new() };
        found.groups().map(|g| Choice::Workspace(g.workspace.clone())).collect()
    }
}

impl Palette {
    pub(super) fn group(&self, index: usize) -> Option<&TranscriptGroup> {
        self.search.as_ref()?.matches.as_ref()?.group(index)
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

    pub(super) fn request(&mut self, cx: &mut Context<Self>) {
        // Even returning to the same text or offset can mean a new selection.
        if !matches!(self.pending, Pending::Idle) {
            self.pending = Pending::Superseded;
            return;
        }
        let Some(search) = &self.search else { return };
        let query = self.text.trim();
        if search.error.is_some() || query.is_empty() || search.exchange.is_some() {
            return;
        }
        if let Some(found) = &search.matches {
            if self.group(self.at).is_none() {
                return;
            }
            let reply = found.preview(&self.hub, self.at, search.offset);
            self.wait(async move { reply.recv().await.map(Answer::Preview) }, cx);
        } else {
            if let Err(e) = Needle::new(query) {
                self.received(Err(e.to_string()), cx);
                return;
            }
            let scope = TranscriptScope { project_id: self.project.clone(), archive: self.archive };
            let reply = self.hub.search_transcripts(Lookup { query: query.to_owned(), scope });
            self.wait(async move { reply.recv().await.map(Answer::Groups) }, cx);
        }
    }

    fn wait(&mut self, reply: impl Future<Output = client_core::Result<Answer>> + 'static, cx: &mut Context<Self>) {
        self.pending = Pending::Waiting;
        cx.spawn(async move |this, cx| {
            let answer = reply.await;
            let _ = this.update(cx, |p, cx| {
                let before = std::mem::replace(&mut p.pending, Pending::Idle);
                if matches!(before, Pending::Superseded) {
                    p.request(cx);
                } else {
                    p.received(answer.map_err(|e| failure(&e)), cx);
                }
            });
        })
        .detach();
    }

    fn received(&mut self, mut answer: Result<Answer, String>, cx: &mut Context<Self>) {
        // Goes at client protocol 7. Older hubs return unfiltered literal matches in workspace ID order.
        if let Ok(Answer::Groups(found)) = &mut answer
            && let Some(groups) = found.literal_groups()
        {
            groups.retain(|g| self.records.workspace(&g.workspace).is_some_and(|w| self.accepts(w)));
            groups.sort_by_key(|g| {
                (self.records.workspace(&g.workspace).is_some_and(choices::archived), Reverse(g.newest_ms))
            });
        }
        let Some(search) = &mut self.search else { return };
        match answer {
            Ok(Answer::Groups(mut found)) => {
                // A workspace created after the palette opened has no row in its snapshot.
                found.retain(|g| self.records.workspace(&g.workspace).is_some());
                search.matches = Some(found);
                let keep = search.keep.take();
                self.rebuild(keep.as_ref(), cx);
            }
            Ok(Answer::Preview(Some(exchange))) => {
                search.exchange = Some(exchange);
                if search.open_when_ready {
                    self.open_match(cx);
                }
            }
            Ok(Answer::Preview(None)) => search.error = Some(UNAVAILABLE.into()),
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
