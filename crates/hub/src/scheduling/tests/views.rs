use protocol::client::background::BackgroundWork;
use protocol::client::chat_controls::ChatControlState;
use protocol::client::window::PromptState;
use protocol::model::ClientMessageId;
use waiting::task::wait_ok;

use super::bench::Bench;
use crate::store::tests::with_scan;

impl Bench {
    pub(super) fn controls(&self) -> ChatControlState {
        let id = "s".into();
        let (memory, agents, stream) = self.owners.scheduling_facts(&id).unwrap();
        with_scan(|scan| self.store.control_state(scan, &id, &memory, &agents, stream)).unwrap().unwrap()
    }

    pub(super) async fn until(&self, what: &str, shown: impl Fn(&ChatControlState) -> bool) -> ChatControlState {
        wait_ok(|| {
            let view = self.controls();
            shown(&view).then_some(view).ok_or(what)
        })
        .await
    }

    pub(super) fn sent(&self) -> Vec<(ClientMessageId, PromptState)> {
        let id = "s".into();
        let (memory, _, _) = self.owners.scheduling_facts(&id).unwrap();
        self.store.sent_prompts(&id, &memory).unwrap().into_iter().map(|sent| (sent.id, sent.state)).collect()
    }

    pub(super) fn still_queued(&self) -> Vec<ClientMessageId> {
        let queue = with_scan(|scan| self.store.prompt_queue(scan, &"s".into(), None)).unwrap();
        assert!(queue.next.is_none());
        queue.rows.into_iter().map(|row| row.client_msg_id).collect()
    }

    pub(super) fn background(&self) -> BackgroundWork {
        with_scan(|scan| self.store.background(scan, &"s".into())).unwrap()
    }
}
