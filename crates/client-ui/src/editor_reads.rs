use std::cell::RefCell;
use std::sync::Arc;

use client_core::{Hub, ListWatch, SelectedChat};
use protocol::client::chat_controls::ChatControlState;
use protocol::client::chat_drafts::{ChatDraftsClient, KeptDraft};
use protocol::client::chats::ChatMeta;
use protocol::model::{ChatId, WorkspaceId};

/// The selected chat can open before the saved draft arrives. Dropping the editor releases all three reads.
pub struct EditorReads {
    id: ChatId,
    workspace: WorkspaceId,
    controls: ListWatch<ChatControlState>,
    meta: ListWatch<ChatMeta>,
    selected: RefCell<Option<Arc<SelectedChat>>>,
    composer: ListWatch<KeptDraft>,
}

impl EditorReads {
    pub fn new(hub: &Hub, workspace: &WorkspaceId, id: &ChatId) -> Self {
        Self {
            id: id.clone(),
            workspace: workspace.clone(),
            controls: hub.open_chat(id),
            meta: hub.chat_meta(id),
            selected: RefCell::default(),
            composer: ListWatch::new(hub.client::<ChatDraftsClient>().composer(id.clone())),
        }
    }

    pub fn selected(&self) -> rrpc::Result<Option<Arc<SelectedChat>>> {
        let (Some(controls), Some(meta)) = (self.controls.fresh()?, self.meta.fresh()?) else {
            return Ok(None);
        };
        if controls.id != self.id
            || controls.workspace_id != self.workspace
            || meta.id != self.id
            || meta.workspace_id != self.workspace
        {
            return Err(rrpc::Error::Malformed);
        }
        let mut selected = self.selected.borrow_mut();
        if let Some(chat) = selected.as_ref()
            && Arc::ptr_eq(&chat.controls, &controls)
            && Arc::ptr_eq(&chat.meta, &meta)
        {
            return Ok(Some(chat.clone()));
        }
        let chat = Arc::new(SelectedChat { controls, meta });
        *selected = Some(chat.clone());
        Ok(Some(chat))
    }

    /// A deferred restore may run after a switch or reconnect. Only use a draft with the selection still on screen.
    pub fn composer(&self, shown: &Arc<SelectedChat>) -> rrpc::Result<Option<Arc<KeptDraft>>> {
        let draft = self.composer.fresh()?;
        if !self.selected()?.as_ref().is_some_and(|chat| Arc::ptr_eq(chat, shown)) {
            return Ok(None);
        }
        if draft.as_ref().is_some_and(|draft| draft.id != self.id) {
            return Err(rrpc::Error::Malformed);
        }
        Ok(draft)
    }

    pub async fn changed(&self) -> Result<(), flume::RecvError> {
        let mut changes =
            [self.controls.changed(), self.meta.changed(), self.composer.changed()].map(flume::Receiver::recv_async);
        std::future::poll_fn(|cx| {
            for change in &mut changes {
                let next = std::pin::Pin::new(change).poll(cx);
                if next.is_ready() {
                    return next;
                }
            }
            std::task::Poll::Pending
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use client_core::stand_in_hub;
    use gpui_kit::TestAppContext;
    use protocol::client::v7::ClientToHub;
    use protocol::model::{Draft, Rev};
    use rrpc::{Delivery, Error, Generation, Incoming, Opening, Result, Task};

    use super::*;

    struct Connected;

    impl Generation for Connected {
        fn current(&self) -> bool {
            true
        }

        fn ended(&self) -> Task<'_, ()> {
            Box::pin(std::future::pending())
        }
    }

    struct Stream(flume::Receiver<Vec<u8>>);

    impl Incoming for Stream {
        fn generation(&self) -> Result<Arc<dyn Generation>> {
            Ok(Arc::new(Connected))
        }

        fn ready(&self) -> bool {
            true
        }

        fn next(&mut self) -> Task<'_, Delivery> {
            Box::pin(async { Ok(Delivery::Value(self.0.recv_async().await.map_err(|_| Error::Disconnected)?, 2)) })
        }
    }

    struct Peer {
        controls: flume::Receiver<Vec<u8>>,
        meta: flume::Receiver<Vec<u8>>,
        draft: flume::Receiver<Vec<u8>>,
    }

    impl rrpc::Link for Peer {
        fn enqueue(&self, _: rrpc::Request) -> Result<rrpc::Pending<Vec<u8>>> {
            panic!("unexpected command")
        }

        fn exchange(&self, request: rrpc::Request) -> Task<'_, Opening> {
            Box::pin(async move {
                let stream = match request.method.name {
                    "ChatControls.state" => self.controls.clone(),
                    "Chats.meta" => self.meta.clone(),
                    "ChatDrafts.composer" => self.draft.clone(),
                    _ => return Err(Error::Unsupported),
                };
                let initial = stream.recv_async().await.map_err(|_| Error::Disconnected)?;
                Ok(Opening::Accepted { initial, through: 1, next: Some(Box::new(Stream(stream))) })
            })
        }
    }

    struct Feeds {
        controls: flume::Sender<Vec<u8>>,
        meta: flume::Sender<Vec<u8>>,
        draft: flume::Sender<Vec<u8>>,
    }

    impl Feeds {
        fn readers(&self) -> [usize; 3] {
            [&self.controls, &self.meta, &self.draft].map(flume::Sender::receiver_count)
        }

        fn send_chat(&self) {
            self.controls.send(rrpc::encode(protocol::fixtures::open_chat("s")).unwrap()).unwrap();
            self.meta.send(rrpc::encode(protocol::fixtures::chat_meta("s")).unwrap()).unwrap();
        }
    }

    fn connect(cx: &TestAppContext) -> (client_core::Connection, Feeds) {
        let (states, controls) = flume::unbounded();
        let (metadata, meta) = flume::unbounded();
        let (drafts, draft) = flume::unbounded();
        let background = cx.background_executor.clone();
        let client = ClientToHub::client(Peer { controls, meta, draft });
        let connection = stand_in_hub::reading_on(client, move |work| Box::new(background.spawn(work)));
        (connection, Feeds { controls: states, meta: metadata, draft: drafts })
    }

    fn open(cx: &TestAppContext) -> (Hub, Feeds) {
        let (connection, feeds) = connect(cx);
        (Hub::caught_up_on(&connection), feeds)
    }

    fn draft(id: &str) -> Vec<u8> {
        let draft = Draft { text: "keep this".into(), ..Draft::default() };
        rrpc::encode(KeptDraft { id: id.into(), rev: Rev::new(1), draft }).unwrap()
    }

    #[gpui_kit::test]
    fn the_transcript_can_open_while_the_composer_waits_for_saved_text(cx: &mut TestAppContext) {
        let (hub, feeds) = open(cx);
        let editor = EditorReads::new(&hub, &"w".into(), &"s".into());
        let mut controls = protocol::fixtures::open_chat("s");
        let mut meta = protocol::fixtures::chat_meta("s");
        feeds.controls.send(rrpc::encode(&controls).unwrap()).unwrap();
        cx.run_until_parked();
        assert_eq!(editor.selected().unwrap(), None);
        feeds.meta.send(rrpc::encode(&meta).unwrap()).unwrap();
        cx.run_until_parked();
        let first = editor.selected().unwrap().unwrap();
        assert_eq!(editor.composer(&first), Ok(None));

        meta.reading.reply_seq = protocol::model::Seq::FIRST;
        feeds.meta.send(rrpc::encode(&meta).unwrap()).unwrap();
        feeds.draft.send(draft("s")).unwrap();
        cx.run_until_parked();
        assert_eq!(editor.composer(&first), Ok(None));
        let current = editor.selected().unwrap().unwrap();
        assert_eq!(editor.composer(&current).unwrap().unwrap().draft.text, "keep this");

        controls.rev = Rev::new(2);
        feeds.controls.send(rrpc::encode(&controls).unwrap()).unwrap();
        cx.run_until_parked();
        assert_eq!(editor.composer(&current), Ok(None));
        assert_eq!(editor.selected().unwrap().unwrap().controls.rev, controls.rev);
    }

    #[gpui_kit::test]
    fn reconnect_waits_for_both_reads_even_when_the_selection_is_unchanged(cx: &mut TestAppContext) {
        let (hub, first) = open(cx);
        let editor = EditorReads::new(&hub, &"w".into(), &"s".into());
        first.send_chat();
        first.draft.send(draft("s")).unwrap();
        cx.run_until_parked();
        let previous = editor.selected().unwrap().unwrap();
        assert!(editor.composer(&previous).unwrap().is_some());

        let (connection, feeds) = connect(cx);
        hub.carry_on_to(&connection);
        feeds.meta.send(rrpc::encode(protocol::fixtures::chat_meta("s")).unwrap()).unwrap();
        feeds.draft.send(draft("s")).unwrap();
        cx.run_until_parked();
        assert_eq!(editor.selected(), Ok(None));
        assert_eq!(editor.composer(&previous), Ok(None));

        feeds.controls.send(rrpc::encode(protocol::fixtures::open_chat("s")).unwrap()).unwrap();
        cx.run_until_parked();
        let current = editor.selected().unwrap().unwrap();
        assert_eq!(editor.composer(&previous), Ok(None));
        assert!(editor.composer(&current).unwrap().is_some());
    }

    #[gpui_kit::test]
    fn leaving_while_the_draft_is_pending_releases_all_three_watches(cx: &mut TestAppContext) {
        let (hub, feeds) = open(cx);
        let editor = EditorReads::new(&hub, &"w".into(), &"s".into());
        feeds.send_chat();
        cx.run_until_parked();
        assert!(editor.selected().unwrap().is_some());
        assert_eq!(feeds.readers(), [2; 3]);
        drop(editor);
        cx.run_until_parked();
        // Only the peer's channels remain.
        assert_eq!(feeds.readers(), [1; 3]);
    }

    #[gpui_kit::test]
    fn the_wrong_draft_does_not_hide_a_valid_chat(cx: &mut TestAppContext) {
        let (hub, feeds) = open(cx);
        let editor = EditorReads::new(&hub, &"w".into(), &"s".into());
        feeds.draft.send(draft("other")).unwrap();
        cx.run_until_parked();
        assert_eq!(editor.selected().unwrap(), None);
        feeds.send_chat();
        cx.run_until_parked();
        let chat = editor.selected().unwrap().unwrap();
        assert_eq!(editor.composer(&chat), Err(Error::Malformed));
        assert_eq!(editor.selected(), Ok(Some(chat)));
    }

    #[gpui_kit::test]
    fn both_reads_must_belong_to_the_requested_chat_and_workspace(cx: &mut TestAppContext) {
        for wrong_meta in [true, false] {
            let (hub, feeds) = open(cx);
            let editor = EditorReads::new(&hub, &"w".into(), &"s".into());
            let mut controls = protocol::fixtures::open_chat("s");
            let mut meta = protocol::fixtures::chat_meta("s");
            if wrong_meta {
                meta.workspace_id = "other".into();
            } else {
                controls.id = "other".into();
            }
            feeds.meta.send(rrpc::encode(meta).unwrap()).unwrap();
            feeds.controls.send(rrpc::encode(controls).unwrap()).unwrap();
            cx.run_until_parked();
            assert_eq!(editor.selected(), Err(Error::Malformed));
        }
    }
}
