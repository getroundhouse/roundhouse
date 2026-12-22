#![cfg(test)]

use client_core::Hub;
use protocol::client::accounts::{AgentAccountsClient, Choice, ChoiceOutcome};
use protocol::model::{AgentKind, LoginToken, Reserve};
use rrpc::Error;
use test_hub::TestHub;

const DEFAULT: &str = "AgentAccounts.set_default";
const RESERVE: &str = "AgentAccounts.set_reserve";

#[test]
fn a_choice_that_disconnects_is_still_saved_and_shown_and_reconnecting_sends_nothing_again() {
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
    waiting::thread::wait("both initial lists", || desktop.connected() && mobile.connected());

    for choice in [Choice::Automatic, Choice::Account(other.clone())] {
        hub.wire().disconnect_after_next_seven(DEFAULT);
        let chosen = choice.clone();
        let answer = app.send(|api: AgentAccountsClient| api.set_default(agent, chosen)).wait();
        assert_eq!(answer, Err(Error::Disconnected));
        assert_eq!(
            client_core::refusals::worded("change the default", answer),
            Err("Tried to change the default, but the hub didn't respond.".into())
        );

        let settings = hub.hub_settings();
        let saved = &settings.account_defaults.as_ref().unwrap()[0];
        assert_eq!(saved.automatic, choice == Choice::Automatic);
        assert_eq!(saved.account, if saved.automatic { work.clone() } else { other.clone() });
        for feed in [&desktop, &mobile] {
            waiting::thread::wait("the chosen default on both clients", || {
                feed.snapshot().hub_settings().is_some_and(|s| s.account_defaults == settings.account_defaults)
            });
        }
    }

    hub.wire().disconnect_after_next_seven(RESERVE);
    let quarter = Reserve::new(25);
    let reserve = |percent| app.send(|api: AgentAccountsClient| api.set_reserve(other.clone(), percent)).wait();
    assert_eq!(reserve(Some(25)), Err(Error::Disconnected));
    waiting::thread::wait("the reserve on the other client", || {
        mobile.snapshot().account(&other).is_some_and(|row| row.reserve == quarter)
    });
    let next = connect(&"desktop".into()).unwrap();
    app.carry_on_to(&next);
    waiting::thread::wait("the current reserve on reconnect", || {
        desktop.connected() && desktop.snapshot().account(&other).is_some_and(|row| row.reserve == quarter)
    });
    app.commands().finished().recv_timeout(waiting::LIMIT).unwrap();
    assert_eq!((hub.asked().count(DEFAULT), hub.asked().count(RESERVE)), (2, 1));

    assert_eq!(reserve(None), Ok(ChoiceOutcome::Saved));
    waiting::thread::wait("the explicit change", || {
        mobile.snapshot().account(&other).is_some_and(|row| row.reserve.is_none())
    });
    assert_eq!(hub.asked().count(RESERVE), 2);
}
