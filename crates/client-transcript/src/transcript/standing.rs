use std::time::Duration;

use client_core::chat_waits;
use client_core::refusals::worded;
use gpui_kit::{Context, SharedString, Task};
use protocol::client::chat_controls::{ChatControlState, ChatControlsClient, Hold, Waiting};
use protocol::client::reader::Body;

use super::{Transcript, TranscriptEvent};
use crate::texts::Of;

/// Longer than it usually takes to connect to the worker or prepare a launch.
const USUALLY_PASSES: Duration = Duration::from_secs(3);

#[derive(Default)]
pub(super) struct Following {
    /// Whether a wait that usually passes in a moment hasn't.
    lasting: bool,
    timing: Option<(Waiting, Task<()>)>,
}

impl Transcript {
    /// Whether the current [`chat_waits::timed_wait`] has lasted long enough to name.
    pub fn wait_lasts(&self) -> bool {
        self.following.as_ref().is_some_and(|following| following.lasting)
    }

    pub fn controls(&self) -> Option<&ChatControlState> {
        self.following.as_ref().map(|_| self.chat.as_ref())
    }

    pub(super) fn take_view(&mut self, cx: &mut Context<Self>) {
        let Some(following) = &mut self.following else { return };
        let wait = chat_waits::timed_wait(&self.chat);
        if following.timing.as_ref().map(|(why, _)| *why) != wait {
            following.lasting = false;
            following.timing = wait.map(|why| (why, Self::time_wait(cx)));
        }
        self.follow_waits(cx);
        cx.emit(TranscriptEvent::ViewChanged);
    }

    fn time_wait(cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(USUALLY_PASSES).await;
            let _ = this.update(cx, |t, cx| {
                if let Some(following) = &mut t.following {
                    following.lasting = true;
                }
                t.follow_waits(cx);
                cx.emit(TranscriptEvent::ViewChanged);
            });
        })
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

#[cfg(test)]
#[gpui_kit::test]
fn a_connection_wait_gets_three_seconds_even_after_preparing(cx: &mut gpui_kit::TestAppContext) {
    use std::sync::Arc;

    use client_core::Hub;
    use client_core::stand_in_hub::{Does, StandIn};
    use gpui_kit::AppContext as _;

    // The hub can wake the reader from its own thread when the connection closes.
    cx.executor().allow_parking();
    let (connection, _requests) = StandIn::default().connect_pipe("test", |_| Does::Nothing).unwrap();
    let hub = Hub::caught_up_on(&connection);
    let feed = hub.records().unwrap();
    let mut chat = protocol::fixtures::open_chat("s");
    chat.delivery.waiting = Some(Waiting::Preparing);
    let view = cx.update(|cx| cx.new(|cx| Transcript::new(hub, &feed, &chat, cx)));
    cx.run_until_parked();
    let wait_for = |cx: &mut gpui_kit::TestAppContext, reason| {
        view.update(cx, |t, cx| {
            Arc::make_mut(&mut t.chat).delivery.waiting = reason;
            t.take_view(cx);
        });
        cx.run_until_parked();
    };
    let lasting_after = |cx: &gpui_kit::TestAppContext, elapsed| {
        cx.executor().advance_clock(elapsed);
        cx.run_until_parked();
        cx.read_entity(&view, |t, _| t.wait_lasts())
    };

    assert!(!lasting_after(cx, Duration::from_secs(2)));
    wait_for(cx, Some(Waiting::Connection));
    assert!(!lasting_after(cx, Duration::from_millis(2999)));
    wait_for(cx, Some(Waiting::Connection));
    assert!(lasting_after(cx, Duration::from_millis(1)));

    wait_for(cx, None);
    assert!(!view.read_with(cx, |t, _| t.wait_lasts()));
    wait_for(cx, Some(Waiting::Connection));
    wait_for(cx, None);
    assert!(!lasting_after(cx, Duration::from_secs(3)));
}
