use std::cmp::Reverse;
use std::collections::HashMap;

use client_core::ClientError;
use gpui_kit::Context;
use protocol::client::log::{Exchange, TranscriptGroup, TranscriptGroups, TranscriptPreview, TranscriptSearch};
use protocol::find::Needle;
use protocol::model::WorkspaceId;

use super::{Choice, Palette, choices};

#[derive(Default)]
pub(super) struct Search {
    pub groups: Option<HashMap<WorkspaceId, TranscriptGroup>>,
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

impl Palette {
    pub(super) fn grouped(&self, search: &Search) -> Vec<Choice> {
        let Some(groups) = &search.groups else { return Vec::new() };
        let mut matching: Vec<_> = self
            .records
            .workspaces()
            .iter()
            .filter(|w| self.accepts(w))
            .filter_map(|w| Some((choices::archived(w), Reverse(groups.get(&w.id)?.newest_ms), w.id.clone())))
            .collect();
        matching.sort();
        matching.into_iter().map(|(_, _, id)| Choice::Workspace(id)).collect()
    }

    pub(super) fn group(&self, index: usize) -> Option<&TranscriptGroup> {
        let Choice::Workspace(id) = self.rows.get(index)? else { return None };
        self.search.as_ref()?.groups.as_ref()?.get(id)
    }

    pub(super) fn preview(&mut self, offset: u64, cx: &mut Context<Self>) {
        if let Some(search) = &mut self.search {
            search.offset = offset;
            search.exchange = None;
            search.open_when_ready = false;
            if search.groups.is_some() {
                search.error = None;
            }
            self.request(cx);
            cx.notify();
        }
    }

    pub(super) fn next_match(&mut self, forward: bool, cx: &mut Context<Self>) {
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
        if search.groups.is_none() {
            return Some(Ask::Groups(TranscriptSearch { query: query.to_owned() }));
        }
        let group = self.group(self.at)?;
        Some(Ask::Preview(TranscriptPreview {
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

    fn received(&mut self, answer: Result<Answer, String>, cx: &mut Context<Self>) {
        let Some(search) = &mut self.search else { return };
        match answer {
            Ok(Answer::Groups(reply)) => {
                search.groups = Some(reply.groups.into_iter().map(|g| (g.workspace.clone(), g)).collect());
                self.rebuild(None, cx);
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
