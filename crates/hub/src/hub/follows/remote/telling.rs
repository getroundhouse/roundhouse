//! Once a judging is committed, the chats it changed are told. The agent of a follow told by its task that ended is
//! woken to hear it from its task. The agent of one told through the queue has its news at its next chance.

use std::collections::HashSet;

use protocol::client::HubNotice;
use protocol::model::{Follow, SessionId, ToldBy};
use tracing::warn;

use super::{Arc, Hub};
use crate::store::Judged;

impl Hub {
    pub(crate) async fn after_judging(self: &Arc<Self>, Judged { changed, chats, unqueued }: Judged) {
        let ended: Vec<&Follow> = changed.iter().filter(|follow| follow.ended.is_some()).collect();
        if !ended.is_empty() {
            self.work_changed();
        }
        let (mut announced, mut woken) = (HashSet::new(), HashSet::new());
        for follow in ended {
            if announced.insert(follow.session_id.clone()) {
                self.announce_chat_of(follow).await;
            }
            if follow.told_by == ToldBy::Task && woken.insert(follow.session_id.clone()) {
                self.wake_for(follow).await;
            }
        }
        for session in chats {
            let id = session.id.clone();
            self.notify(HubNotice::Session(session));
            self.send_news(&id).await;
        }
        for session in unqueued {
            self.notify(HubNotice::Session(session));
        }
    }

    /// The news is queued already, so a chat that can't be reached now sends it with the rest of its queue.
    async fn send_news(self: &Arc<Self>, id: &SessionId) {
        match self.live_session(id).await {
            Ok(session) => session.send_the_hubs_soon(),
            Err(e) => {
                warn!(
                    name: "follow.news_unsent",
                    session_id = %id,
                    error = e.message,
                    "Couldn't send a follow's news to its chat now"
                );
            }
        }
    }
}
