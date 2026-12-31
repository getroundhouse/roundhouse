use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use client_core::{Hub, ListWatch, SelectedChat};
use gpui_kit::{Context, Task};
use protocol::client::chat_controls::ChatControlState;
use protocol::client::chat_drafts::{ChatDraftsClient, KeptDraft};
use protocol::client::chats::ChatMeta;
use protocol::model::{ChatId, WorkspaceId};
use rrpc::Error;

use crate::follow_list;

/// The selected chat can open before the saved draft arrives. Dropping the editor releases all three reads.
pub struct EditorReads {
    id: ChatId,
    workspace: WorkspaceId,
    controls: ListWatch<ChatControlState>,
    meta: ListWatch<ChatMeta>,
    selected: RefCell<Option<Arc<SelectedChat>>>,
    composer: ListWatch<KeptDraft>,
    follows: Vec<Task<()>>,
}

impl EditorReads {
    fn new(hub: &Hub, workspace: &WorkspaceId, id: &ChatId) -> Self {
        Self {
            id: id.clone(),
            workspace: workspace.clone(),
            controls: hub.open_chat(id),
            meta: hub.chat_meta(id),
            selected: RefCell::default(),
            composer: ListWatch::new(hub.client::<ChatDraftsClient>().composer(id.clone())),
            follows: Vec::new(),
        }
    }

    /// `changed` reads the view's current editor, so an update on its way can't bring back the one before.
    pub fn follow<V: 'static>(
        hub: &Hub,
        workspace: &WorkspaceId,
        id: &ChatId,
        cx: &mut Context<V>,
        changed: fn(&mut V, &mut Context<V>),
    ) -> Rc<Self> {
        let mut reads = Self::new(hub, workspace, id);
        reads.follows = vec![
            follow_list(reads.controls.clone(), cx, move |view, _, cx| changed(view, cx)),
            follow_list(reads.meta.clone(), cx, move |view, _, cx| changed(view, cx)),
            follow_list(reads.composer.clone(), cx, move |view, _, cx| changed(view, cx)),
        ];
        Rc::new(reads)
    }

    pub fn id(&self) -> &ChatId {
        &self.id
    }

    /// Nothing until both reads have arrived. Only [`Error::Expired`] says the hub no longer has the chat.
    pub fn selected(&self) -> rrpc::Result<Option<Arc<SelectedChat>>> {
        // Deleting a chat ends all three reads, in any order.
        if self.composer.fresh() == Err(Error::Expired) {
            return Err(Error::Expired);
        }
        let (Some(controls), Some(meta)) = (self.controls.fresh()?, self.meta.fresh()?) else {
            return Ok(None);
        };
        if controls.id != self.id
            || controls.workspace_id != self.workspace
            || meta.id != self.id
            || meta.workspace_id != self.workspace
        {
            return Err(Error::Malformed);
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
            return Err(Error::Malformed);
        }
        Ok(draft)
    }
}

#[cfg(test)]
mod tests {
    use client_core::stand_in_hub::{self, Feed};
    use gpui_kit::{AppContext as _, TestAppContext};
    use protocol::client::v7::ClientToHub;
    use protocol::fixtures::{chat_meta, open_chat};
    use protocol::model::{Draft, Rev};
    use rrpc::{Delivery, Opening, Result, Task};

    use super::*;

    const READS: [&str; 3] = ["ChatControls.state", "Chats.meta", "ChatDrafts.composer"];
    const CONTROLS: usize = 0;
    const META: usize = 1;
    const DRAFT: usize = 2;

    struct Peer([flume::Receiver<Result<Delivery>>; 3]);

    impl rrpc::Link for Peer {
        fn enqueue(&self, _: rrpc::Request) -> Result<rrpc::Pending<Vec<u8>>> {
            panic!("unexpected command")
        }

        fn exchange(&self, request: rrpc::Request) -> Task<'_, Opening> {
            let read = READS.iter().position(|name| *name == request.method.name).unwrap();
            let feed = self.0[read].clone();
            Box::pin(async move {
                let Delivery::Value(initial, _) = feed.recv_async().await.map_err(|_| Error::Disconnected)?? else {
                    return Err(Error::Malformed);
                };
                Ok(Opening::Accepted { initial, through: 1, next: Some(Box::new(Feed(feed))) })
            })
        }
    }

    struct Feeds([flume::Sender<Result<Delivery>>; 3]);

    impl Feeds {
        fn send(&self, read: usize, value: impl rrpc::minicbor::Encode<()>) {
            self.0[read].send(Ok(Delivery::Value(rrpc::encode(value).unwrap(), 2))).unwrap();
        }

        fn send_all(&self) {
            self.send(CONTROLS, open_chat("s"));
            self.send(META, chat_meta("s"));
            self.send(DRAFT, draft("s"));
        }

        fn readers(&self) -> [usize; 3] {
            self.0.each_ref().map(flume::Sender::receiver_count)
        }
    }

    fn connect(cx: &TestAppContext) -> (client_core::Connection, Feeds) {
        let feeds = [(); 3].map(|()| flume::unbounded());
        let background = cx.background_executor.clone();
        let client = ClientToHub::client(Peer(feeds.each_ref().map(|(_, receive)| receive.clone())));
        let connection = stand_in_hub::reading_on(client, move |work| Box::new(background.spawn(work)));
        (connection, Feeds(feeds.map(|(send, _)| send)))
    }

    fn open(cx: &TestAppContext) -> (Hub, Feeds, EditorReads) {
        let (connection, feeds) = connect(cx);
        let hub = Hub::caught_up_on(&connection);
        let editor = EditorReads::new(&hub, &"w".into(), &"s".into());
        (hub, feeds, editor)
    }

    fn draft(id: &str) -> KeptDraft {
        let draft = Draft { text: "keep this".into(), ..Draft::default() };
        KeptDraft { id: id.into(), rev: Rev::new(1), draft }
    }

    #[gpui_kit::test]
    fn the_transcript_can_open_while_the_composer_waits_for_saved_text(cx: &mut TestAppContext) {
        let (_hub, feeds, editor) = open(cx);
        let (mut controls, mut meta) = (open_chat("s"), chat_meta("s"));
        feeds.send(CONTROLS, &controls);
        cx.run_until_parked();
        assert_eq!(editor.selected().unwrap(), None);
        feeds.send(META, &meta);
        cx.run_until_parked();
        let first = editor.selected().unwrap().unwrap();
        assert_eq!(editor.composer(&first), Ok(None));

        meta.reading.reply_seq = protocol::model::Seq::FIRST;
        feeds.send(META, &meta);
        feeds.send(DRAFT, draft("s"));
        cx.run_until_parked();
        assert_eq!(editor.composer(&first), Ok(None));
        let current = editor.selected().unwrap().unwrap();
        assert_eq!(editor.composer(&current).unwrap().unwrap().draft.text, "keep this");

        controls.rev = Rev::new(2);
        feeds.send(CONTROLS, &controls);
        cx.run_until_parked();
        assert_eq!(editor.composer(&current), Ok(None));
        assert_eq!(editor.selected().unwrap().unwrap().controls.rev, controls.rev);
    }

    #[gpui_kit::test]
    fn reconnect_waits_for_both_reads_even_when_the_selection_is_unchanged(cx: &mut TestAppContext) {
        let (hub, first, editor) = open(cx);
        first.send_all();
        cx.run_until_parked();
        let previous = editor.selected().unwrap().unwrap();
        assert!(editor.composer(&previous).unwrap().is_some());

        let (connection, feeds) = connect(cx);
        hub.carry_on_to(&connection);
        feeds.send(META, chat_meta("s"));
        feeds.send(DRAFT, draft("s"));
        cx.run_until_parked();
        assert_eq!(editor.selected(), Ok(None));
        assert_eq!(editor.composer(&previous), Ok(None));

        feeds.send(CONTROLS, open_chat("s"));
        cx.run_until_parked();
        let current = editor.selected().unwrap().unwrap();
        assert_eq!(editor.composer(&previous), Ok(None));
        assert!(editor.composer(&current).unwrap().is_some());
    }

    #[gpui_kit::test]
    fn leaving_while_the_draft_is_pending_releases_all_three_watches(cx: &mut TestAppContext) {
        let (connection, feeds) = connect(cx);
        let hub = Hub::caught_up_on(&connection);
        let view = cx.new(|cx| Some(EditorReads::follow(&hub, &"w".into(), &"s".into(), cx, |_, cx| cx.notify())));
        feeds.send(CONTROLS, open_chat("s"));
        feeds.send(META, chat_meta("s"));
        cx.run_until_parked();
        assert_eq!(feeds.readers(), [2; 3]);
        view.update(cx, |editor, _| *editor = None);
        cx.run_until_parked();
        // Only the peer's channels remain.
        assert_eq!(feeds.readers(), [1; 3]);
    }

    #[gpui_kit::test]
    fn any_read_can_say_a_chat_was_deleted_and_no_other_failure_can(cx: &mut TestAppContext) {
        for error in [Error::Expired, Error::Unauthorized, Error::Timeout] {
            for read in [CONTROLS, META, DRAFT] {
                let (_hub, feeds, editor) = open(cx);
                feeds.send_all();
                cx.run_until_parked();
                let chat = editor.selected().unwrap().unwrap();
                feeds.0[read].send(Err(error)).unwrap();
                cx.run_until_parked();
                let still_shows = read == DRAFT && error != Error::Expired;
                assert_eq!(editor.selected(), if still_shows { Ok(Some(chat.clone())) } else { Err(error) });
                assert_eq!(editor.composer(&chat), Err(error));
            }
        }
    }

    #[gpui_kit::test]
    fn the_wrong_draft_does_not_hide_a_valid_chat(cx: &mut TestAppContext) {
        let (_hub, feeds, editor) = open(cx);
        feeds.send(DRAFT, draft("other"));
        feeds.send(CONTROLS, open_chat("s"));
        feeds.send(META, chat_meta("s"));
        cx.run_until_parked();
        let chat = editor.selected().unwrap().unwrap();
        assert_eq!(editor.composer(&chat), Err(Error::Malformed));
        assert_eq!(editor.selected(), Ok(Some(chat)));
    }

    #[gpui_kit::test]
    fn both_reads_must_belong_to_the_requested_chat_and_workspace(cx: &mut TestAppContext) {
        let elsewhere = ChatMeta { workspace_id: "other".into(), ..chat_meta("s") };
        for (controls, meta) in [(open_chat("s"), elsewhere), (open_chat("other"), chat_meta("s"))] {
            let (_hub, feeds, editor) = open(cx);
            feeds.send(META, meta);
            feeds.send(CONTROLS, controls);
            cx.run_until_parked();
            assert_eq!(editor.selected(), Err(Error::Malformed));
        }
    }
}
