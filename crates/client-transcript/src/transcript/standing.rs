use std::sync::Arc;
use std::time::Duration;

use client_core::refusals::worded;
use client_core::{Hub, ListWatch, chat_waits};
use gpui_kit::{Context, SharedString, Task};
use protocol::client::chat_view::{ChatView, ChatViewsClient, Hold, Waiting};
use protocol::client::reader::Body;
use protocol::model::SessionId;

use super::{Transcript, TranscriptEvent};
use crate::texts::Of;

/// Longer than a launch usually takes to get ready.
const USUALLY_PASSES: Duration = Duration::from_secs(3);

/// The hub's account of what the chat is doing and what waits to be sent to it.
pub(super) struct Following {
    view: Option<Arc<ChatView>>,
    /// Whether a wait that usually passes in a moment hasn't.
    lasting: bool,
    lasts: Option<Task<()>>,
    _changes: Task<()>,
}

impl Following {
    pub(super) fn new(hub: &Hub, session: &SessionId, cx: &mut Context<Transcript>) -> Self {
        let list = ListWatch::new(hub.client::<ChatViewsClient>().view(session.clone()));
        let taking = cx.spawn(async move |this, cx| {
            // Another reader may already have received the first view.
            loop {
                let view = list.current().ok().flatten().map(|read| read.value);
                if this.update(cx, |t, cx| t.take_view(view, cx)).is_err() || list.changed().recv_async().await.is_err()
                {
                    return;
                }
            }
        });
        Self { view: None, lasting: false, lasts: None, _changes: taking }
    }
}

impl Transcript {
    /// The last the hub said, which still shows while reconnecting. `None` until it first has, and for a subagent's
    /// work. The hub checks each command itself, so a client needn't wait for this to send one.
    pub fn chat_view(&self) -> Option<&Arc<ChatView>> {
        self.following.as_ref()?.view.as_ref()
    }

    /// Whether a wait that [`chat_waits::may_pass`] is long enough to name.
    pub fn wait_lasts(&self) -> bool {
        self.following.as_ref().is_some_and(|following| following.lasting)
    }

    fn take_view(&mut self, view: Option<Arc<ChatView>>, cx: &mut Context<Self>) {
        let Some(following) = &mut self.following else { return };
        if following.view == view {
            return;
        }
        following.view = view;
        if !following.view.as_deref().is_some_and(chat_waits::may_pass) {
            (following.lasting, following.lasts) = (false, None);
        } else if following.lasts.is_none() {
            following.lasts = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(USUALLY_PASSES).await;
                let _ = this.update(cx, |t, cx| {
                    if let Some(following) = &mut t.following {
                        following.lasting = true;
                    }
                    t.follow_waits(cx);
                    cx.emit(TranscriptEvent::ViewChanged);
                });
            }));
        }
        self.follow_waits(cx);
        cx.emit(TranscriptEvent::ViewChanged);
    }

    /// A prompt that starts or stops saying what it waits for changes height.
    pub(super) fn follow_waits(&mut self, cx: &mut Context<Self>) {
        let mut m = self.model.borrow_mut();
        let agent = m.agent.as_deref().unwrap_or("the agent");
        let waits = self
            .chat_view()
            .filter(|view| self.setup.is_none() || view.waiting != Some(Waiting::Held(Hold::SetupRunning)))
            .map_or_default(|view| chat_waits::of_prompts(view, agent, self.wait_lasts()));
        let now = waits.into_iter().map(|(seq, why)| (seq, SharedString::from(why))).collect();
        if m.waits == now {
            return;
        }

        // Answers wait on their questions. All other waiting prompts share the tail.
        let questions = self.log.rows_with(|item| {
            matches!(&item.body, Body::QuestionAsked { reply: Some(sent), .. }
                if m.waits.get(&sent.prompt) != now.get(&sent.prompt))
        });
        m.waits = now;
        drop(m);
        self.redraw_rows(questions, cx);
        self.redraw(Of::Tail, cx);
    }

    /// Stops all the chat's own work. The view says when it has stopped, and why if it couldn't.
    pub fn stop(&mut self, cx: &mut Context<Self>) {
        if self.read_only {
            return;
        }
        let session = self.session_id.clone();
        let stopping = self.hub.send(|api: ChatViewsClient| api.stop(session));
        cx.spawn(async move |this, cx| {
            if let Err(why) = worded("stop the agent", stopping.await) {
                let _ = this.update(cx, |_, cx| cx.emit(TranscriptEvent::Error(why)));
            }
        })
        .detach();
    }
}
