use std::sync::Arc;

use protocol::client::ErrorCode;
use protocol::client::session_records::{Change, ChatRecords, Snapshot, Update};
use protocol::client_to_hub::INITIAL_READ;
use protocol::model::{Level, Rev, SessionId};
use rrpc::{Context, Error, Feed};
use tokio::sync::Mutex;
use tokio::sync::broadcast::error::RecvError;

use super::lists::failure;
use super::rpc::Service;
use crate::hub::{Followed, Following, Hub, Notices};
use crate::session::LiveSession;

impl ChatRecords for Service {
    async fn current(&self, cx: Context, session: SessionId) -> rrpc::Result<Feed<Snapshot, Update>> {
        self.scan_until(cx.open_deadline(), |_| async {
            let session = self.hub.live_session(&session).await.map_err(|e| failed(e.code))?;
            let notices = self.hub.subscribe_feed();
            let initial = list(&self.hub, &session.id).await?;
            let listed = initial.rev;
            let feed = Feed::new(initial, listed.get());
            if !cx.watching() {
                return Ok(feed);
            }
            let following = Arc::new(Mutex::new(RecordsWatch {
                _following: self.hub.follow([Followed::Session(session.id.clone())]),
                service: self.clone(),
                session,
                notices,
                listed,
                through: listed,
            }));
            Ok(feed.follow(move || {
                let following = following.clone();
                async move { following.lock().await.next().await }
            }))
        })
        .await
    }
}

async fn list(hub: &Hub, session: &SessionId) -> rrpc::Result<Snapshot> {
    hub.session_records(session.clone()).await.map_err(|e| failed(e.code))?.try_into()
}

fn failed(code: ErrorCode) -> Error {
    if code == ErrorCode::NotFound { Error::Expired } else { failure(code) }
}

struct RecordsWatch {
    _following: Following,
    service: Service,
    session: Arc<LiveSession>,
    notices: Notices,
    listed: Rev,
    through: Rev,
}

impl RecordsWatch {
    async fn next(&mut self) -> rrpc::Result<rrpc::Change<Update>> {
        let mut revoked = self.service.access.revoked().clone();
        let session = self.session.clone();
        let value = tokio::select! {
            biased;
            ended = revoked.wait_for(|value| *value) => return Err(if ended.is_ok() { Error::Unauthorized } else { Error::Unavailable }),
            () = session.until_ended() => return Err(Error::Expired),
            value = self.receive() => value?,
        };
        self.service.access.authorize_registered().map_err(|e| failed(e.code))?;
        Ok(rrpc::Change::Value { value, through: self.through.get() })
    }

    async fn receive(&mut self) -> rrpc::Result<Update> {
        let level = Level::Session { id: self.session.id.clone() };
        loop {
            let notice = match self.notices.recv().await {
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
        let until = tokio::time::Instant::now().into_std() + INITIAL_READ;
        let snapshot = self.service.scan_until(until, |_| list(&self.service.hub, &self.session.id)).await?;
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
    use protocol::client::listed::SessionRecords;
    use protocol::client::session_records::ChatRecordsClient;
    use protocol::client::v7::ClientToHub;
    use protocol::event::EventBody;
    use protocol::fixtures::{self, observed};
    use protocol::model::{ChatQuestion, ContextUsage, Ending, ObservationKey, SettledBy, Subagent};
    use rrpc::{Delivery, Watch};
    use tokio::time::timeout;

    use super::*;
    use crate::hub::tests::hub_in;
    use crate::server::tests::{WAIT, application_session, revocable_service};
    use crate::store::tests::idle_session;

    async fn changed(watch: &mut Watch<Snapshot, Update>) -> HubNotice {
        let previous = watch.through();
        let rrpc::Update::Value(Update::Changed(change)) = timeout(WAIT, watch.next()).await.unwrap().unwrap() else {
            panic!("expected a single changed record")
        };
        assert!(watch.through() > previous);
        assert_eq!(watch.through(), change.rev().get());
        change.into()
    }

    #[tokio::test]
    async fn a_chat_gets_only_its_changes_and_a_fresh_list_when_it_reopens() {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_in(dir.path());
        let connection = hub.updates.clients.connection();
        let (service, _revoke) = revocable_service(hub.clone(), &connection);
        let client_session = application_session(service, None);
        let client = ChatRecordsClient::new(client_session.client());
        let id = SessionId::from("s");
        let question = ChatQuestion { question: fixtures::question("Where?", &[], false), context: None };
        let ask = EventBody::QuestionAsked {
            question_id: "q".into(),
            questions: vec![question],
            reply: None,
            withdrawn: None,
        };
        hub.store().append(&id, None, &ask, None, None, None).unwrap();
        hub.seed_reply_heard(&id, &"answer".into(), Ending::ToTheEnd, SettledBy::Device).await.unwrap();
        let mut other = idle_session(1);
        other.session.id = "elsewhere".into();
        hub.store().insert_session(&other, None).unwrap();

        let subject = Followed::Session(id.clone());
        let mut watch = client.current(id.clone()).watch().await.unwrap();
        assert!(hub.followed(&subject));
        assert_eq!(watch.through(), watch.initial.rev.get());
        let expected = hub.session_records(id.clone()).await.unwrap();
        assert_eq!((expected.open_questions.len(), expected.replies_heard.len()), (1, 1));
        assert_eq!(watch.initial, Snapshot::try_from(expected).unwrap());

        let foreign = Subagent { session_id: other.session.id, ..fixtures::subagent("other") };
        hub.seed_subagent(&foreign).await.unwrap();
        let proposal = hub.seed_proposal(&fixtures::proposal("plan"), &[]).unwrap();
        let child = hub.seed_subagent(&fixtures::subagent("child")).await.unwrap();
        hub.seed_observation(observed::todos("s", TodoList::default())).await.unwrap();

        let listed = hub.session_records(id.clone()).await.unwrap();
        assert_eq!(changed(&mut watch).await, HubNotice::Proposal(proposal));
        assert_eq!(changed(&mut watch).await, HubNotice::Subagent(child));
        assert_eq!(changed(&mut watch).await, HubNotice::Observation(listed.observations[0].clone()));
        drop(watch);
        waiting::task::until(WAIT, "cancelled records watch still registered", || !hub.followed(&subject)).await;

        let mut reopened = client.current(id.clone()).watch().await.unwrap();
        assert_eq!(reopened.initial, Snapshot::try_from(listed).unwrap());
        let observation = ObservationKey::SessionTodos { session_id: id.clone() };
        hub.seed_observation_removed(observation.clone()).await.unwrap();
        let rev = hub.store().current_rev().unwrap();
        assert_eq!(changed(&mut reopened).await, HubNotice::ObservationRemoved { observation, rev });
        let fresh = client.current(id.clone()).snapshot().await.unwrap();
        assert_eq!(SessionRecords::from(fresh), hub.session_records(id).await.unwrap());
    }

    #[tokio::test]
    async fn the_list_includes_every_session_observation_with_its_freshness_and_revision() {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_in(dir.path());
        let connection = hub.updates.clients.connection();
        let (service, _revoke) = revocable_service(hub.clone(), &connection);
        let client_session = application_session(service, None);
        let client = ChatRecordsClient::new(client_session.client());
        let mut server = ToolServerState::new("tools".into(), ServerState::Connected);
        server.catalog = Arc::from([ServerTool::named("read").unwrap()]);
        let usage = ContextUsage { used_tokens: 1, max_tokens: 2, model_tokens: None, max_set_by: None, parts: vec![] };
        hub.seed_wait(fixtures::pull_request_wait("check")).await.unwrap();
        for item in [
            observed::context("s", usage),
            observed::goal("s", None),
            observed::todos("s", TodoList::default()),
            observed::tool_servers("s", vec![server]),
        ] {
            hub.seed_observation(item).await.unwrap();
        }
        let expected = hub.session_records("s".into()).await.unwrap();

        let snapshot = client.current("s".into()).snapshot().await.unwrap();
        assert!(!hub.followed(&Followed::Session("s".into())));
        let records = SessionRecords::from(snapshot);

        assert_eq!(records.observations.len(), 5);
        assert_eq!(records.rev, expected.rev);
        for item in expected.observations {
            assert!(records.observations.contains(&item), "{item:?}");
        }
    }

    #[tokio::test]
    async fn a_late_notice_and_a_gap_each_relist_before_sending_more_changes() {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_in(dir.path());
        let connection = hub.updates.clients.connection();
        let (service, _revoke) = revocable_service(hub.clone(), &connection);
        let method = ClientToHub::spec().method("ChatRecords.current").unwrap();
        let cx = Context::incoming(method, Instant::now() + WAIT, None, true).unwrap();
        let feed = service.current(cx, "s".into()).await.unwrap();
        let rrpc::Response::Feed { next: Some(mut next), .. } = feed.response().unwrap() else { panic!() };

        let late = hub.store().seed_subagent(&fixtures::subagent("late")).unwrap();
        let newer = hub.seed_proposal(&fixtures::proposal("newer"), &[]).unwrap();
        hub.notify(HubNotice::Subagent(late));
        let Delivery::Value(_, through) = timeout(WAIT, next()).await.unwrap().unwrap() else { panic!() };
        assert_eq!(through, newer.rev.get());

        for gap in [false, true] {
            if gap {
                hub.seed_observation(observed::goal("s", None)).await.unwrap();
                for _ in 0..1024 {
                    hub.notify(HubNotice::Unknown);
                }
            }
            let Delivery::Value(bytes, through) = timeout(WAIT, next()).await.unwrap().unwrap() else { panic!() };
            let Update::Replace(snapshot) = rrpc::decode(&bytes).unwrap() else { panic!() };
            assert_eq!(through, snapshot.rev.get());
            assert_eq!(SessionRecords::from(snapshot), hub.session_records("s".into()).await.unwrap());
        }

        let child = hub.seed_subagent(&fixtures::subagent("after")).await.unwrap();
        let Delivery::Value(bytes, through) = timeout(WAIT, next()).await.unwrap().unwrap() else { panic!() };
        let Update::Changed(change) = rrpc::decode(&bytes).unwrap() else { panic!() };
        assert_eq!(through, child.rev.get());
        assert_eq!(HubNotice::from(change), HubNotice::Subagent(child));
    }

    #[tokio::test]
    async fn a_quiet_watch_ends_on_revocation_or_when_the_chat_disappears() {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_in(dir.path());
        let connection = hub.updates.clients.connection();
        let (service, revoke) = revocable_service(hub.clone(), &connection);
        let client_session = application_session(service, None);
        let client = ChatRecordsClient::new(client_session.client());
        assert_eq!(client.current("missing".into()).snapshot().await, Err(Error::Expired));
        let id = SessionId::from("s");
        let mut revoked = client.current(id.clone()).watch().await.unwrap();
        let (other, _keep) = revocable_service(hub.clone(), &connection);
        let second_session = application_session(other, None);
        let second = ChatRecordsClient::new(second_session.client());
        let mut gone = second.current(id.clone()).watch().await.unwrap();

        revoke.send_replace(true);
        assert!(matches!(timeout(WAIT, revoked.next()).await.unwrap(), Err(Error::Unauthorized)));
        assert_eq!(client.current(id.clone()).snapshot().await, Err(Error::Unauthorized));
        hub.live_session(&id).await.unwrap().end().await;
        assert!(matches!(timeout(WAIT, gone.next()).await.unwrap(), Err(Error::Expired)));
    }
}
