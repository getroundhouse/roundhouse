use std::collections::BTreeSet;
use std::sync::Arc;

use parking_lot::Mutex;
use protocol::client::HubNotice;
use protocol::model::ChatId;
use tokio::sync::watch;
use tracing::error;

use super::Hub;
use crate::scheduling::SubmitError;
use crate::store::{FilesLetGo, Judged};

/// What chats' commits left to do for others, done by one task so that no chat's own task waits for another's. It
/// names what changed rather than keeping a copy, so however far behind the task falls, it holds each chat once.
#[derive(Clone, Default)]
pub(in crate::hub) struct FollowUps(Arc<Shared>);

#[derive(Default)]
struct Shared {
    /// `None` while no task runs.
    due: Mutex<Option<Due>>,
    /// The task holds a receiver.
    running: watch::Sender<()>,
}

#[derive(Default, Debug, PartialEq, Eq)]
struct Due {
    /// A follow of each has ended.
    ended: BTreeSet<ChatId>,
    /// Each has a prompt its own task doesn't know of.
    prompted: BTreeSet<ChatId>,
    files: FilesLetGo,
}

impl Due {
    fn extend(&mut self, later: Self) {
        let Self { ended, prompted, files } = later;
        self.ended.extend(ended);
        self.prompted.extend(prompted);
        self.files.extend(files);
    }
}

impl FollowUps {
    /// Whether the caller is to start the task.
    fn add(&self, more: Due) -> bool {
        if more == Due::default() {
            return false;
        }
        let mut due = self.0.due.lock();
        let starts = due.is_none();
        due.get_or_insert_default().extend(more);
        starts
    }

    /// `None` once there's nothing more, which ends the task.
    fn next(&self) -> Option<Due> {
        let mut due = self.0.due.lock();
        let next = due.as_mut().map(std::mem::take).filter(|next| *next != Due::default());
        if next.is_none() {
            *due = None;
        }
        next
    }

    /// Call once nothing can add more.
    pub(in crate::hub) async fn finished(&self) {
        self.0.running.closed().await;
    }
}

impl Hub {
    /// Follows up what a commit changed beside the chat it was for, without waiting.
    pub(crate) fn follow_up(self: &Arc<Self>, judged: Judged) {
        let follow_ups = self.schedulers.lock().follow_ups.clone();
        if !follow_ups.add(self.due(judged)) {
            return;
        }
        let (hub, running) = (self.clone(), follow_ups.0.running.subscribe());
        tokio::spawn(async move {
            while let Some(due) = follow_ups.next() {
                // A panic in one leaves the rest to go on.
                let hub = hub.clone();
                let _ = tokio::spawn(async move { hub.do_what_is_due(due).await }).await;
            }
            drop(running);
        });
    }

    /// As [`Self::follow_up`], for a caller that isn't a chat's own task and replies once it's done.
    pub(crate) async fn after_judging(self: &Arc<Self>, judged: Judged) {
        let due = self.due(judged);
        self.do_what_is_due(due).await;
    }

    fn due(&self, judged: Judged) -> Due {
        let Judged { changed, chats, files, proposals } = judged;
        for proposal in proposals {
            self.notify(HubNotice::Proposal(proposal));
        }
        if !chats.is_empty() {
            self.store.needs_changed();
        }
        for follow in &changed {
            self.store.background_changed(&follow.chat_id);
            self.store.chat_list_changed(&follow.chat_id, &follow.workspace_id);
        }
        let ended = changed.into_iter().filter(|follow| follow.ended.is_some()).map(|follow| follow.chat_id);
        Due { ended: ended.collect(), prompted: chats, files }
    }

    /// Lets go of the bytes nothing will send before telling anyone, so whoever hears of an end finds them gone.
    async fn do_what_is_due(self: &Arc<Self>, due: Due) {
        let Due { ended, prompted, files } = due;
        self.let_go_of_start_files(files).await;
        if !ended.is_empty() {
            self.wait_reads_settled().await;
            self.work_changed();
        }
        for chat in &prompted {
            self.prompted(chat).await;
        }
    }

    /// If the chat can't wake now, it reads the saved prompt when it next opens.
    async fn prompted(self: &Arc<Self>, chat: &ChatId) {
        match self.scheduler(chat).await {
            Ok(opened) => opened.wake(),
            // The next hub reads the prompt.
            Err(SubmitError::Closing) => {}
            Err(e) => {
                error!(name: "chat.prompt_untold", chat_id = %chat, error = %e, "Couldn't tell a chat of a prompt");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prompted(chat: &str) -> Due {
        Due { prompted: [chat.into()].into(), ..Due::default() }
    }

    #[test]
    fn one_task_runs_at_a_time_and_holds_each_chat_once() {
        let follow_ups = FollowUps::default();
        assert!(!follow_ups.add(Due::default()));
        assert!(follow_ups.add(prompted("a")));
        assert_eq!(follow_ups.next(), Some(prompted("a")));

        for _ in 0..3 {
            assert!(!follow_ups.add(prompted("b")), "the task still runs");
        }
        assert_eq!(follow_ups.next(), Some(prompted("b")));
        assert_eq!(follow_ups.next(), None);
        assert!(follow_ups.add(prompted("c")), "the last task has ended");
    }
}
