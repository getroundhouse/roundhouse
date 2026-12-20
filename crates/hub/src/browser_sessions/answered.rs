use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use protocol::model::{AskKey, SessionId};
use protocol::worker::BrowserAnswer;
use tokio::sync::OnceCell;
use tokio::time::Instant;

/// As long as a worker waits for a browser call's answer, after which it never asks again: ten times its minute for
/// most asks, as `crates/worker/src/asks/pending.rs` has it.
const KEPT_FOR: Duration = Duration::from_mins(10);

/// Each keyed call of a chat's, with what it answered once it has, so a worker that asks again, as after its
/// connection to the hub dropped, is answered with what the first did rather than having it done twice. Kept in memory
/// only, as the tab it acted on is.
#[derive(Default)]
pub(super) struct Answered {
    calls: Mutex<HashMap<(SessionId, AskKey), Call>>,
}

struct Call {
    asked_at: Instant,
    answer: Arc<OnceCell<BrowserAnswer>>,
}

impl Answered {
    /// What `doing` answers, done once for each key of the chat's, which a call asked again while the first is under
    /// way waits for. A call with no key is done each time.
    pub(super) async fn once(
        &self,
        chat: &SessionId,
        key: Option<AskKey>,
        doing: impl Future<Output = BrowserAnswer>,
    ) -> BrowserAnswer {
        let Some(key) = key else { return doing.await };
        let answer = {
            let now = Instant::now();
            let mut calls = self.calls.lock();
            calls.retain(|_, call| now.duration_since(call.asked_at) < KEPT_FOR);
            let call =
                calls.entry((chat.clone(), key)).or_insert_with(|| Call { asked_at: now, answer: Arc::default() });
            Arc::clone(&call.answer)
        };
        answer.get_or_init(|| doing).await.clone()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;

    /// A call asked again while the first is under way, or after it, as a worker asks again once it has connected
    /// again, is done once. Another key, or another chat's call with the same key, is another call.
    #[tokio::test(start_paused = true)]
    async fn a_keyed_call_asked_again_is_answered_with_what_the_first_did_and_done_once() {
        let answered = Answered::default();
        let done = AtomicU32::new(0);
        let doing = |said: &'static str| {
            let done = &done;
            async move {
                done.fetch_add(1, Ordering::SeqCst);
                // So a call asked again begins while this one is under way.
                tokio::task::yield_now().await;
                BrowserAnswer::said(said)
            }
        };
        let (a, b) = (SessionId::from("a"), SessionId::from("b"));
        let key = || Some(AskKey::from("k"));

        let (first, again) =
            tokio::join!(answered.once(&a, key(), doing("first")), answered.once(&a, key(), doing("again")));
        let after = answered.once(&a, key(), doing("after")).await;
        let elsewhere = answered.once(&b, key(), doing("elsewhere")).await;
        let unkeyed =
            [answered.once(&a, None, doing("unkeyed")).await, answered.once(&a, None, doing("unkeyed")).await];
        tokio::time::advance(KEPT_FOR).await;
        let long_after = answered.once(&a, key(), doing("long after")).await;

        assert_eq!([first, again, after].map(|answer| answer.text), ["first"; 3].map(String::from));
        assert_eq!(elsewhere.text, "elsewhere");
        assert_eq!(unkeyed.map(|answer| answer.text), ["unkeyed"; 2].map(String::from));
        assert_eq!(long_after.text, "long after", "forgotten once no worker would ask again");
        assert_eq!(done.load(Ordering::SeqCst), 5);
    }
}
