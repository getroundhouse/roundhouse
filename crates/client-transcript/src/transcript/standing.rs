use std::time::Duration;

use client_core::chat_waits;
use client_core::refusals::worded;
use gpui_kit::{Context, SharedString, Task};
use protocol::client::chat_controls::{ChatControlState, ChatControlsClient, Hold, Waiting};
use protocol::client::reader::Body;

use super::{Transcript, TranscriptEvent};
use crate::texts::Of;

/// Longer than a launch usually takes to get ready.
const USUALLY_PASSES: Duration = Duration::from_secs(3);

#[derive(Default)]
pub(super) struct Following {
    /// Whether a wait that usually passes in a moment hasn't.
    lasting: bool,
    lasts: Option<Task<()>>,
}

impl Transcript {
    /// Whether a wait that [`chat_waits::may_pass`] is long enough to name.
    pub fn wait_lasts(&self) -> bool {
        self.following.as_ref().is_some_and(|following| following.lasting)
    }

    pub fn controls(&self) -> Option<&ChatControlState> {
        self.following.as_ref().map(|_| self.chat.as_ref())
    }

    pub(super) fn take_view(&mut self, cx: &mut Context<Self>) {
        let Some(following) = &mut self.following else { return };
        if !chat_waits::may_pass(&self.chat) {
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
            .controls()
            .filter(|view| self.setup.is_none() || view.delivery.waiting != Some(Waiting::Held(Hold::SetupRunning)))
            .map_or_default(|view| chat_waits::of_prompts(view, self.log.sent_prompts(), agent, self.wait_lasts()));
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
        let chat = self.chat_id.clone();
        let stopping = self.hub.send(|api: ChatControlsClient| api.stop(chat));
        cx.spawn(async move |this, cx| {
            if let Err(why) = worded("stop the agent", stopping.await) {
                let _ = this.update(cx, |_, cx| cx.emit(TranscriptEvent::Error(why)));
            }
        })
        .detach();
    }
}
