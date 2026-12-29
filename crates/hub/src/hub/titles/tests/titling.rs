use std::path::Path;
use std::sync::Arc;

use parking_lot::Mutex;
use protocol::attachment::{Attachment, AttachmentBytes, MediaType};
use protocol::client::sessions::SessionRename;
use protocol::client::titles::{ChatsClient, RenameOutcome};
use protocol::client::workspaces::{WorkspaceRename, WorkspacesClient};
use protocol::client::{ApiError, ErrorCode};
use protocol::event::EventBody;
use protocol::event::titles::ChatTitleCheck;
use protocol::model::{AttachmentId, Seq, Session, SessionId, TitleSource, Workspace};
use protocol::prompt::Prompt;
use protocol::worker::one_off::{CheckTitle, TitleReply};
use test_worker::WorkerAnswer;

use crate::attachment_files::FileFor;
use crate::hub::Hub;
use crate::hub::stand_in_workers::{
    Asked, TIMEOUT, a_chat, first_prompt, first_reply, hub_with_stand_in_workers, sends, titling,
};
use crate::store::AddedBy;

/// Until a test says how its worker answers a call for a title, the answer is empty, so it isn't taken for one.
pub(super) struct Named {
    pub(super) hub: Arc<Hub>,
    pub(super) asked: Arc<Asked>,
    pub(super) made: Workspace,
    pub(super) chat: Session,
}

impl Hub {
    pub(in crate::hub) fn title_events(&self, id: &SessionId) -> Vec<(Seq, ChatTitleCheck)> {
        self.store
            .read_events(id, Seq::FIRST, u32::MAX, u64::MAX, false)
            .unwrap()
            .into_iter()
            .filter_map(|event| {
                let EventBody::ChatTitleChecked(check) = event.body else { return None };
                Some((event.seq, *check))
            })
            .collect()
    }
}

impl Named {
    pub(super) async fn new(dir: &Path) -> Self {
        let (hub, asked) = hub_with_stand_in_workers(dir);
        let (made, chat) = a_chat(&hub).await;
        Self { hub, asked, made, chat }
    }

    pub(super) fn answers(&self, title: &'static str) {
        titling(&self.asked, &self.made.id, move |_| Ok(title.to_owned()));
    }

    pub(super) fn refuses(&self) {
        titling(&self.asked, &self.made.id, |_| Err(ApiError::new(ErrorCode::Worker, "the CLI gave no title")));
    }

    pub(super) fn hold(&self) -> impl FnOnce(TitleReply) + use<> {
        let (send, wait) = tokio::sync::oneshot::channel();
        let wait = Mutex::new(Some(wait));
        self.asked.worker(&self.made.id).on(move |_: &CheckTitle| wait.lock().take().map(WorkerAnswer::Later));
        move |reply| send.send(Ok(reply)).unwrap()
    }

    pub(super) fn updates(
        &self,
        initial: &'static str,
        later: impl Fn(&CheckTitle) -> Option<WorkerAnswer<TitleReply>> + Send + Sync + 'static,
    ) {
        self.asked.worker(&self.made.id).on(move |call: &CheckTitle| {
            if first_prompt(call).is_some() { Some(WorkerAnswer::Now(Ok(first_reply(initial)))) } else { later(call) }
        });
    }

    pub(super) fn title_events(&self) -> Vec<(Seq, ChatTitleCheck)> {
        self.hub.title_events(&self.chat.id)
    }

    pub(super) fn later_calls(&self) -> Vec<CheckTitle> {
        self.calls().into_iter().filter(|c| first_prompt(c).is_none()).collect()
    }

    pub(super) async fn prompt(&self, chat: &SessionId, prompt: Prompt<AttachmentId>) {
        sends(&self.hub, chat, prompt).await;
    }

    pub(super) async fn another_chat(&self) -> Session {
        let unchanged = protocol::capability::settings::Settings::default();
        let agent = protocol::model::AgentKind::Claude;
        self.hub.session_create(self.made.id.clone(), agent, unchanged, None).await.unwrap()
    }

    /// An image is only a PNG's signature, which is all the hub looks at.
    pub(super) async fn add(&self, name: &str, media_type: MediaType) -> Attachment {
        let data = if media_type == MediaType::Png { png() } else { b"error at line 42".to_vec() };
        let (kept_for, id) = (FileFor::Session(self.chat.id.clone()), AttachmentId::from(name.replace('.', "-")));
        let data = AttachmentBytes::new(data);
        self.hub.file_add(kept_for, id, name.into(), media_type, data, AddedBy::Client).await.unwrap()
    }

    pub(super) fn workspace(&self) -> Workspace {
        self.hub.store.get_workspace(&self.made.id).unwrap()
    }

    pub(super) fn session(&self, id: &SessionId) -> Session {
        self.hub.store.get_session(id).unwrap().session
    }

    pub(super) fn calls(&self) -> Vec<CheckTitle> {
        self.asked.requests()
    }

    /// Those of each title asked for with any.
    pub(super) fn images(&self) -> Vec<Vec<(Attachment, Vec<u8>)>> {
        let read = self.asked.worker(&self.made.id).title_images().into_iter();
        read.map(|images| images.into_iter().map(|image| (image.attachment, image.data.into_vec())).collect()).collect()
    }

    pub(super) async fn asked_for(&self, count: usize) {
        let made = format!("timed out waiting for {count} calls for a title");
        waiting::task::until(TIMEOUT, made, || self.calls().len() >= count).await;
    }

    pub(super) async fn generated(&self, id: &SessionId) {
        let titled = || self.session(id).title_source == TitleSource::Generated;
        waiting::task::until(TIMEOUT, "timed out waiting for the chat's generated title", titled).await;
    }
}

pub(super) fn png() -> Vec<u8> {
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    png.resize(300, 7);
    png
}

impl Named {
    pub(super) async fn rename_workspace(&self, text: &str) {
        let client = self.hub.seven_for_test("desktop", tokio::runtime::Handle::current());
        let request = WorkspaceRename { id: self.made.id.clone(), title: text.into() };
        let outcome = WorkspacesClient::new(client).rename(request).await.unwrap();
        assert_eq!(outcome, RenameOutcome::Renamed);
    }

    pub(super) async fn rename_chat(&self, text: &str) {
        let client = self.hub.seven_for_test("desktop", tokio::runtime::Handle::current());
        let request = SessionRename { id: self.chat.id.clone(), title: text.into() };
        let outcome = ChatsClient::new(client).rename(request).await.unwrap();
        assert_eq!(outcome, RenameOutcome::Renamed);
    }
}
