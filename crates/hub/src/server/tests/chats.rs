use std::sync::Arc;

use protocol::event::{EventBody, SessionEvent};
use protocol::model::Seq;
use protocol::tail::Tail;
use protocol::worker::sessions::LiveOutput;

use crate::hub::Hub;
use crate::scheduling::SessionHandle;
use crate::session::Now;

pub(in crate::server) async fn the_chat(hub: &Arc<Hub>) -> SessionHandle {
    hub.scheduled_session(&"s".into()).await.unwrap()
}

/// Returns once it's saved, which can be before a reader hears of it.
pub(in crate::server) async fn logs(chat: &SessionHandle, body: EventBody) -> SessionEvent {
    let logged = chat.change(move |store, chat| {
        store.log(chat, &body)?;
        let id = "s".into();
        let (through, _) = store.unfinished(&id)?;
        Ok(store.read_events(&id, through, 1, u64::MAX, false)?.remove(0))
    });
    logged.await.unwrap()
}

/// Its agent is writing `tail`, whichever run that's of.
pub(in crate::server) fn writes(chat: &SessionHandle, tail: Tail) {
    let transcript = chat.transcript();
    let run = tail.messages.iter().map(|message| message.run).next().flatten();
    let run = run.or(tail.retrying.as_ref().and_then(|retrying| retrying.run));
    transcript.committed([], &Now { through: Seq::default(), run, conversing: false });
    let Tail { messages, retrying, .. } = tail;
    transcript.replace(LiveOutput { run, messages, retrying, covering: None });
}
