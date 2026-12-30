use std::sync::Arc;

use protocol::client::related_records::{Change, Snapshot, Update};
use protocol::client_to_hub::INITIAL_READ;
use protocol::model::{ChatId, Level, Rev};
use rrpc::{Context, Error, Feed};
use tokio::sync::broadcast::error::RecvError;

use super::chats::gone;
use super::rpc::Service;
use crate::hub::{Followed, Following, Hub, Notices};
use crate::store::View;

impl Service {
    pub(super) async fn related_records(&self, cx: Context, id: ChatId) -> rrpc::Result<Feed<Snapshot, Update>> {
        self.scan_until(cx.open_deadline(), |_| async {
            let watching = cx.watching().then(|| (self.hub.subscribe_feed(), self.hub.watch(View::Starts(id.clone()))));
            let initial = list(&self.hub, &id).await?;
            let listed = initial.rev;
            let feed = Feed::new(initial, listed.get());
            let Some((notices, starts)) = watching else { return Ok(feed) };
            Ok(feed.follow(RecordsWatch {
                _following: self.hub.follow([Followed::Chat(id.clone())]),
                service: self.clone(),
                id: id.clone(),
                notices,
                starts,
                listed,
                through: listed,
            }))
        })
        .await
    }
}

async fn list(hub: &Hub, chat: &ChatId) -> rrpc::Result<Snapshot> {
    hub.related_records(chat.clone()).await.map_err(|e| gone(&e))
}

struct RecordsWatch {
    _following: Following,
    service: Service,
    id: ChatId,
    notices: Notices,
    starts: tokio::sync::watch::Receiver<()>,
    listed: Rev,
    through: Rev,
}

impl rrpc::FeedSource<Update> for RecordsWatch {
    async fn next(&mut self) -> rrpc::Result<rrpc::Change<Update>> {
        let mut revoked = self.service.access.revoked().clone();
        let value = tokio::select! {
            biased;
            ended = revoked.wait_for(|value| *value) => return Err(if ended.is_ok() { Error::Unauthorized } else { Error::Unavailable }),
            value = self.receive() => value?,
        };
        self.service.access.registered()?;
        Ok(rrpc::Change::Value { value, through: self.through.get() })
    }
}

impl RecordsWatch {
    async fn receive(&mut self) -> rrpc::Result<Update> {
        let level = Level::Chat { id: self.id.clone() };
        loop {
            let received = tokio::select! {
                result = self.starts.changed() => {
                    result.map_err(|_| Error::Disconnected)?;
                    break;
                }
                received = self.notices.recv() => received,
            };
            let notice = match received {
                Ok(notice) if notice.level().as_ref() == Some(&level) => Arc::unwrap_or_clone(notice),
                Ok(_) => continue,
                Err(RecvError::Closed) => return Err(Error::Disconnected),
                Err(RecvError::Lagged(_)) => break,
            };
            let change = Change::try_from(notice)?;
            if change.rev() <= self.listed {
                continue;
            }
            // Different records can be announced out of commit order. Only a list covers
            // every record through its revision, so a late notice can't simply be dropped.
            if change.rev() < self.through {
                break;
            }
            self.through = change.rev();
            return Ok(Update::Changed(change));
        }

        self.notices = self.service.hub.subscribe_feed();
        self.starts.borrow_and_update();
        let until = tokio::time::Instant::now().into_std() + INITIAL_READ;
        let snapshot = self.service.scan_until(until, |_| list(&self.service.hub, &self.id)).await?;
        self.listed = snapshot.rev;
        self.through = snapshot.rev;
        Ok(Update::Replace(snapshot))
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use protocol::capability::output::TodoList;
    use protocol::capability::setup::{ServerState, ServerTool, ToolServerState};
    use protocol::client::HubNotice;
    use protocol::client::related_records::Removed;
    use protocol::client::transcripts::{Transcripts, TranscriptsClient};
    use protocol::client::v7::ClientToHub;
    use protocol::event::EventBody;
    use protocol::fixtures::{self, observed};
    use protocol::model::{
        CacheTtl, ChatQuestion, ContextUsage, ConversationCache, Ending, ObservationKey, PromptCache, SettledBy,
        Subagent,
    };
    use rrpc::{Apply, Delivery, Watch};
    use tokio::time::timeout;
    use waiting::task::for_signal;

    use super::*;
    use crate::hub::tests::hub_in;
    use crate::server::tests::{WAIT, application_session, revocable_service};
    use crate::store::Creation;
    use crate::store::tests::new_chat;

    async fn changed(watch: &mut Watch<Snapshot, Update>) -> Change {
        let previous = watch.through();
        let rrpc::Update::Value(Update::Changed(change)) = timeout(WAIT, watch.next()).await.unwrap().unwrap() else {
            panic!("expected a single changed record")
        };
        assert!(watch.through() > previous);
        assert_eq!(watch.through(), change.rev().get());
        change
    }

    #[tokio::test]
    async fn a_chat_gets_only_its_changes_and_a_fresh_list_when_it_reopens() {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_in(dir.path());
        let connection = hub.updates.clients.connection();
        let (service, _revoke) = revocable_service(hub.clone(), &connection);
        let client_session = application_session(service, None);
        let client = TranscriptsClient::new(client_session.client());
        let id = ChatId::from("s");
        let question = ChatQuestion { question: fixtures::question("Where?", &[], false), context: None };
        let ask = EventBody::QuestionAsked {
            question_id: "q".into(),
            questions: vec![question],
            reply: None,
            withdrawn: None,
        };
        hub.store().append(&id, None, &ask).unwrap();
        hub.seed_reply_heard(&id, &"answer".into(), Ending::ToTheEnd, SettledBy::Device).await.unwrap();
        let other = new_chat("elsewhere", "w");
        hub.store().create_chat(&other, Creation::Seed).unwrap().unwrap();

        let subject = Followed::Chat(id.clone());
        let mut watch = client.related(id.clone()).watch().await.unwrap();
        assert!(hub.followed(&subject));
        assert_eq!(watch.through(), watch.initial.rev.get());
        let expected = hub.related_records(id.clone()).await.unwrap();
        assert_eq!((expected.open_questions.len(), expected.replies_heard.len()), (1, 1));
        assert_eq!(watch.initial, expected);

        let foreign = Subagent { chat_id: other.id, ..fixtures::subagent("other") };
        hub.seed_subagent(&foreign).await.unwrap();
        let proposal = hub.seed_proposal(&fixtures::proposal("plan"), &[]).unwrap();
        let child = hub.seed_subagent(&fixtures::subagent("child")).await.unwrap();
        hub.seed_observation(observed::todos("s", TodoList::default())).await.unwrap();

        let listed = hub.related_records(id.clone()).await.unwrap();
        assert_eq!(changed(&mut watch).await, Change::Proposal(Box::new(proposal)));
        assert_eq!(changed(&mut watch).await, Change::Subagent(child));
        assert_eq!(changed(&mut watch).await, Change::Observation(listed.observations[0].clone()));
        drop(watch);
        waiting::task::until(WAIT, "cancelled records watch still registered", || !hub.followed(&subject)).await;

        let mut reopened = client.related(id.clone()).watch().await.unwrap();
        assert_eq!(reopened.initial, listed);
        let observation = ObservationKey::ChatTodos { chat_id: id.clone() };
        hub.seed_observation_removed(observation).await.unwrap();
        let rev = hub.store().current_rev().unwrap();
        assert_eq!(changed(&mut reopened).await, Change::Removed { chat_id: id.clone(), key: Removed::Todos, rev });
        let fresh = client.related(id.clone()).snapshot().await.unwrap();
        assert_eq!(fresh, hub.related_records(id).await.unwrap());
    }

    async fn apply_next(watch: &mut Watch<Snapshot, Update>, local: &mut Snapshot) -> Snapshot {
        let rrpc::Update::Value(update) = for_signal("a related record", watch.next()).await.unwrap() else {
            panic!("expected a change")
        };
        local.apply(update, watch.through()).unwrap();
        local.clone()
    }

    #[tokio::test]
    async fn a_cache_change_keeps_the_start_and_deleting_the_workspace_keeps_the_cache() {
        use protocol::client::related_records::{Start, Target};
        use protocol::model::{StartedBy, WorkspaceStatus};

        let dir = tempfile::tempdir().unwrap();
        let hub = hub_in(dir.path());
        let connection = hub.updates.clients.connection();
        let (service, _revoke) = revocable_service(hub.clone(), &connection);
        let session = application_session(service, None);
        let client = TranscriptsClient::new(session.client());
        let caller = ChatId::from("s");
        let mut watch = client.related(caller.clone()).watch().await.unwrap();
        let mut local = watch.initial.clone();

        let mut target = fixtures::workspace("target");
        target.started_by = StartedBy::Chat { chat_id: caller.clone(), call: Some("make".into()) };
        target.status = WorkspaceStatus::Archived;
        let placement = crate::store::WorkspacePlacement::local_checkout("/repo");
        let archived = hub.seed_workspace(&target, &placement).unwrap();
        let start = Start { call: "make".into(), target: Target::Workspace(target.id.clone()) };
        let created = apply_next(&mut watch, &mut local).await;
        assert_eq!(created.starts, [start]);

        let cache = ConversationCache {
            held: Some(PromptCache { used_at_ms: 42, ttl: CacheTtl::OneHour, model: None, tokens: 75_000 }),
            worth_telling: true,
        };
        hub.seed_observation(observed::cache("s", cache)).await.unwrap();
        let cached = apply_next(&mut watch, &mut local).await;
        assert_eq!(cached.starts, created.starts);
        assert_eq!(cached.observations.len(), 1);
        assert_eq!(client.related(caller.clone()).snapshot().await.unwrap(), local);

        hub.store().delete_archive(&target.id, archived.rev).unwrap();
        let deleted = apply_next(&mut watch, &mut local).await;
        assert!(deleted.starts.is_empty());
        assert_eq!(deleted.observations, cached.observations);

        hub.seed_observation_removed(ObservationKey::ChatCache { chat_id: caller.clone() }).await.unwrap();
        assert!(apply_next(&mut watch, &mut local).await.observations.is_empty());
        assert_eq!(client.related(caller).snapshot().await.unwrap(), local);
    }

    #[tokio::test]
    async fn the_list_includes_every_chat_observation_with_its_freshness_and_revision() {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_in(dir.path());
        let connection = hub.updates.clients.connection();
        let (service, _revoke) = revocable_service(hub.clone(), &connection);
        let client_session = application_session(service, None);
        let client = TranscriptsClient::new(client_session.client());
        let mut server = ToolServerState::new("tools".into(), ServerState::Connected);
        server.catalog = Arc::from([ServerTool::named("read").unwrap()]);
        let usage = ContextUsage { used_tokens: 1, max_tokens: 2, model_tokens: None, max_set_by: None, parts: vec![] };
        hub.seed_wait(fixtures::pull_request_wait("check")).await.unwrap();
        for item in [
            observed::context("s", usage),
            observed::goal("s", None),
            observed::todos("s", TodoList::default()),
            observed::tool_servers("s", vec![server]),
            observed::cache("s", ConversationCache::worked_out(None, None)),
        ] {
            hub.seed_observation(item).await.unwrap();
        }
        let expected = hub.related_records("s".into()).await.unwrap();

        let snapshot = client.related("s".into()).snapshot().await.unwrap();
        assert!(!hub.followed(&Followed::Chat("s".into())));

        assert_eq!(snapshot.observations.len(), 6);
        assert_eq!(snapshot.rev, expected.rev);
        for item in expected.observations {
            assert!(snapshot.observations.contains(&item), "{item:?}");
        }
    }

    #[tokio::test]
    async fn a_late_notice_and_a_gap_each_relist_before_sending_more_changes() {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_in(dir.path());
        let connection = hub.updates.clients.connection();
        let (service, _revoke) = revocable_service(hub.clone(), &connection);
        let method = ClientToHub::spec().method("Transcripts.related").unwrap();
        let cx = Context::incoming(method, Instant::now() + WAIT, None, true).unwrap();
        let feed = service.related(cx, "s".into()).await.unwrap();
        let rrpc::Response::Feed { next: Some(mut source), .. } = feed.response().unwrap() else { panic!() };

        let late = hub.store().seed_subagent(&fixtures::subagent("late")).unwrap();
        let newer = hub.seed_proposal(&fixtures::proposal("newer"), &[]).unwrap();
        hub.notify(HubNotice::Subagent(late));
        let Delivery::Value(_, through) = timeout(WAIT, source.next()).await.unwrap().unwrap() else { panic!() };
        assert_eq!(through, newer.rev.get());

        for gap in [false, true] {
            if gap {
                hub.seed_observation(observed::goal("s", None)).await.unwrap();
                for _ in 0..1024 {
                    hub.notify(HubNotice::Unknown);
                }
            }
            let Delivery::Value(bytes, through) = timeout(WAIT, source.next()).await.unwrap().unwrap() else {
                panic!()
            };
            let Update::Replace(snapshot) = rrpc::decode(&bytes).unwrap() else { panic!() };
            assert_eq!(through, snapshot.rev.get());
            assert_eq!(snapshot, hub.related_records("s".into()).await.unwrap());
        }

        let child = hub.seed_subagent(&fixtures::subagent("after")).await.unwrap();
        let Delivery::Value(bytes, through) = timeout(WAIT, source.next()).await.unwrap().unwrap() else { panic!() };
        let Update::Changed(change) = rrpc::decode(&bytes).unwrap() else { panic!() };
        assert_eq!(through, child.rev.get());
        assert_eq!(change, Change::Subagent(child));
    }

    #[tokio::test]
    async fn a_quiet_watch_ends_on_revocation_or_when_the_chat_disappears() {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_in(dir.path());
        let connection = hub.updates.clients.connection();
        let (service, revoke) = revocable_service(hub.clone(), &connection);
        let client_session = application_session(service, None);
        let client = TranscriptsClient::new(client_session.client());
        assert_eq!(client.related("missing".into()).snapshot().await, Err(Error::Expired));
        let id = ChatId::from("s");
        let mut revoked = client.related(id.clone()).watch().await.unwrap();
        let (other, _keep) = revocable_service(hub.clone(), &connection);
        let second_session = application_session(other, None);
        let second = TranscriptsClient::new(second_session.client());
        let mut gone = second.related(id.clone()).watch().await.unwrap();

        revoke.send_replace(true);
        assert!(matches!(timeout(WAIT, revoked.next()).await.unwrap(), Err(Error::Unauthorized)));
        assert_eq!(client.related(id.clone()).snapshot().await, Err(Error::Unauthorized));
        hub.close_chat(id, false).await.unwrap();
        assert!(matches!(timeout(WAIT, gone.next()).await.unwrap(), Err(Error::Expired)));
    }
}
