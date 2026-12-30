use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

use hub::Hub;
use parking_lot::Mutex;
use protocol::client::ClientRequest;
use protocol::client::prompts::Timing;
use protocol::client::subscriptions::Subscribe;
use protocol::event::{ChatEvent, EventBody};
use protocol::model::{AttachmentId, ChatId, ClientMessageId, ClientRequestId, DraftToKeep, Level};
use protocol::prompt::Prompt;
use serde_json::Value;
use tokio::sync::Notify;

use crate::runtime;

/// The call a prompt goes to the hub in, sent or queued.
pub const SUBMIT: &str = "Prompts.submit";

/// Records control requests and unary Client 7 calls on a test hub. Every clone shares the same log.
#[derive(Clone, Default)]
pub struct Asked(Arc<Mutex<Calls>>);

#[derive(Default)]
struct Calls {
    drains: usize,
    requests: Vec<Value>,
    inputs: HashMap<&'static str, Vec<u8>>,
}

impl Asked {
    /// How often the client captured outstanding commands, including empty snapshots.
    pub fn command_drains(&self) -> usize {
        self.0.lock().drains
    }

    pub(crate) fn record_drain(&self) {
        self.0.lock().drains += 1;
    }

    /// `method` as it goes on the wire, such as `workspace_file_diff`.
    pub fn count(&self, method: &str) -> usize {
        self.0.lock().requests.iter().filter(|asked| is_of(asked, method)).count()
    }

    pub fn last(&self, method: &str) -> Option<Value> {
        self.0.lock().requests.iter().rfind(|asked| is_of(asked, method)).cloned()
    }

    pub fn last_input<T: for<'a> rrpc::minicbor::Decode<'a, ()>>(&self, method: &str) -> Option<T> {
        rrpc::decode(self.0.lock().inputs.get(method)?).ok()
    }

    /// The last prompt a client asked the hub to take.
    pub fn submitted(&self) -> Option<Prompt<AttachmentId>> {
        let (_, _, prompt, _): (ChatId, ClientMessageId, Prompt<AttachmentId>, Timing) = self.last_input(SUBMIT)?;
        Some(prompt)
    }

    pub fn saved_composer(&self) -> Option<DraftToKeep> {
        let (_, _, draft, _): (ChatId, ClientRequestId, DraftToKeep, i64) =
            self.last_input("ChatDrafts.save_composer")?;
        Some(draft)
    }

    pub fn answered_approval(&self) -> Option<protocol::client::chat_controls::Answer> {
        let (answer,) = self.last_input("ChatControls.answer_approval")?;
        Some(answer)
    }

    pub(super) fn heard_seven(&self, request: &rrpc::Request) {
        let mut calls = self.0.lock();
        let method = request.method.name;
        calls.inputs.insert(method, request.input.clone());
        calls.requests.push(serde_json::json!({ "method": method }));
    }

    pub(super) fn heard(&self, request: &ClientRequest) {
        self.0.lock().requests.push(serde_json::to_value(request).unwrap_or_default());
    }
}

fn is_of(asked: &Value, method: &str) -> bool {
    asked.get("method").and_then(Value::as_str) == Some(method)
}

/// Holds back the initial hub list, workspace list updates, replies or requests until [`HeldList::let_go`].
/// Every clone shares the same gate.
#[derive(Clone, Default)]
pub struct HeldList(Arc<Held>);

#[derive(Default)]
struct Held {
    state: Mutex<HeldState>,
    released: Notify,
}

#[derive(Default)]
struct HeldState {
    holding: bool,
    held: usize,
}

impl HeldList {
    pub fn hold(&self) {
        self.0.state.lock().holding = true;
    }

    pub fn let_go(&self) {
        self.0.state.lock().holding = false;
        self.0.released.notify_waiters();
    }

    pub fn held(&self) -> usize {
        self.0.state.lock().held
    }

    /// Marks one item as held if the gate is currently closed. The ticket decrements the count when dropped,
    /// including if the waiting future is cancelled before completion.
    pub(super) fn ticket(&self) -> Option<HeldTicket> {
        let mut state = self.0.state.lock();
        if state.holding {
            state.held += 1;
            Some(HeldTicket(self.0.clone()))
        } else {
            None
        }
    }
}

pub(super) struct HeldTicket(Arc<Held>);

impl HeldTicket {
    /// Waits until [`HeldList::let_go`] opens the gate. Dropping the ticket releases the held count.
    pub(super) async fn wait(self) {
        loop {
            let notified = self.0.released.notified();
            if !self.0.state.lock().holding {
                return;
            }
            notified.await;
        }
    }
}

impl Drop for HeldTicket {
    fn drop(&mut self) {
        let mut state = self.0.state.lock();
        state.held = state.held.saturating_sub(1);
    }
}

/// Once armed, the next read of a file or a folder drops its connection and holds the hub list on reconnect. Every
/// clone shares it.
#[derive(Clone, Default)]
pub struct HangsUp(Arc<AtomicBool>);

impl HangsUp {
    pub fn arm(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    pub(super) fn now(&self) -> bool {
        self.0.swap(false, Ordering::SeqCst)
    }
}

/// Tracks active subscriptions across every connection and pushes live chat events through the real hub.
#[derive(Clone, Default)]
pub struct Following(Arc<FollowingInner>);

#[derive(Default)]
struct FollowingInner {
    levels: Mutex<HashMap<(u64, u64), Level>>,
    hub: OnceLock<Arc<Hub>>,
}

impl Following {
    pub(crate) fn attach_hub(&self, hub: Arc<Hub>) {
        let _ = self.0.hub.set(hub);
    }

    pub fn any(&self, of: impl Fn(&Level) -> bool) -> bool {
        self.count(of) > 0
    }

    pub fn count(&self, of: impl Fn(&Level) -> bool) -> usize {
        let other = self.0.levels.lock().values().filter(|level| of(level)).count();
        let Some(hub) = self.0.hub.get() else { return other };
        other + hub.view_followers().into_iter().filter(|(level, _)| of(level)).map(|(_, count)| count).sum::<usize>()
    }

    /// Appends `body` one second after `last`, records it through the real hub, updates `last`, and returns it.
    #[expect(clippy::expect_used, reason = "test helper panics loudly if Following is detached from a TestHub")]
    #[expect(clippy::unwrap_used, reason = "test helper panics loudly if the chat is missing")]
    pub fn send_after(&self, last: &mut ChatEvent, body: EventBody) -> ChatEvent {
        let hub = self.0.hub.get().cloned().expect("Following attached to a running TestHub");
        let chat = last.chat_id.clone();
        let ts_ms = last.ts_ms + 1_000;
        let recorded = runtime::block_on(async move { hub.seed_live_event(&chat, ts_ms, body).await }).unwrap();
        *last = recorded.clone();
        recorded
    }

    pub(super) fn note_subscribe(&self, connection: u64, subscribe: &Subscribe) {
        let mut levels = self.0.levels.lock();
        for id in &subscribe.stop {
            levels.remove(&(connection, *id));
        }
        for start in &subscribe.start {
            let level = start.subject.level();
            if !matches!(level, Level::Chat { .. }) {
                levels.insert((connection, start.subscription_id), level);
            }
        }
    }

    pub(super) fn ended(&self, connection: u64) {
        self.0.levels.lock().retain(|(conn, _), _| *conn != connection);
    }
}
