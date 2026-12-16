use client_core::records::Snapshot;
use client_core::tool_sign_ins::{Begun, begun, couldnt_finish, couldnt_start};
use client_core::{ClientError, Hub, new_tool_sign_in_id};
use gpui_kit::Context;
use protocol::client::tool_sign_ins::{
    REDIRECT_PORTS, SIGN_IN_WAITS, ToolSignInBegun, ToolSignInCancel, ToolSignInFinish, ToolSignInPage,
    ToolSignInReturned, ToolSignInStart, redirect,
};
use protocol::model::{ToolServer, ToolSignInId};

use super::page::SignInPage;
use super::under_way::{Finishing, SignInTo, Stands, Starting, UnderWay, Waiting};
use super::{sent_back, words};
use crate::loopback::{Bound, Ended};
use crate::timers::Timers;

#[derive(Default)]
pub(crate) struct ToolSigningIn {
    hub: Option<Hub>,
    under_way: Option<UnderWay>,
}

impl ToolSigningIn {
    /// The sign-in under way, from its start until it has signed in or it's put away.
    pub(crate) fn under_way(&self) -> Option<&UnderWay> {
        self.under_way.as_ref()
    }

    pub(crate) fn pending(&self, id: &ToolSignInId) -> bool {
        self.under_way.as_ref().is_some_and(|current| current.id == *id && current.stands.may_wait())
    }

    /// A failed add or edit still holds the person's draft until Settings restores it.
    /// A failed sign-in to an existing account can be retried from either place.
    pub(crate) fn blocking(&self) -> Option<&UnderWay> {
        self.under_way().filter(|current| current.stands.may_wait() || !matches!(current.to, SignInTo::Again { .. }))
    }

    /// A project or server removed elsewhere no longer has a page to cancel from.
    pub(crate) fn follow(&mut self, records: &Snapshot, cx: &mut Context<Self>) {
        if self.under_way().is_some_and(|current| current.project(records).is_none()) {
            self.put_away(cx);
        }
    }

    /// The card or dialog may have been drawn before another sign-in started.
    pub(crate) fn start(&mut self, to: SignInTo, cx: &mut Context<Self>) -> bool {
        if self.blocking().is_some() {
            return false;
        }
        let id = new_tool_sign_in_id();
        let stands = match self.ask_to_start(&id, &to, cx) {
            Ok(starting) => Stands::Starting(starting),
            Err(why) => Stands::Failed(why),
        };
        self.under_way = Some(UnderWay { id, to, stands });
        cx.notify();
        true
    }

    pub(crate) fn open_page(&self, cx: &mut Context<Self>) {
        if let Some(UnderWay { stands: Stands::Waiting(waiting), .. }) = &self.under_way {
            cx.open_url(waiting.page.url());
        }
    }

    pub(crate) fn put_away(&mut self, cx: &mut Context<Self>) {
        let Some(ended) = self.under_way.take() else { return };
        if ended.stands.may_wait() {
            self.cancel_at_hub(ended.id);
        }
        cx.notify();
    }

    /// What the person was sent back with, which a connection lost, is sent again once a new one has caught up.
    pub(crate) fn hub_is(&mut self, hub: Option<Hub>, cx: &mut Context<Self>) {
        self.hub = hub;
        self.finish(cx);
    }

    fn ask_to_start(&self, id: &ToolSignInId, to: &SignInTo, cx: &mut Context<Self>) -> Result<Starting, String> {
        let hub = self.hub.clone().ok_or(words::NO_HUB)?;
        let bound = Bound::first_free(&REDIRECT_PORTS).map_err(|e| words::couldnt_listen(&e))?;
        let (id, to, redirect) = (id.clone(), to.asked(), redirect(bound.address().port()));
        let starting = hub.ask(ToolSignInStart { id: id.clone(), to, redirect });
        // Not with the sign-in, so a start that's answered after it was put away is still cancelled.
        cx.spawn(async move |this, cx| {
            let answer = starting.recv().await;
            let _ = this.update(cx, |this, cx| this.started(id, answer, cx));
        })
        .detach();
        Ok(Starting { bound })
    }

    fn started(&mut self, id: ToolSignInId, answer: client_core::Result<ToolSignInBegun>, cx: &mut Context<Self>) {
        let Some(UnderWay { to, stands, .. }) = self.under_way.take_if(|under_way| under_way.id == id) else {
            // Put away before the hub answered, which may have been before the hub had it to forget.
            if matches!(answer, Ok(ToolSignInBegun::Page { .. })) {
                self.cancel_at_hub(id);
            }
            return;
        };
        let Stands::Starting(Starting { bound }) = stands else { return };
        let stands = match answer.map(begun) {
            Ok(Begun::Page(page)) => self.wait(&id, &page, bound, cx),
            Ok(Begun::NoPage(no_page)) => Stands::NoWay(no_page),
            Err(e) => Stands::Failed(couldnt_start(&e)),
        };
        self.under_way = Some(UnderWay { id, to, stands });
        cx.notify();
    }

    fn wait(&self, id: &ToolSignInId, page: &ToolSignInPage, bound: Bound, cx: &mut Context<Self>) -> Stands {
        let failed = |why: String| {
            self.cancel_at_hub(id.clone());
            Stands::Failed(why)
        };
        let Some(page) = SignInPage::checked(page) else { return failed(words::NO_PAGE.to_string()) };
        let listening = match sent_back::listen(bound, page.state().clone(), Timers::of(cx).tool_sign_in_sends_back) {
            Ok(listening) => listening,
            Err(e) => return failed(words::couldnt_listen(&e)),
        };
        cx.open_url(page.url());
        let (id, ended) = (id.clone(), listening.ended());
        let sent_back = cx.spawn(async move |this, cx| {
            let ended = ended.recv_async().await;
            // Held until the person has been sent back, the limit has passed, or the sign-in has gone.
            drop(listening);
            let _ = this.update(cx, |this, cx| this.sent_back(&id, ended.ok(), cx));
        });
        Stands::Waiting(Waiting { page, _sent_back: sent_back })
    }

    fn sent_back(&mut self, id: &ToolSignInId, ended: Option<Ended<ToolSignInReturned>>, cx: &mut Context<Self>) {
        match ended {
            Some(Ended::Heard(returned)) => {
                let Some(under_way) = self.under_way.as_mut().filter(|under_way| under_way.id == *id) else { return };
                under_way.stands = Stands::Finishing(Finishing { returned, sent: None });
                self.finish(cx);
                cx.notify();
            }
            // Nothing heard is the listener let go of, which only the sign-in going does, with this wait.
            Some(Ended::TimedOut) | None => self.failed(id, words::timed_out(SIGN_IN_WAITS), cx),
        }
    }

    /// The hub answers the same again when it's sent twice.
    fn finish(&mut self, cx: &mut Context<Self>) {
        let Some(hub) = self.hub.clone() else { return };
        let Some(UnderWay { id, stands: Stands::Finishing(finishing), .. }) = &mut self.under_way else { return };
        let round = hub.round();
        if finishing.sent.as_ref().is_some_and(|(sent_in, _)| *sent_in == round) {
            return;
        }
        let returned = finishing.returned.clone();
        let answered = hub.ask(ToolSignInFinish { id: id.clone(), returned });
        let id = id.clone();
        let answering = cx.spawn(async move |this, cx| {
            let answer = answered.recv().await;
            let _ = this.update(cx, |this, cx| this.finished(&id, answer, cx));
        });
        finishing.sent = Some((round, answering));
    }

    /// One the connection lost is sent again on the next connection.
    fn finished(&mut self, id: &ToolSignInId, answer: client_core::Result<ToolServer>, cx: &mut Context<Self>) {
        match answer {
            Ok(_) => {
                self.under_way.take_if(|under_way| under_way.id == *id);
                cx.notify();
            }
            Err(ClientError::Disconnected | ClientError::Io(_)) => {}
            Err(e @ (ClientError::Api(_) | ClientError::Unexpected(_) | ClientError::NoKey(_))) => {
                self.failed(id, couldnt_finish(&e), cx);
            }
        }
    }

    /// The hub forgets it, in case it has it waiting still.
    fn failed(&mut self, id: &ToolSignInId, why: String, cx: &mut Context<Self>) {
        let Some(under_way) = self.under_way.as_mut().filter(|under_way| under_way.id == *id) else { return };
        under_way.stands = Stands::Failed(why);
        self.cancel_at_hub(id.clone());
        cx.notify();
    }

    /// Asks the hub to cancel the sign-in. Without a hub to ask, it forgets it by itself once it has waited as long as
    /// one does.
    fn cancel_at_hub(&self, id: ToolSignInId) {
        if let Some(hub) = &self.hub {
            // Not waited for: nothing here goes by it, and it runs to the end whatever the window does.
            drop(hub.ask(ToolSignInCancel { id }));
        }
    }
}
