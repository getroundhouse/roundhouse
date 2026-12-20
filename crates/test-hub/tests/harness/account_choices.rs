#![cfg(test)]

use std::time::Duration;

use client_core::{ClientError, Hub};
use protocol::client::accounts::Choice;
use protocol::model::{AgentKind, LoginToken, Reserve};
use test_hub::TestHub;

const WAIT: Duration = Duration::from_secs(5);
const DEFAULT: &str = "AgentAccounts.set_default";
const RESERVE: &str = "AgentAccounts.set_reserve";

#[test]
fn a_lost_reply_leaves_the_saved_choice_visible_and_reconnecting_sends_nothing_again() {
    let hub = TestHub::new();
    let connect = hub.connector_with_seven();
    let first = connect(&"desktop".into()).unwrap();
    let agent = AgentKind::Claude;
    let add =
        |name: &str| first.account_connect(agent, name, LoginToken::new(format!("{name}-token")), None).unwrap().id;
    let work = add("Work");
    let other = add("Personal");
    let app = Hub::caught_up_on(&first);
    let phone = Hub::caught_up_on(&hub.connector_with_seven_as("phone")(&"phone".into()).unwrap());
    let desktop = app.records().unwrap();
    let mobile = phone.records().unwrap();
    waiting::thread::until(WAIT, "both initial lists", || desktop.connected() && mobile.connected());

    for choice in [Choice::Automatic, Choice::Account(other.clone())] {
        hub.wire().lose_next_seven_reply(DEFAULT);
        let answer = app.choose_default(agent, choice.clone()).wait();
        let error = answer.unwrap_err();
        assert!(matches!(error, ClientError::Disconnected));
        assert_eq!(
            client_core::refusals::account_choice("change the default", &error),
            "Couldn't confirm the change. Check the current setting before trying again."
        );

        let settings = hub.hub_settings();
        let saved = &settings.account_defaults.as_ref().unwrap()[0];
        assert_eq!(saved.automatic, choice == Choice::Automatic);
        assert_eq!(saved.account, if saved.automatic { work.clone() } else { other.clone() });
        for feed in [&desktop, &mobile] {
            waiting::thread::until(WAIT, "the chosen default on both clients", || {
                feed.snapshot().hub_settings().is_some_and(|s| s.account_defaults == settings.account_defaults)
            });
        }
    }

    hub.wire().lose_next_seven_reply(RESERVE);
    let quarter = Reserve::new(25);
    assert!(matches!(app.set_reserve(other.clone(), quarter).wait(), Err(ClientError::Disconnected)));
    waiting::thread::until(WAIT, "the reserve on the other client", || {
        mobile.snapshot().account(&other).is_some_and(|row| row.reserve == quarter)
    });
    let next = connect(&"desktop".into()).unwrap();
    app.carry_on_to(&next);
    waiting::thread::until(WAIT, "the current reserve on reconnect", || {
        desktop.connected() && desktop.snapshot().account(&other).is_some_and(|row| row.reserve == quarter)
    });
    app.commands().finished().recv_timeout(WAIT).unwrap();
    assert_eq!((hub.asked().count(DEFAULT), hub.asked().count(RESERVE)), (2, 1));

    app.set_reserve(other.clone(), None).wait().unwrap();
    waiting::thread::until(WAIT, "the explicit change", || {
        mobile.snapshot().account(&other).is_some_and(|row| row.reserve.is_none())
    });
    assert_eq!(hub.asked().count(RESERVE), 2);
}
