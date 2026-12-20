use std::time::Instant;

use protocol::client::accounts::{AgentAccounts, Choice, ChoiceOutcome};
use protocol::client::v7::ClientToHub;
use protocol::client::{ErrorCode, HubNotice};
use protocol::model::{Account, AgentKind, HeldLogin, Reserve, Rev};
use rrpc::{Context, Error};

use super::{WAIT, pause_edit, revocable_service};
use crate::hub::tests::hub_in;
use crate::store::SessionLogin;

const AGENT: AgentKind = AgentKind::Claude;

fn managed(id: &str) -> Account {
    Account {
        id: id.into(),
        name: Some("Work".into()),
        login_agent: Some(AGENT),
        held_login: Some(HeldLogin { connected_at_ms: 1000, ends_at_ms: None }),
        used_at_ms: None,
        reserve: None,
        rev: Rev::default(),
    }
}

fn context(method: &str, deadline: Instant) -> Context {
    let method = ClientToHub::spec().method(method).unwrap();
    Context::incoming(method, deadline, None, false).unwrap()
}

#[tokio::test]
async fn a_default_requires_the_right_kind_and_only_accounts_added_to_the_hub_can_reserve() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let api = hub.account_choices();
    let work = hub.seed_account(&managed("work"), None).unwrap();
    let other = managed("other");
    let selected = Choice::Account(other.id.clone());
    let before = hub.store().hub_settings().unwrap();
    assert!(matches!(api.set_default(AGENT, Choice::Automatic).await, Ok(ChoiceOutcome::Conflict(_))));
    assert!(matches!(api.set_default(AGENT, selected).await, Ok(ChoiceOutcome::Missing(_))));
    assert!(matches!(api.set_default(AgentKind::Unknown, Choice::Automatic).await, Ok(ChoiceOutcome::Invalid(_))));
    assert!(matches!(api.set_reserve(other.id.clone(), None).await, Ok(ChoiceOutcome::Missing(_))));
    let adapter = hub.store().account_made(&"ambient".into()).unwrap().unwrap();
    assert!(matches!(api.set_default(AGENT, Choice::Account(adapter.id.clone())).await, Ok(ChoiceOutcome::Invalid(_))));
    assert!(matches!(api.set_reserve(adapter.id.clone(), Some(25)).await, Ok(ChoiceOutcome::Invalid(_))));
    assert_eq!(hub.store().account(&adapter.id).unwrap(), Some(adapter));
    for percent in [0, 101] {
        assert!(matches!(api.set_reserve(work.id.clone(), Some(percent)).await, Ok(ChoiceOutcome::Invalid(_))));
    }
    assert_eq!(hub.store().account(&work.id).unwrap(), Some(work.clone()));
    assert_eq!(hub.store().hub_settings().unwrap(), before);

    assert_eq!(api.set_default(AGENT, Choice::Account(work.id.clone())).await, Ok(ChoiceOutcome::Saved));
    let chosen = hub.store().hub_settings().unwrap();
    let other = hub.seed_account(&other, None).unwrap();
    let selected = Choice::Account(other.id.clone());
    hub.seed_account(&Account { login_agent: Some(AgentKind::Codex), ..other }, None).unwrap();
    assert!(matches!(api.set_default(AGENT, selected).await, Ok(ChoiceOutcome::Invalid(_))));
    assert_eq!(hub.store().hub_settings().unwrap(), chosen);
}

#[tokio::test]
async fn an_unavailable_default_saves_but_blocks_launch_even_with_another_working_login() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let api = hub.account_choices();
    let working = hub.seed_account(&managed("working"), None).unwrap();
    for disconnected in [false, true] {
        hub.select_for_test(AGENT, Choice::Account(working.id.clone())).await;
        let mut other = managed("other");
        if !disconnected {
            other.held_login.as_mut().unwrap().ends_at_ms = Some(1001);
        }
        hub.seed_account(&other, None).unwrap();
        let choice = Choice::Account(other.id.clone());
        if disconnected {
            hub.account_disconnect(other.id.clone()).await.unwrap();
        }

        assert_eq!(api.set_default(AGENT, choice).await, Ok(ChoiceOutcome::Saved));
        let saved = hub.store().hub_settings().unwrap().account_defaults.unwrap();
        assert_eq!(saved[0].account, other.id);
        let blocked = hub.login_for(AGENT, SessionLogin::NoneYet).await.unwrap_err();
        assert_eq!(blocked.code, ErrorCode::Conflict);
        assert!(blocked.message.contains("renew or reconnect it in Agents, or choose another default"));
        let refusal = hub.can_move_to(AGENT, other.id).await.unwrap_err();
        assert_eq!(refusal.code, ErrorCode::Conflict);
        assert!(refusal.message.contains("renew or reconnect it in Agents first"));
    }
}

#[tokio::test]
async fn a_late_announcement_cannot_replace_a_later_default_or_reserve() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let api = hub.account_choices();
    let account = hub.seed_account(&managed("work"), None).unwrap();
    let deadline = Instant::now() + WAIT;
    let choice = Choice::Account(account.id.clone());
    let old = hub.store().set_account_default(deadline, || Ok(()), AGENT, &choice).unwrap().unwrap();
    let earlier = hub.store().set_reserve(deadline, || Ok(()), &account.id, Reserve::new(25)).unwrap().unwrap();
    let mut notices = hub.subscribe_feed();

    assert_eq!(api.set_default(AGENT, Choice::Automatic).await, Ok(ChoiceOutcome::Saved));
    assert_eq!(api.set_reserve(account.id.clone(), Some(50)).await, Ok(ChoiceOutcome::Saved));
    hub.notify(HubNotice::HubSettings(old));
    hub.notify(HubNotice::Account(earlier));

    let HubNotice::HubSettings(settings) = &*notices.try_recv().unwrap() else { panic!() };
    assert!(settings.account_defaults.as_ref().unwrap()[0].automatic);
    let HubNotice::Account(current) = &*notices.try_recv().unwrap() else { panic!() };
    assert_eq!(current.reserve, Reserve::new(50));
    assert!(notices.try_recv().is_err());
}

#[tokio::test]
async fn both_choices_require_the_original_registration_at_the_writer() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let row = hub.seed_account(&managed("work"), None).unwrap();
    let before = hub.store().hub_settings().unwrap();
    let mut notices = hub.subscribe_feed();
    for revoke in [false, true] {
        let (service, registration) = revocable_service(hub.clone(), &hub.updates.clients.connection());
        let keep = |until| service.set_reserve(context("AgentAccounts.set_reserve", until), row.id.clone(), Some(25));
        let expired = context("AgentAccounts.set_default", Instant::now());
        assert_eq!(service.set_default(expired, AGENT, Choice::Automatic).await.err(), Some(Error::Timeout));
        assert_eq!(keep(Instant::now()).await.err(), Some(Error::Timeout));
        let until = Instant::now() + WAIT;
        let mut pick = std::pin::pin!(service.set_default(
            context("AgentAccounts.set_default", until),
            AGENT,
            Choice::Account(row.id.clone())
        ));
        let mut reserve = std::pin::pin!(keep(until));
        {
            let _writer = hub.store().holding_writes();
            let mut task = std::task::Context::from_waker(std::task::Waker::noop());
            assert!(pick.as_mut().poll(&mut task).is_pending());
            assert!(reserve.as_mut().poll(&mut task).is_pending());
            if revoke {
                registration.send_replace(true);
            }
            drop(registration);
        }
        let expected = if revoke { Error::Unauthorized } else { Error::Unavailable };
        assert_eq!(pick.await.err(), Some(expected));
        assert_eq!(reserve.await.err(), Some(expected));
    }
    assert!(notices.try_recv().is_err());
    assert_eq!(hub.store().hub_settings().unwrap(), before);
    assert_eq!(hub.store().account(&row.id).unwrap(), Some(row));
}

#[tokio::test]
async fn losing_the_caller_during_commit_keeps_the_change_counted_through_publication() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let row = hub.seed_account(&managed("work"), None).unwrap();
    let mut notices = hub.subscribe_feed();
    let changes = hub.catalog_changes();
    let (start, release) = pause_edit(&hub, "reserve_percent ON accounts");
    let (service, registration) = revocable_service(hub.clone(), &hub.updates.clients.connection());
    let cx = context("AgentAccounts.set_reserve", Instant::now() + WAIT);
    let account = row.id.clone();
    let pending = tokio::spawn(async move { service.set_reserve(cx, account, Some(100)).await.err() });
    tokio::time::timeout(WAIT, start.notified()).await.unwrap();
    pending.abort();
    assert!(pending.await.unwrap_err().is_cancelled());
    drop(registration);
    assert_eq!(hub.status().requests, 1);
    release.send(()).unwrap();

    waiting::task::until(WAIT, "the reserve edit to finish", || hub.status().requests == 0).await;
    let account = hub.store().account(&row.id).unwrap().unwrap();
    assert_eq!(account.reserve, Some(Reserve::ALL));
    assert_eq!(notices.try_recv().unwrap().as_ref(), &HubNotice::Account(account));
    assert!(changes.has_changed().unwrap());
}
