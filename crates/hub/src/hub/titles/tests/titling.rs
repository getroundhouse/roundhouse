use std::path::Path;
use std::sync::Arc;

use protocol::attachment::{Attachment, AttachmentBytes, MediaType};
use protocol::client::sessions::SessionRename;
use protocol::client::titles::{ChatsClient, RenameOutcome, WorkspacesClient};
use protocol::client::workspaces::WorkspaceRename;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{AttachmentId, Session, SessionId, TitleSource, Workspace};
use protocol::prompt::Prompt;
use protocol::worker::{TitleFor, WorkerRequest};

use crate::attachment_files::FileFor;
use crate::hub::Hub;
use crate::hub::stand_in_workers::{Asked, TIMEOUT, a_chat, hub_with_stand_in_workers, titling};
use crate::store::AddedBy;

pub(super) fn answering(title: &str) -> impl Fn(&TitleFor) -> Result<String, ApiError> + Send + 'static {
    let title = title.to_string();
    move |_| Ok(title.clone())
}

pub(super) fn no_title() -> ApiError {
    ApiError::new(ErrorCode::Worker, "the CLI gave no title")
}

/// Until a test says how its worker answers a call for a title, the answer can't be read as one.
pub(super) struct Named {
    pub(super) hub: Arc<Hub>,
    pub(super) asked: Arc<Asked>,
    pub(super) made: Workspace,
    pub(super) chat: Session,
}

impl Named {
    pub(super) async fn new(dir: &Path) -> Self {
        let (hub, asked) = hub_with_stand_in_workers(dir);
        let (made, chat) = a_chat(&hub).await;
        Self { hub, asked, made, chat }
    }

    pub(super) fn answers(&self, title: impl Fn(&TitleFor) -> Result<String, ApiError> + Send + 'static) {
        titling(&self.hub, &self.made.id, &self.asked, title);
    }

    pub(super) async fn prompt(&self, chat: &SessionId, prompt: Prompt<AttachmentId>) {
        self.hub.session_prompt(chat.clone(), None, prompt, None).await.unwrap();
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

    pub(super) fn calls(&self) -> Vec<TitleFor> {
        self.asked
            .requests(|request| if let WorkerRequest::TitleFor(call) = request { Some(call.clone()) } else { None })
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

pub(super) fn images(call: &TitleFor) -> Vec<(Attachment, Vec<u8>)> {
    call.images.iter().map(|image| (image.attachment.clone(), image.data.as_slice().to_vec())).collect()
}

pub(super) fn png() -> Vec<u8> {
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    png.resize(300, 7);
    png
}

pub(super) struct LetGo(std::sync::mpsc::Sender<()>);

impl LetGo {
    pub(super) fn now(&self) {
        self.0.send(()).unwrap();
    }
}

/// Answers only once the test lets it go, holding the stand-in's task, which only a test on more than one thread can
/// do. One never let go answers that it waited too long, at twice what a test gives a rename, so a rename that waits
/// fails first.
pub(super) fn held(title: &str) -> (LetGo, impl Fn(&TitleFor) -> Result<String, ApiError> + Send + 'static) {
    let (let_go, waiting) = std::sync::mpsc::channel();
    let title = title.to_string();
    let answer = move |_: &TitleFor| {
        tokio::task::block_in_place(|| waiting.recv_timeout(TIMEOUT * 2))
            .map_err(|_| ApiError::new(ErrorCode::Worker, "the test never let the call for a title go"))?;
        Ok(title.clone())
    };
    (LetGo(let_go), answer)
}

impl Named {
    pub(super) async fn rename_workspace(&self, text: &str) {
        let client = self.hub.seven_for_test("desktop", tokio::runtime::Handle::current());
        let request = WorkspaceRename { id: self.made.id.clone(), title: text.into() };
        let outcome = WorkspacesClient::new(client).rename(request).await.unwrap();
        assert!(matches!(outcome, RenameOutcome::Renamed(saved) if saved.value.0.as_str() == text));
    }

    pub(super) async fn rename_chat(&self, text: &str) {
        let client = self.hub.seven_for_test("desktop", tokio::runtime::Handle::current());
        let request = SessionRename { id: self.chat.id.clone(), title: text.into() };
        let outcome = ChatsClient::new(client).rename(request).await.unwrap();
        assert!(matches!(outcome, RenameOutcome::Renamed(saved) if saved.value.0.as_str() == text));
    }
}
