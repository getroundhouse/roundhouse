use protocol::client::background::BackgroundWork;
use protocol::client::chat_lists::{ChatList, ChatNeeds, NeedsChange};
use protocol::client::chat_references::Reference;
use protocol::client::chats::{ChatCreate, ChatMeta, ChatRefusal, ChatRename, Chats, MarkRead, MarkUnread};
use protocol::client::titles::RenameRefusal;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{AgentKind, ChatId, FollowEnd, FollowId, WorkspaceId};
use rrpc::{Context, Error, Feed, HandlerResult};

use super::chat_lists::expiration;
use super::lists::failure;
use super::rpc::Service;
use super::watch_rows::replacement;
use crate::store::{Store, TitleTarget};

impl Chats for Service {
    async fn list(&self, cx: Context, workspace: WorkspaceId) -> rrpc::Result<Feed<ChatList, ChatList>> {
        let hub = self.hub.clone();
        let id = workspace.clone();
        self.watch_rows(
            cx,
            move |store| store.watch_chats(&id),
            move |store, scan| store.chat_list(scan, workspace.clone(), |c| expiration(&hub, &workspace, c)),
            replacement,
        )
        .await
    }

    async fn notification_candidates(&self, cx: Context) -> rrpc::Result<Feed<ChatNeeds, NeedsChange>> {
        self.watch_rows(cx, Store::watch_needs, Store::chat_needs, ChatNeeds::changes).await
    }

    async fn background(&self, cx: Context, id: ChatId) -> rrpc::Result<Feed<BackgroundWork, BackgroundWork>> {
        let key = id.clone();
        self.watch_rows(
            cx,
            move |store| store.watch_background(&key),
            move |store, scan| store.background(scan, &id),
            replacement,
        )
        .await
    }

    async fn reference(&self, cx: Context, id: ChatId) -> rrpc::Result<Feed<Reference, Reference>> {
        let key = id.clone();
        self.watch_rows(
            cx,
            move |store| store.watch_chat(&key),
            move |store, scan| store.chat_reference(scan, &id),
            replacement,
        )
        .await
    }

    async fn meta(&self, cx: Context, id: ChatId) -> rrpc::Result<Feed<ChatMeta, ChatMeta>> {
        let key = id.clone();
        self.watch_rows(
            cx,
            move |store| store.watch_meta(&key),
            move |store, scan| store.chat_meta(scan, &id),
            replacement,
        )
        .await
    }

    async fn create(&self, cx: Context, request: ChatCreate) -> HandlerResult<Result<(), ChatRefusal>> {
        self.edit_chat(cx, self.hub.create_chat(request)).await
    }

    async fn ensure_open(
        &self,
        cx: Context,
        workspace: WorkspaceId,
        agent: AgentKind,
    ) -> HandlerResult<Result<ChatId, ChatRefusal>> {
        self.edit_chat(cx, self.hub.ensure_open_chat(workspace, agent, |_| true)).await
    }

    async fn close(&self, cx: Context, id: ChatId) -> HandlerResult<Result<(), ChatRefusal>> {
        self.edit_chat(cx, self.hub.close_chat(id)).await
    }

    async fn reopen(&self, cx: Context, id: ChatId) -> HandlerResult<Result<(), ChatRefusal>> {
        self.edit_chat(cx, self.hub.reopen_chat(id)).await
    }

    async fn rename(&self, cx: Context, request: ChatRename) -> HandlerResult<Result<(), RenameRefusal>> {
        self.rename_title(cx, TitleTarget::Chat(request.id), &request.title).await
    }

    async fn mark_read(&self, cx: Context, request: MarkRead) -> HandlerResult<Result<(), ChatRefusal>> {
        self.edit_chat(
            cx,
            self.hub.committing(move |store| store.mark_read(&request.id, request.through_seq).map(|_| ())),
        )
        .await
    }

    async fn mark_unread(&self, cx: Context, request: MarkUnread) -> HandlerResult<Result<(), ChatRefusal>> {
        self.edit_chat(cx, self.hub.committing(move |store| store.mark_unread(&request.id).map(|_| ()))).await
    }

    async fn cancel_follow(&self, cx: Context, id: ChatId, follow: FollowId) -> HandlerResult<Result<(), ChatRefusal>> {
        self.edit_chat(cx, self.hub.call_off(&id, &follow, FollowEnd::CalledOffByPerson)).await
    }
}

pub(super) fn gone(error: &ApiError) -> Error {
    if error.code == ErrorCode::NotFound { Error::Expired } else { failure(error.code) }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use protocol::capability::settings::Effort;
    use protocol::client::chats::{ChatsClient, InitialSettings};
    use rrpc::Update;
    use tokio::runtime::Handle;
    use waiting::task::for_signal;

    use super::*;
    use crate::hub::Hub;
    use crate::hub::tests::{hub_in, hub_in_again};
    use crate::store::tests::another_workspace;

    fn client(hub: &Arc<Hub>, device: &str) -> ChatsClient {
        ChatsClient::new(hub.seven_for_test(device, Handle::current()))
    }

    fn request() -> ChatCreate {
        ChatCreate {
            id: "1c1d6406-ed25-4534-ab88-4a565fb4b35a".into(),
            request_id: "create".into(),
            workspace_id: "w".into(),
            agent: AgentKind::Claude,
            settings: InitialSettings { effort: Some(Effort::Low), ..InitialSettings::default() },
        }
    }

    #[tokio::test]
    async fn background_updates_keep_open_follows_and_report_tasks_even_while_idle() {
        use protocol::event::{AgentTask, TaskKind};
        use protocol::worker::executions::WorkerEvent;

        let dir = tempfile::tempdir().unwrap();
        let hub = hub_in(dir.path());
        let api = client(&hub, "phone");
        let id = ChatId::from("s");
        assert!(matches!(api.background("missing".into()).snapshot().await, Err(Error::Expired)));
        let mut watch = api.background(id.clone()).watch().await.unwrap();
        assert_eq!(watch.initial, BackgroundWork::default());
        assert!(!hub.has_scheduler(&id));

        let follow = hub.store().start_follow(&protocol::fixtures::pull_request_wait("checks")).unwrap();
        let mut expected = BackgroundWork { tasks: vec![], follows: vec![follow.into()] };
        let Update::Value(work) = for_signal("the new follow", watch.next()).await.unwrap() else {
            panic!("expected a replacement");
        };
        assert_eq!(work, expected);
        let command = AgentTask::new("check", TaskKind::Command);
        let child = AgentTask { part_of: Some("worker".into()), ..AgentTask::new("tail", TaskKind::Monitor) };
        for tasks in [vec![command.clone(), child], vec![command], vec![]] {
            let mut execution = hub_scheduling::testing::idle();
            execution.tasks.clone_from(&tasks);
            hub.store().hears("s", WorkerEvent::ExecutionChanged(Box::new(execution)));
            let Update::Value(work) = for_signal("the changed task list", watch.next()).await.unwrap() else {
                panic!("expected a replacement");
            };
            expected.tasks = tasks;
            assert_eq!(work, expected);
        }
    }

    #[tokio::test]
    async fn the_hub_remembers_a_create_request_even_after_chat_deletion_and_restart() {
        let dir = tempfile::tempdir().unwrap();
        let request = request();
        let id = request.id.clone();
        {
            let hub = hub_in(dir.path());
            let desktop = client(&hub, "desktop");
            let phone = client(&hub, "phone");
            hub.store().workspace_ready(&request.workspace_id, "/w", &"alder".into(), "main").unwrap();
            let mut watch = phone.list(request.workspace_id.clone()).watch().await.unwrap();
            assert_eq!(watch.initial.chats.len(), 1);

            drop(desktop.create(request.clone()).enqueue().unwrap());
            let Update::Value(list) = for_signal("the new chat", watch.next()).await.unwrap() else { panic!() };
            assert_eq!(list.chats.len(), 2);
            assert!(list.chats.iter().any(|chat| chat.id == id));
            let rev = hub.store().current_rev().unwrap();
            phone.create(request.clone()).await.unwrap().unwrap();
            assert_eq!(hub.store().current_rev().unwrap(), rev);
            assert_eq!(hub.store().chat_selection(&id).unwrap().effort, Effort::Low);
            assert!(!hub.has_scheduler(&id));
            assert!(!hub.has_workspace_lifecycle(&request.workspace_id));
            assert_eq!(hub.status().workers, 0);

            desktop.close(id.clone()).await.unwrap().unwrap();
            assert!(matches!(phone.reopen(id.clone()).await.unwrap(), Err(ChatRefusal::Missing(_))));
            let other = ChatCreate { request_id: "new".into(), ..request.clone() };
            assert!(matches!(phone.create(other).await.unwrap(), Err(ChatRefusal::Conflict(_))));
            assert!(!hub.has_scheduler(&id));
        }
        let hub = hub_in_again(dir.path());
        let phone = client(&hub, "phone");
        phone.create(request).await.unwrap().unwrap();
        assert!(matches!(hub.store().chat(&id), Err(crate::store::StoreError::NotFound { .. })));
    }

    #[tokio::test]
    async fn a_chat_id_and_its_request_cannot_be_reassigned() {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_in(dir.path());
        let api = client(&hub, "desktop");
        let create = request();
        let other = WorkspaceId::from("other");
        another_workspace(hub.store(), other.as_str());
        for workspace in [&create.workspace_id, &other] {
            hub.store().workspace_ready(workspace, "/w", &"alder".into(), "main").unwrap();
        }
        for invalid in [
            ChatCreate { id: "../outside".into(), ..create.clone() },
            ChatCreate { id: create.id.as_str().to_uppercase().into(), ..create.clone() },
            ChatCreate { request_id: "".into(), ..create.clone() },
        ] {
            assert!(matches!(api.create(invalid).await.unwrap(), Err(ChatRefusal::Invalid(_))));
        }

        let phone = client(&hub, "phone");
        let (first, retry) = tokio::join!(api.create(create.clone()), phone.create(create.clone()));
        assert_eq!((first.unwrap(), retry.unwrap()), (Ok(()), Ok(())));
        let rev = hub.store().current_rev().unwrap();
        for conflict in [
            ChatCreate { request_id: "different".into(), ..create.clone() },
            ChatCreate { id: "d9331fee-199d-4431-85fd-65a9be150b11".into(), ..create.clone() },
            ChatCreate { settings: InitialSettings::default(), ..create.clone() },
            ChatCreate { workspace_id: other.clone(), ..create.clone() },
            ChatCreate { request_id: "different".into(), workspace_id: other.clone(), ..create.clone() },
        ] {
            assert!(matches!(phone.create(conflict).await.unwrap(), Err(ChatRefusal::Conflict(_))));
        }
        assert_eq!(hub.store().current_rev().unwrap(), rev);
        assert_eq!(hub.store().chat(&create.id).unwrap().workspace_id, create.workspace_id);
        assert!(hub.store().chats(&other).unwrap().is_empty());
    }

    #[tokio::test]
    async fn two_devices_opening_an_empty_workspace_choose_one_chat_and_start_no_work() {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_in(dir.path());
        let workspace = WorkspaceId::from("empty");
        another_workspace(hub.store(), workspace.as_str());
        hub.store().workspace_ready(&workspace, "/empty", &"birch".into(), "main").unwrap();
        let desktop = client(&hub, "desktop");
        let phone = client(&hub, "phone");
        assert!(desktop.list(workspace.clone()).snapshot().await.unwrap().chats.is_empty());

        let (first, second) = tokio::join!(
            desktop.ensure_open(workspace.clone(), AgentKind::Claude),
            phone.ensure_open(workspace.clone(), AgentKind::Claude)
        );

        let id = first.unwrap().unwrap();
        assert_eq!(second.unwrap().unwrap(), id);
        let list = desktop.list(workspace.clone()).snapshot().await.unwrap();
        assert_eq!(list.chats.len(), 1);
        assert_eq!(list.chats[0].id, id);
        assert!(!hub.has_scheduler(&id));
        assert!(!hub.has_workspace_lifecycle(&workspace));
        assert_eq!(hub.status().workers, 0);
    }
}
