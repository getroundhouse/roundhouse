//! Editors live with the pending requests, independently of which rows the transcript has loaded.

use std::rc::Rc;
use std::sync::Arc;

use client_core::records::Snapshot;
use client_core::tool_servers::ToolServerNames;
use client_ui::{CardLocation, CardReview, ToolServerIcon, TranscriptCard};
use gpui_kit::{App, AppContext as _, Context, Entity, EntityId, IntoElement, RenderOnce, Window};
use protocol::capability::approvals::{Asks, Decision};
use protocol::capability::asking::{ServerAnswer, ServerRequest, ServerWants};
use protocol::capability::setup::ServerIcon;
use protocol::client::reader::{Body, Item};
use protocol::model::{ApprovalId, ChatId, Seq, ToolServerUrl};

use super::Transcript;
use super::pending::PendingCards;
use crate::server_card::ServerCard;

pub(crate) type ServerRequests = PendingCards<Waiting>;

pub(crate) struct Waiting {
    id: ApprovalId,
    request: Rc<ServerRequest>,
    card: Option<Entity<ServerCard>>,
}

#[derive(Clone, PartialEq, Eq, IntoElement)]
pub(crate) struct ServerMark {
    label: String,
    saved: Option<ToolServerUrl>,
    icons: Arc<[ServerIcon]>,
}

impl ServerMark {
    fn of(request: &ServerRequest, names: &ToolServerNames, records: &Snapshot, chat: &ChatId) -> Self {
        let mut mark = Self::named(names.shown(&request.server));
        if let Some(server) = records.tool_server_in_chat(chat, &request.server) {
            let saved = server.hubs.as_ref().and_then(|id| records.tool_server(id));
            mark.saved = saved.map(|s| s.url.clone());
            mark.icons = server.icons.clone();
        }
        mark
    }

    pub(crate) fn named(name: &str) -> Self {
        Self { label: name.into(), saved: None, icons: Arc::default() }
    }

    pub(crate) fn title(&self) -> String {
        format!("{} request", self.label)
    }
}

impl RenderOnce for ServerMark {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let icon = self.saved.as_ref().map_or(ToolServerIcon::Unknown, ToolServerIcon::Saved);
        icon.draw(&self.label, &self.icons, window, cx)
    }
}

impl ServerRequests {
    pub(super) fn read(&mut self, open: &[&Item], cx: &mut App) {
        let forms = open.iter().filter_map(|item| {
            let Body::ApprovalRequested { approval_id, request, .. } = &item.body else { return None };
            let Asks::Server(request) = &request.asks else { return None };
            matches!(request.wants, ServerWants::Form { .. }).then_some((
                item.order.id.seq,
                item.order.position,
                1,
                (approval_id, request),
            ))
        });
        self.sync(
            forms,
            |(id, request), old, _| {
                old.unwrap_or_else(|| Waiting { id: id.clone(), request: Rc::new(request.clone()), card: None })
            },
            cx,
        );
    }

    pub(super) fn refresh(&self, names: &ToolServerNames, records: &Snapshot, chat: &ChatId, cx: &mut App) {
        for pending in &self.cards {
            let waiting = &pending.state;
            let Some(card) = &waiting.card else { continue };
            let mark = ServerMark::of(&waiting.request, names, records, chat);
            if card.read(cx).mark != mark {
                card.update(cx, |card, cx| {
                    card.mark = mark;
                    cx.notify();
                });
                self.notify(cx);
            }
        }
    }

    pub(crate) fn card(&self, seq: Seq) -> Option<Entity<ServerCard>> {
        self.get(seq)?.card.clone()
    }

    pub(super) fn reminder(&self, composer: EntityId, cx: &App) -> Option<(CardReview, usize)> {
        let (review, row, waiting) = self.target(composer)?;
        let (count, location) = review.server_requests();
        let mark = waiting.card.as_ref()?.read(cx).mark.clone();
        Some((server_review(mark, count, location), row))
    }

    pub(super) fn answering(&self, id: &ApprovalId) -> Option<&Entity<ServerCard>> {
        self.cards.iter().find(|w| &w.state.id == id)?.state.card.as_ref()
    }
}

impl Transcript {
    pub(super) fn make_server_cards(&self, window: &mut Window, cx: &mut Context<Self>) {
        let mut m = self.model.borrow_mut();
        let names = m.tool_servers.clone();
        let records = m.records.clone();
        for pending in &mut m.servers.cards {
            let waiting = &mut pending.state;
            if waiting.card.is_some() {
                continue;
            }
            let (seq, id) = (pending.seq, waiting.id.clone());
            let mark = ServerMark::of(&waiting.request, &names, &records, &self.chat_id);
            let card = cx.new(|cx| ServerCard::new(waiting.request.clone(), pending.drawn.clone(), mark, window, cx));
            cx.observe(&card, move |t, _, cx| t.redraw(seq, cx)).detach();
            cx.subscribe(&card, move |t, card, answer: &ServerAnswer, cx| {
                if t.model.borrow().servers.answering(&id) == Some(&card) {
                    t.answer_approval(id.clone(), Decision::Respond(answer.clone()), cx);
                }
            })
            .detach();
            waiting.card = Some(card);
        }
    }
}

pub(crate) fn server_review(mark: ServerMark, count: Option<String>, location: CardLocation) -> CardReview {
    let (title, detail) = match count {
        Some(count) => (count, mark.title()),
        None => (mark.title(), String::new()),
    };
    TranscriptCard::review("server-request", mark.into_any_element(), title, detail, location)
}
