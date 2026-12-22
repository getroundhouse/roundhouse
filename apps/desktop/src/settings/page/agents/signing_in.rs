//! The sign-in belongs to this panel. Closing it drops the listener and cancels any unfinished attempt.
//! A callback is kept across a disconnect so the same finish can be sent once the hub catches up again.

use client_core::{Hub, Round, new_account_sign_in_id, refusals};
use client_ui::chatgpt;
use gpui_kit::{Context, Task};
use protocol::client::account_sign_ins::{
    AccountSignInBegun, AccountSignInCancel, AccountSignInEnded, AccountSignInFinish, AccountSignInReturned,
    AccountSignInStart,
};
use protocol::model::AccountSignInId;

use super::kept::{Form, Kept, Panel, To};
use crate::loopback::{Bound, Ended};
use crate::timers::Timers;
use crate::tool_sign_in::listen_for_plan;

#[derive(Default)]
pub(super) struct SignIn {
    attempt: Option<Attempt>,
    stage: Stage,
    task: Option<Task<()>>,
}

#[derive(Default)]
enum Stage {
    #[default]
    Ready,
    Waiting,
    Finishing {
        returned: AccountSignInReturned,
        sent: Option<Round>,
    },
    Declined,
    Confirm(String),
}

struct Attempt {
    hub: Hub,
    id: AccountSignInId,
}

impl Drop for Attempt {
    fn drop(&mut self) {
        drop(self.hub.ask(AccountSignInCancel { id: self.id.clone() }));
    }
}

impl SignIn {
    pub(super) fn view<'a>(&'a self, to: &'a To) -> chatgpt::Panel<'a> {
        match &self.stage {
            Stage::Ready => match to {
                To::New => chatgpt::Panel::Connect,
                To::Account { name, .. } => chatgpt::Panel::Renew(name),
            },
            Stage::Waiting | Stage::Finishing { .. } => chatgpt::Panel::Waiting,
            Stage::Declined => chatgpt::Panel::Declined,
            Stage::Confirm(name) => chatgpt::Panel::Confirm(name),
        }
    }
}

impl Kept {
    pub(super) fn sign_in(&mut self, cx: &mut Context<Self>) {
        let Some(asking) = &self.asking else { return };
        let Some(Panel { agent, to, form: Form::ChatGpt(plan), refused, .. }) = &mut self.panel else { return };
        if !matches!(plan.stage, Stage::Ready | Stage::Declined) {
            return;
        }
        let bound = match Bound::new() {
            Ok(bound) => bound,
            Err(error) => return self.failed_sign_in(format!("Couldn’t listen for your browser. {error}"), cx),
        };
        let hub = asking.hub.clone();
        let attempt = plan.attempt.get_or_insert_with(|| Attempt { hub: hub.clone(), id: new_account_sign_in_id() });
        let account = match to {
            To::New => None,
            To::Account { id, .. } => Some(id.clone()),
        };
        let id = attempt.id.clone();
        let port = bound.address().port();
        let started = hub.ask(AccountSignInStart { id: id.clone(), account, agent: *agent, port });
        *refused = None;
        plan.stage = Stage::Waiting;
        // A start can reach the hub after its cancel. Cancel again if the answer comes to a closed panel.
        cx.spawn(async move |this, cx| {
            let answer = started.recv().await;
            let accepted = this.update(cx, |this, cx| this.started_sign_in(&id, bound, answer, cx));
            if !matches!(accepted, Ok(true)) {
                drop(hub.ask(AccountSignInCancel { id }));
            }
        })
        .detach();
        cx.notify();
    }

    fn started_sign_in(
        &mut self,
        id: &AccountSignInId,
        bound: Bound,
        answer: client_core::Result<AccountSignInBegun>,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(Panel { form: Form::ChatGpt(plan), .. }) = &mut self.panel else { return false };
        if plan.attempt.as_ref().is_none_or(|attempt| attempt.id != *id) {
            return false;
        }
        let limit = Timers::of(cx).tool_sign_in_sends_back;
        let page = answer
            .map_err(|e| refusals::couldnt("start sign-in", &e))
            .and_then(|begun| listen_for_plan(bound, &begun.page, limit).map(|listener| (begun.page, listener)));
        match page {
            Ok((page, listener)) => {
                cx.open_url(page.as_str());
                plan.task = Some(cx.spawn(async move |this, cx| {
                    let ended = listener.ended().recv_async().await;
                    drop(listener);
                    let _ = this.update(cx, |this, cx| match ended {
                        Ok(Ended::Heard(query)) => this.returned(AccountSignInReturned::new(query.as_str()), cx),
                        Ok(Ended::TimedOut) | Err(_) => this.failed_sign_in("Sign-in timed out. Try again.".into(), cx),
                    });
                }));
            }
            Err(why) => self.failed_sign_in(why, cx),
        }
        true
    }

    fn returned(&mut self, returned: AccountSignInReturned, cx: &mut Context<Self>) {
        let Some(Panel { form: Form::ChatGpt(plan), .. }) = &mut self.panel else { return };
        plan.stage = Stage::Finishing { returned, sent: None };
        self.finish_sign_in(cx);
    }

    pub(super) fn finish_sign_in(&mut self, cx: &mut Context<Self>) {
        let Some(asking) = &self.asking else { return };
        let Some(Panel { form: Form::ChatGpt(plan), .. }) = &mut self.panel else { return };
        let (Some(attempt), Stage::Finishing { returned, sent }) = (&plan.attempt, &mut plan.stage) else { return };
        let round = asking.hub.round();
        if sent.as_ref() == Some(&round) {
            return;
        }
        *sent = Some(round);
        let finish = asking.hub.ask(AccountSignInFinish { id: attempt.id.clone(), returned: returned.clone() });
        plan.task = Some(cx.spawn(async move |this, cx| {
            let result = finish.recv().await;
            let _ = this.update(cx, |this, cx| this.signed_in(result, cx));
        }));
    }

    fn signed_in(&mut self, result: client_core::Result<AccountSignInEnded>, cx: &mut Context<Self>) {
        let Some(Panel { form: Form::ChatGpt(plan), .. }) = &mut self.panel else { return };
        match result {
            Ok(AccountSignInEnded::Declined) => plan.stage = Stage::Declined,
            Ok(AccountSignInEnded::Connected { account }) => {
                self.page = super::super::screens::AgentPage::Login(super::super::screens::Login::Hub(account.id));
                plan.attempt = None;
                plan.stage = Stage::Confirm(account.name.unwrap_or_else(|| "this account".to_string()));
            }
            Ok(AccountSignInEnded::Unknown) => return self.failed_sign_in("Update Roundhouse to sign in.".into(), cx),
            // The next connection sends it again.
            Err(error) if error.is_disconnected() => return,
            Err(error) => return self.failed_sign_in(refusals::couldnt("sign in", &error), cx),
        }
        cx.notify();
    }

    fn failed_sign_in(&mut self, why: String, cx: &mut Context<Self>) {
        if let Some(Panel { form: Form::ChatGpt(plan), refused, .. }) = &mut self.panel {
            *plan = SignIn::default();
            *refused = Some(why);
            cx.notify();
        }
    }
}
