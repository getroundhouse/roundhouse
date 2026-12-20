//! The hub decides whether moving needs the person's say, since only it knows whether the chat's agent is at work, so
//! this asks them only once it's refused.

use client_core::records::Snapshot;
use gpui_kit::{Anchor, AnyElement, Context, IntoElement, SharedString, WeakEntity, Window};
use look::HoldOpen;
use protocol::client::account_limits::Heard;
use protocol::client::sessions::SessionAssignAccount;
use protocol::model::{Account, AccountId, AgentKind, Session, SessionId};

use super::super::composer::Hub;
use super::super::{PaneEvent, WorkspacePane};
use crate::asking::{self, Question};

/// Wide enough that what's left of each account's week fits beside its name.
const MENU_WIDTH: gpui_kit::Pixels = gpui_kit::px(240.0);

#[derive(Clone)]
pub(in super::super) struct Moves {
    session: SessionId,
    /// The one it's on is listed whatever its login, so the menu says which it's on.
    accounts: Vec<Choice>,
    /// `None` for a chat on the ambient login, which nothing moves a chat to, or on none yet.
    on: Option<AccountId>,
    off: bool,
    pane: WeakEntity<WorkspacePane>,
}

#[derive(Clone, Debug, PartialEq)]
struct Choice {
    id: AccountId,
    called: SharedString,
    /// One that doesn't work is offered off.
    works: bool,
    week: Option<SharedString>,
}

/// `None` when there's nowhere else to move it: no login that works but the one it's on.
fn offered(
    agent: AgentKind,
    on: Option<&AccountId>,
    records: &Snapshot,
    limits: &Heard,
    now_ms: i64,
) -> Option<Vec<Choice>> {
    let mut choices: Vec<Choice> = (records.accounts())
        .filter(|account| account.login_agent == Some(agent))
        .map(|account| Choice {
            id: account.id.clone(),
            called: crate::names::called(records, account).into(),
            works: account.works_for(agent, now_ms),
            week: crate::limits::week_left(limits, account, now_ms),
        })
        .filter(|choice| choice.works || on == Some(&choice.id))
        .collect();
    if !choices.iter().any(|choice| choice.works && on != Some(&choice.id)) {
        return None;
    }
    choices.sort_by_cached_key(|choice| (choice.called.to_lowercase(), choice.id.clone()));
    Some(choices)
}

impl WorkspacePane {
    pub(super) fn moves(&self, session: &Session, cx: &Context<Self>) -> Option<Moves> {
        let all = self.shown.all();
        let on = session.hub_account().cloned();
        let accounts = offered(session.agent, on.as_ref(), all, &self.limits.0.heard(), look::now_ms(cx))?;
        let off = self.hub == Hub::Away;
        Some(Moves { session: session.id.clone(), accounts, on, off, pane: cx.weak_entity() })
    }

    /// Refused while its agent is at work under another account, since moving stops it, so the person is asked.
    fn move_chat(&mut self, session: SessionId, to: Choice, force: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (id, account) = (session.clone(), to.id.clone());
        let moving = self.linked.ask(SessionAssignAccount { id, account, force });
        cx.spawn_in(window, async move |this, cx| {
            let moved = moving.recv().await;
            let _ = this.update_in(cx, |_, _, cx| {
                let Err(e) = moved else { return };
                if force || e.would_lose().is_none() {
                    cx.emit(PaneEvent::Error(client_core::refusals::couldnt("move the chat", &e)));
                    return;
                }
                let pane = cx.weak_entity();
                cx.emit(PaneEvent::Present(std::rc::Rc::new(move |window, cx| {
                    let _ = pane.update(cx, |_, cx| Self::confirm_forced_move(session.clone(), to.clone(), window, cx));
                })));
            });
        })
        .detach();
    }

    pub(in super::super) fn put_on(
        &mut self,
        session: SessionId,
        account: &Account,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let called = crate::names::called(self.shown.all(), account).into();
        let to = Choice { id: account.id.clone(), called, works: true, week: None };
        self.move_chat(session, to, false, window, cx);
    }

    fn confirm_forced_move(session: SessionId, to: Choice, window: &mut Window, cx: &mut Context<Self>) {
        let called = &to.called;
        let said = format!(
            "Its agent is working, and moving the chat stops it. It goes on under {called} once you send it something."
        );
        let asked = Question {
            id: "move-chat",
            title: format!("Move this chat to {called}?").into(),
            says: said.into(),
            keep: "Keep working",
            act: "Move anyway",
            removes: false,
        };
        let this = cx.weak_entity();
        asking::ask(asked, window, cx, move |window, cx| {
            let _ = this.update(cx, |t, cx| t.move_chat(session.clone(), to.clone(), true, window, cx));
        });
    }
}

/// Holds the card it's on open while the menu is, since the menu is drawn outside the card.
pub(super) fn button(moves: &Moves, hold: &HoldOpen) -> AnyElement {
    let (moves, hold) = (moves.clone(), hold.clone());
    look::button("account-move", look::ButtonKind::Borderless, look::ControlSize::Small, "Move")
        .off(moves.off)
        .menu(Anchor::BottomRight, move |menu, window, cx| {
            // Built as it opens, so this is when it starts to hold the card.
            hold.while_menu_open(&menu.open(), window, cx);
            menu_of(&moves, menu)
        })
        .into_any_element()
}

pub(in super::super) fn line_button(moves: &Moves) -> look::MenuButton {
    let moves = moves.clone();
    look::button("reserve-move", look::ButtonKind::Borderless, look::ControlSize::Small, "Move")
        .off(moves.off)
        .menu(Anchor::BottomRight, move |menu, _, _| menu_of(&moves, menu))
}

/// One whose login doesn't work is off, since the hub would refuse it.
fn menu_of(moves: &Moves, menu: look::Menu) -> look::Menu {
    moves.accounts.iter().fold(menu.width(MENU_WIDTH), |menu, choice| {
        let (pane, session, to) = (moves.pane.clone(), moves.session.clone(), choice.clone());
        let chosen = moves.on.as_ref() == Some(&choice.id);
        let row = look::menu_row(choice.called.clone()).chosen(chosen).off(!choice.works);
        let row = match &choice.week {
            Some(week) => row.note(week.clone(), look::NoteKind::Detail),
            None => row,
        };
        menu.row(row.on_choose(move |window, cx| {
            if !chosen {
                let to = to.clone();
                let _ = pane.update(cx, |pane, cx| pane.move_chat(session.clone(), to, false, window, cx));
            }
        }))
    })
}

#[cfg(test)]
mod tests {
    use client_core::records::HubRecords;
    use protocol::model::{HeldLogin, Records};

    use super::*;

    const NOW: i64 = 1_000;

    fn added(id: &str, name: &str, agent: AgentKind, held_login: Option<HeldLogin>) -> Account {
        Account {
            name: Some(name.to_string()),
            login_agent: Some(agent),
            held_login,
            ..protocol::fixtures::account(id)
        }
    }

    fn ending(ends_at_ms: Option<i64>) -> HeldLogin {
        HeldLogin { connected_at_ms: 0, ends_at_ms }
    }

    fn offered_to(on: Option<&str>, accounts: &[Account]) -> Option<Vec<(String, bool)>> {
        let on = on.map(AccountId::from);
        let mut held = HubRecords::default();
        held.apply_list(Records { accounts: accounts.to_vec(), ..Records::default() });
        let choices = offered(AgentKind::Claude, on.as_ref(), &held.snapshot(), &Heard::default(), NOW)?;
        Some(choices.into_iter().map(|choice| (choice.called.to_string(), choice.works)).collect())
    }

    #[test]
    fn a_chat_is_offered_the_logins_that_work_and_the_one_its_on_only_when_it_could_go_elsewhere() {
        let work = added("work", "Work", AgentKind::Claude, Some(ending(None)));
        let personal = added("personal", "Personal", AgentKind::Claude, Some(ending(Some(NOW + 1))));
        let ended = added("ended", "Ended", AgentKind::Claude, Some(ending(Some(NOW))));
        let gone = added("gone", "Gone", AgentKind::Claude, None);
        let codex = added("codex", "Codex", AgentKind::Codex, Some(ending(None)));
        let all = [work.clone(), personal, ended.clone(), gone, codex.clone()];
        let both = |work: bool| Some(vec![("Personal".to_string(), true), ("Work".to_string(), work)]);

        assert_eq!(offered_to(Some("work"), &all), both(true), "the others that work, in order, and its login");
        assert_eq!(
            offered_to(None, std::slice::from_ref(&work)),
            Some(vec![("Work".to_string(), true)]),
            "a chat on none"
        );
        assert_eq!(offered_to(Some("work"), &[work.clone(), ended.clone(), codex]), None, "on the only one that works");
        let on_ended = offered_to(Some("ended"), &[work, ended]);
        assert_eq!(on_ended, Some(vec![("Ended".to_string(), false), ("Work".to_string(), true)]), "its login, off");
        assert_eq!(offered_to(None, &[]), None, "none added");
    }
}
