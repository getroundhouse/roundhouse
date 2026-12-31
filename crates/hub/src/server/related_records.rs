use std::collections::{HashSet, VecDeque};

use protocol::client::related_records::{Change, Reading, Removed, Snapshot, Start, Update};
use protocol::client_to_hub::INITIAL_READ;
use protocol::model::{ChatId, OpenQuestion, Rev};
use rrpc::{Context, Error, Feed};
use tokio::sync::watch;

use super::chats::gone;
use super::rpc::Service;
use crate::hub::{Followed, Following, Hub};
use crate::store::{RelatedSince, View};

impl Service {
    pub(super) async fn related_records(&self, cx: Context, id: ChatId) -> rrpc::Result<Feed<Snapshot, Update>> {
        self.scan_until(cx.open_deadline(), |_| async {
            let changed = cx.watching().then(|| self.hub.watch(View::Related(id.clone())));
            let current = list(&self.hub, &id).await?;
            let (read, through) = (Read::of(&current), current.rev.get());
            let feed = Feed::new(current, through);
            let Some(changed) = changed else { return Ok(feed) };
            Ok(feed.follow(RecordsWatch {
                _following: self.hub.follow([Followed::Chat(id.clone())]),
                service: self.clone(),
                chat: id,
                changed,
                read,
                pending: VecDeque::new(),
            }))
        })
        .await
    }
}

async fn list(hub: &Hub, chat: &ChatId) -> rrpc::Result<Snapshot> {
    hub.related_records(chat.clone()).await.map_err(|e| gone(&e))
}

/// Unlike [`watch_rows`](Service::watch_rows), its list and updates carry the records' own revisions, which a list
/// covers only if no observation changes as it's read.
struct RecordsWatch {
    _following: Following,
    service: Service,
    chat: ChatId,
    changed: watch::Receiver<()>,
    read: Read,
    /// Up to `read`, still to be sent.
    pending: VecDeque<Update>,
}

/// What tells the next read's changes from the last's.
struct Read {
    rev: Rev,
    starts: Vec<Start>,
    /// The records that can go before the chat does.
    removable: HashSet<Removed>,
}

impl Read {
    fn of(list: &Snapshot) -> Self {
        let removable = removable(&list.open_questions, &list.observations);
        Self { rev: list.rev, starts: list.starts.clone(), removable }
    }

    /// Oldest first.
    fn catch_up(&mut self, chat: &ChatId, next: RelatedSince) -> Vec<Update> {
        let after = std::mem::replace(&mut self.rev, next.rev);
        let left = removable(&next.open_questions, &next.observations);
        let mut changes = next.changed;
        let current = next.open_questions.into_iter().map(Change::OpenQuestion);
        let current = current.chain(next.observations.into_iter().map(Change::Observation));
        changes.extend(current.filter(|change| change.rev() > after));
        changes.sort_by_key(Change::rev);
        let before = std::mem::replace(&mut self.removable, left);
        let gone = before.into_iter().filter(|key| !self.removable.contains(key));
        changes.extend(gone.map(|key| Change::Removed { chat_id: chat.clone(), key, rev: self.rev }));
        changes.into_iter().map(Update::Changed).collect()
    }
}

fn removable(questions: &[OpenQuestion], readings: &[Reading]) -> HashSet<Removed> {
    let questions = questions.iter().map(|v| Removed::OpenQuestion(v.question_id.clone()));
    questions.chain(readings.iter().map(Reading::key)).collect()
}

impl RecordsWatch {
    async fn reread(&mut self) -> rrpc::Result<()> {
        let hub = &self.service.hub;
        let next = hub.related_since(self.chat.clone(), self.read.rev).await.map_err(|e| gone(&e))?;
        if next.starts == self.read.starts {
            self.pending.extend(self.read.catch_up(&self.chat, next));
        } else {
            // A start has no revision to send it under.
            let list = list(hub, &self.chat).await?;
            self.read = Read::of(&list);
            self.pending.push_back(Update::Replace(list));
        }
        Ok(())
    }
}

impl rrpc::FeedSource<Update> for RecordsWatch {
    async fn next(&mut self) -> rrpc::Result<rrpc::Change<Update>> {
        let mut revoked = self.service.access.revoked().clone();
        loop {
            tokio::select! {
                biased;
                ended = revoked.wait_for(|value| *value) => return Err(if ended.is_ok() { Error::Unauthorized } else { Error::Unavailable }),
                Some(value) = std::future::ready(self.pending.pop_front()) => {
                    let through = value.rev().get();
                    return Ok(rrpc::Change::Value { value, through });
                }
                changed = self.changed.changed() => changed.map_err(|_| Error::Disconnected)?,
            }
            let until = std::time::Instant::now() + INITIAL_READ;
            let service = self.service.clone();
            service.scan_until(until, |_| self.reread()).await?;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Instant;

    use protocol::capability::asking::QuestionAnswer;
    use protocol::capability::output::TodoList;
    use protocol::capability::setup::{ServerState, ServerTool, ToolServerState};
    use protocol::client::transcripts::{Transcripts, TranscriptsClient};
    use protocol::client::v7::ClientToHub;
    use protocol::event::EventBody;
    use protocol::fixtures::{self, observed};
    use protocol::model::{
        CacheTtl, ChatQuestion, ContextUsage, ConversationCache, Ending, ObservationKey, PromptCache, Seq, SettledBy,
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

    fn ask(hub: &Hub, id: &str) -> Seq {
        let questions = vec![ChatQuestion { question: fixtures::question("Where?", &[], false), context: None }];
        let ask = EventBody::QuestionAsked { question_id: id.into(), questions, reply: None, withdrawn: None };
        hub.store().append(&"s".into(), None, &ask).unwrap().event.seq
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
        ask(&hub, "q");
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
    async fn changes_since_the_last_read_go_oldest_first_and_settle_on_a_fresh_list() {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_in(dir.path());
        let connection = hub.updates.clients.connection();
        let (service, _revoke) = revocable_service(hub.clone(), &connection);
        let asked = ask(&hub, "withdrawn");
        ask(&hub, "typed");
        for id in ["same", "changed"] {
            hub.seed_subagent(&fixtures::subagent(id)).await.unwrap();
        }
        hub.seed_proposal(&fixtures::proposal("same"), &[]).unwrap();
        hub.seed_reply_heard(&"s".into(), &"same".into(), Ending::ToTheEnd, SettledBy::Device).await.unwrap();
        hub.seed_observation(observed::context(
            "s",
            ContextUsage { used_tokens: 1, max_tokens: 2, model_tokens: None, max_set_by: None, parts: vec![] },
        ))
        .await
        .unwrap();
        hub.seed_observation(observed::goal("s", None)).await.unwrap();
        let method = ClientToHub::spec().method("Transcripts.related").unwrap();
        let cx = Context::incoming(method, Instant::now() + WAIT, None, true).unwrap();
        let feed = service.related(cx, "s".into()).await.unwrap();
        let rrpc::Response::Feed { initial, next: Some(mut source), .. } = feed.response().unwrap() else { panic!() };
        let mut local: Snapshot = rrpc::decode(&initial).unwrap();

        let withdrawn =
            EventBody::QuestionWithdrawn { question_id: "withdrawn".into(), asked, why: "Found it.".into() };
        hub.store().append(&"s".into(), None, &withdrawn).unwrap();
        hub.seed_observation_removed(ObservationKey::ChatGoal { chat_id: "s".into() }).await.unwrap();
        let proposal = hub.seed_proposal(&fixtures::proposal("new"), &[]).unwrap();
        let answers = [QuestionAnswer { typed: Some("On main".into()), picked: vec![] }];
        let typed = hub.store().draft_question(&"s".into(), &"typed".into(), &answers, 1).unwrap();
        let changed = Subagent { report: Some("Done.".into()), ..fixtures::subagent("changed") };
        let changed = hub.seed_subagent(&changed).await.unwrap();
        let heard =
            hub.store().keep_reply_heard(&"s".into(), &"new".into(), Ending::ToTheEnd, SettledBy::Device).unwrap();
        hub.seed_observation(observed::todos("s", TodoList::default())).await.unwrap();
        let fresh = hub.related_records("s".into()).await.unwrap();

        // Whatever hasn't changed isn't read or sent again.
        let mut order = Vec::new();
        for _ in 0..7 {
            let Delivery::Value(bytes, through) = timeout(WAIT, source.next()).await.unwrap().unwrap() else {
                panic!()
            };
            local.apply(rrpc::decode(&bytes).unwrap(), through).unwrap();
            order.push(through);
        }
        let revs = [proposal.rev, typed.rev, changed.rev, heard.unwrap().rev, fresh.rev, fresh.rev, fresh.rev];
        assert_eq!(order, revs.map(Rev::get));
        assert_eq!(local, fresh);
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
