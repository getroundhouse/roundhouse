use std::sync::Arc;

use client_core::{ChipView, ListWatch};
use gpui_kit::{Context, Task};
use protocol::client::prompts::PromptsClient;
use protocol::client::queue::{Queue, QueueCursor, QueueRow};
use protocol::model::ChatId;
use protocol::prompt::PromptFrom;

use super::super::{PaneEvent, Showing, WorkspacePane};

pub(in super::super) struct Following {
    chat: ChatId,
    pages: Vec<Page>,
    shown: Option<Arc<Queue>>,
    senders: ChipView,
    pub(super) opening: Option<Task<()>>,
}

struct Page {
    after: Option<QueueCursor>,
    watch: ListWatch<Queue>,
    _refresh: Task<()>,
}

impl WorkspacePane {
    pub(in super::super) fn sync_queue(&mut self, cx: &mut Context<Self>) {
        let chat = self.controls().filter(|_| self.drawn() && self.showing() == Showing::Chat);
        let Some(chat) = chat else {
            self.reads.queue = None;
            return;
        };
        if self.reads.queue.as_ref().is_some_and(|queue| queue.chat == chat.id) {
            return;
        }
        let mut queue = Following {
            chat: chat.id.clone(),
            pages: Vec::new(),
            shown: None,
            senders: self.records.chips().view(),
            opening: None,
        };
        queue.follow(&self.linked, None, cx);
        self.reads.queue = Some(queue);
    }

    fn refresh_queue(&mut self, cx: &mut Context<Self>) {
        let Some(queue) = &mut self.reads.queue else { return };
        match queue.complete(&self.linked, cx) {
            Ok(None) => return,
            Ok(Some(shown)) => {
                let senders = shown.rows.iter().filter_map(|row| {
                    if let PromptFrom::Chat { chat } = &row.from { Some(chat.clone()) } else { None }
                });
                queue.senders.show_chats(senders.collect());
                queue.shown = Some(shown);
                self.keep_edit_valid(cx);
            }
            Err(error) => cx.emit(PaneEvent::Error(client_core::refusals::couldnt_call("load the queue", error))),
        }
        cx.notify();
    }

    pub(super) fn queue(&self) -> Option<&Queue> {
        self.reads.queue.as_ref()?.shown.as_deref()
    }

    /// The previews the tray draws, excluding prompts this device is still submitting.
    pub fn queued(&self) -> &[QueueRow] {
        self.queue().map_or(&[], |queue| &queue.rows)
    }
}

impl Following {
    fn follow(&mut self, hub: &client_core::Hub, after: Option<QueueCursor>, cx: &mut Context<WorkspacePane>) {
        let watch = ListWatch::new(hub.client::<PromptsClient>().queue(self.chat.clone(), after));
        let changed = watch.changed().clone();
        let refresh = cx.spawn(async move |this, cx| {
            loop {
                if this.update(cx, WorkspacePane::refresh_queue).is_err() || changed.recv_async().await.is_err() {
                    break;
                }
            }
        });
        self.pages.push(Page { after, watch, _refresh: refresh });
    }

    /// Keep the last complete tray during a boundary change or reconnect. A missing page can't prove
    /// that an edited prompt left the queue, and the heading needs the full count.
    fn complete(
        &mut self,
        hub: &client_core::Hub,
        cx: &mut Context<WorkspacePane>,
    ) -> rrpc::Result<Option<Arc<Queue>>> {
        let mut after = None;
        let mut pages = Vec::new();
        loop {
            let index = pages.len();
            let Some(page) = self.pages.get(index).filter(|page| page.after == after) else {
                self.pages.truncate(index);
                self.follow(hub, after, cx);
                return Ok(None);
            };
            let Some(value) = page.watch.fresh()? else { return Ok(None) };
            if value.chat != self.chat || value.next.is_some_and(|next| Some(next) <= after) {
                return Err(rrpc::Error::Malformed);
            }
            after = value.next;
            pages.push(value);
            if after.is_none() {
                break;
            }
        }
        self.pages.truncate(pages.len());
        if pages.len() == 1 {
            return Ok(pages.pop());
        }
        let rows = pages.iter().flat_map(|page| page.rows.iter().cloned()).collect();
        Ok(Some(Arc::new(Queue { chat: self.chat.clone(), rows, next: None })))
    }
}
