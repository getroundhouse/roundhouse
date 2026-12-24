use std::num::NonZeroU32;
use std::task::{Poll, Waker};
use std::time::Instant;

use protocol::client::reader::{Document, Field, ItemId, Matches, Part, PartRead, Span};
use protocol::client::transcripts::{Transcripts, TranscriptsClient};
use protocol::client::v7::ClientToHub;
use protocol::client::window::{Change, Window};
use protocol::fixtures::events::{command, printed, text, within};
use protocol::model::Seq;
use rrpc::{Context, Error, Update};

use super::watches::{anchor, document};
use crate::hub::tests::hub_in;
use crate::server::tests::{WAIT, application_session, revocable_service};
use crate::session::Origin;
use crate::store::tests::hold_reader;

#[tokio::test]
async fn a_late_result_refreshes_a_distant_command_and_the_rest_can_be_read_separately() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let events = [(1, command("m", "c", "list", None)), (2, text("other", "unrelated"))];
    hub.store().seed_events(&document().chat, &events).unwrap();
    let connection = hub.updates.clients.connection();
    let (service, _revoke) = revocable_service(hub.clone(), &connection);
    let client_session = application_session(service, None);
    let client = TranscriptsClient::new(client_session.client());
    let mut watch = client.follow(document(), anchor(1)).watch().await.unwrap();
    let Update::Value(open) = tokio::time::timeout(WAIT, watch.next()).await.unwrap().unwrap() else { panic!() };
    assert!(matches!(open.change, Change::Replace { newest, .. } if newest.len() == 1));

    let session = hub.live_session(&document().chat).await.unwrap();
    session.record(Origin::Hub, text("later", "unrelated"), None).await.unwrap();
    let Update::Value(covered) = tokio::time::timeout(WAIT, watch.next()).await.unwrap().unwrap() else { panic!() };
    assert_eq!(covered.change, Change::Covered);
    let output = format!("{}needle", "x".repeat(1_200_000));
    let (event, _) = session.record(Origin::Hub, printed("c", &output), None).await.unwrap();
    let Update::Value(changed) = tokio::time::timeout(WAIT, watch.next()).await.unwrap().unwrap() else { panic!() };
    assert_eq!(changed.through, event.seq);
    let item = match changed.change {
        Change::Replace { newest, .. } => newest,
        Change::Patch { changed, .. } => changed,
        other @ (Change::Writing(_) | Change::Covered | Change::Missing) => panic!("{other:?}"),
    };
    assert_eq!(item.len(), 1);
    assert_eq!(item[0].order.id.seq, Seq::FIRST);
    assert!(rrpc::encode(&item).unwrap().len() < output.len());
    let part = Part { document: document(), item: item[0].order.id, field: Field::Output, version: event.seq };
    let range = Span { start: 1_200_000, end: 1_200_006 };
    let bytes = NonZeroU32::new(1024).unwrap();
    let empty = Span { start: 0, end: 0 };
    assert_eq!(client.read_part(part.clone(), empty, bytes).await, Err(Error::Conflict));
    let read = client.read_part(part.clone(), range, bytes).await.unwrap();
    assert_eq!(read, PartRead::Slice { part, start: range.start, text: "needle".into(), total_bytes: range.end });
    let result = client.find(document(), "needle".into()).snapshot().await.unwrap();
    let Matches::Found { hits, .. } = result else { panic!("{result:?}") };
    let [hit] = &hits[..] else { panic!("{hits:?}") };
    assert_eq!(hit.order.id, item[0].order.id);
    assert_eq!(hit.count, 1);
    let passage = hit.output.unwrap();
    assert_eq!(passage.version, event.seq);
    assert!(passage.range.start <= range.start && passage.range.end == range.end);
}

#[tokio::test]
async fn revocation_interrupts_a_passage_read_and_refuses_new_queries_and_watches() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    hub.store().seed_events(&document().chat, &[(1, text("m", "saved"))]).unwrap();
    let connection = hub.updates.clients.connection();
    let (service, revoke) = revocable_service(hub.clone(), &connection);
    let incoming = |name, watching| {
        let method = ClientToHub::spec().method(name).unwrap();
        Context::incoming(method, Instant::now() + WAIT, None, watching).unwrap()
    };
    let part = Part {
        document: document(),
        item: ItemId { seq: Seq::FIRST, member: 0 },
        field: Field::Body,
        version: Seq::FIRST,
    };

    let mut read = std::pin::pin!(service.read_part(
        incoming("Transcripts.read_part", false),
        part,
        Span { start: 0, end: 1 },
        NonZeroU32::MAX
    ));
    let mut cx = std::task::Context::from_waker(Waker::noop());
    {
        let _held = hold_reader(hub.store());
        assert!(read.as_mut().poll(&mut cx).is_pending());
        revoke.send_replace(true);
        assert!(matches!(read.poll(&mut cx), Poll::Ready(Err(Error::Unauthorized))));
    }

    let refusal = service.find(incoming("Transcripts.find", false), document(), "saved".into()).await;
    assert_eq!(refusal.err(), Some(Error::Unauthorized));
    let refusal = service.follow(incoming("Transcripts.follow", true), document(), Window::LATEST).await;
    assert_eq!(refusal.err(), Some(Error::Unauthorized));
}

#[tokio::test]
async fn a_passage_charges_for_the_child_name_the_reader_used() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let alias = "longer-call-name";
    let mut child = protocol::fixtures::subagent(alias);
    child.id = "c".into();
    hub.store().seed_subagent(&child).unwrap();
    hub.store().seed_events(&document().chat, &[(1, within("c", text("m", "word")))]).unwrap();
    let connection = hub.updates.clients.connection();
    let (service, _revoke) = revocable_service(hub, &connection);
    let client_session = application_session(service, None);
    let client = TranscriptsClient::new(client_session.client());
    let part = Part {
        document: Document { child: Some(alias.into()), ..document() },
        item: ItemId { seq: Seq::FIRST, member: 0 },
        field: Field::Body,
        version: Seq::FIRST,
    };
    let span = Span { start: 0, end: 4 };
    let expected = PartRead::Slice { part: part.clone(), start: 0, text: "word".into(), total_bytes: 4 };
    let size = u32::try_from(rrpc::encode(&expected).unwrap().len()).unwrap();
    let small = NonZeroU32::new(size - 1).unwrap();
    assert_eq!(client.read_part(part.clone(), span, small).await.unwrap(), PartRead::LimitTooSmall);
    assert_eq!(client.read_part(part, span, NonZeroU32::new(size).unwrap()).await.unwrap(), expected);
}

#[tokio::test]
async fn a_find_releases_its_snapshot_before_delivery_and_counts_only_the_original_items() {
    use std::sync::Arc;

    use crate::server::tests::Pause;

    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let doc = document();
    let events: Vec<_> = (0..300).map(|i| (i, text(&format!("m-{i}"), "needle"))).collect();
    hub.store().seed_events(&doc.chat, &events).unwrap();
    let connection = hub.updates.clients.connection();
    let (mut service, _revoke) = revocable_service(hub.clone(), &connection);
    service.limits.page_bytes = 128;
    let pause = Arc::new(Pause::default());
    let delayed_session = application_session(service.clone(), Some(pause.clone()));
    let delayed = TranscriptsClient::new(delayed_session.client());
    let fresh_session = application_session(service, None);
    let fresh = TranscriptsClient::new(fresh_session.client());

    let first = tokio::spawn(delayed.find(doc.clone(), "needle".into()).snapshot());
    tokio::time::timeout(WAIT, pause.started.notified()).await.unwrap();
    hub.store().seed_events(&doc.chat, &[(301, text("later", "needle"))]).unwrap();
    let next = fresh.find(doc, "needle".into()).snapshot().await.unwrap();
    pause.resume.notify_one();

    let Matches::Found { through, hits } = first.await.unwrap().unwrap() else { panic!() };
    assert_eq!((through.get(), hits.len()), (300, 300));
    let Matches::Found { through, hits } = next else { panic!() };
    assert_eq!((through.get(), hits.len()), (301, 301));
}

#[tokio::test]
async fn a_find_that_exceeds_the_total_budget_never_returns_a_partial_count() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let events: Vec<_> = (0..300).map(|i| (i, text(&format!("m-{i}"), "needle"))).collect();
    hub.store().seed_events(&document().chat, &events).unwrap();
    let connection = hub.updates.clients.connection();
    let (mut service, _revoke) = revocable_service(hub, &connection);
    service.limits.page_bytes = 128;
    service.limits.snapshot_bytes = 1024;
    let client_session = application_session(service, None);
    let client = TranscriptsClient::new(client_session.client());
    assert_eq!(client.find(document(), "needle".into()).snapshot().await, Ok(Matches::LimitTooSmall));
    assert_eq!(
        client.find(document(), "miss".into()).snapshot().await,
        Ok(Matches::Found { through: Seq::new(300), hits: vec![] })
    );
}
