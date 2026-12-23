use client_core::mcp_oauth::{DECLINED, Draft, REJECTED_CLIENT, busy, problem, refusal};
use client_core::records::Snapshot;
use client_core::tool_sign_ins::{Begun, begun, couldnt_finish, couldnt_start};
use client_core::{ClientError, Hub, new_tool_sign_in_id};
use gpui_kit::Context;
use protocol::client::mcp_oauth::{Finish, Finished, McpOAuthClient, OAuthErrorCode, Problem, Started, Target};
use protocol::client::tool_sign_ins::{
    REDIRECT_PORTS, SIGN_IN_WAITS, ToolSignInCancel, ToolSignInFinish, ToolSignInPage, ToolSignInReturned,
    ToolSignInStart, redirect,
};
use protocol::model::ToolSignInId;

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
        if let SignInTo::Again { id, .. } = &to
            && let Some(hub) = self.hub.as_ref().filter(|hub| hub.has_mcp_oauth())
        {
            let Some(records) = hub.records().map(|feed| feed.snapshot()) else { return false };
            let Some(server) = records.tool_server(id) else {
                return false;
            };
            let Some(project) = records.projects().iter().find(|p| p.has_tool_server(id)) else {
                return false;
            };
            let target = Target {
                project: project.id.clone(),
                server: id.clone(),
                name: server.name.to_string(),
                url: server.url.as_str().to_owned(),
                existing: Some(server.rev),
            };
            let asked = hub.send(|api: McpOAuthClient| api.inspect(target.clone()));
            let id = new_tool_sign_in_id();
            let stands = Stands::Starting(Starting { bound: None });
            self.under_way = Some(UnderWay { id: id.clone(), to, stands, oauth: None });
            cx.spawn(async move |this, cx| {
                let answer = asked
                    .await
                    .map_err(|e| couldnt_start(&e.into()))
                    .and_then(|review| Draft::reviewed(target, review));
                let _ = this.update(cx, |this, cx| this.resume(&id, answer, cx));
            })
            .detach();
            cx.notify();
            return true;
        }
        self.start_with(to, None, cx)
    }

    fn resume(&mut self, id: &ToolSignInId, answer: Result<Draft, String>, cx: &mut Context<Self>) {
        let Some(mut current) = self.under_way.take_if(|u| &u.id == id) else { return };
        match answer {
            Ok(draft) if draft.ready() && (!draft.supplied() || draft.settings.current.is_some()) => {
                self.start_with(current.to, Some(draft), cx);
                return;
            }
            Ok(_) => {
                current.stands = Stands::Failed("Review OAuth settings for this server in MCP servers first.".into());
            }
            Err(why) => current.stands = Stands::Failed(why),
        }
        self.under_way = Some(current);
        cx.notify();
    }

    pub(crate) fn start_with(&mut self, to: SignInTo, oauth: Option<Draft>, cx: &mut Context<Self>) -> bool {
        if self.blocking().is_some() {
            return false;
        }
        let id = new_tool_sign_in_id();
        let stands = match self.ask_to_start(&id, &to, oauth.as_ref(), cx) {
            Ok(starting) => Stands::Starting(starting),
            Err(why) => Stands::Failed(why),
        };
        self.under_way = Some(UnderWay { id, to, stands, oauth });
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
            self.cancel_at_hub(ended.id, ended.oauth.is_some());
        }
        cx.notify();
    }

    /// What the person was sent back with, which a connection lost, is sent again once a new one has caught up.
    pub(crate) fn hub_is(&mut self, hub: Option<Hub>, cx: &mut Context<Self>) {
        self.hub = hub;
        self.finish(cx);
    }

    fn ask_to_start(
        &self,
        id: &ToolSignInId,
        to: &SignInTo,
        oauth: Option<&Draft>,
        cx: &mut Context<Self>,
    ) -> Result<Starting, String> {
        let hub = self.hub.clone().ok_or(words::NO_HUB)?;
        let fixed = oauth.is_some_and(Draft::supplied);
        let [registered, automatic @ ..] = REDIRECT_PORTS;
        let bound = if fixed {
            Bound::on(registered).map_err(|_| busy(registered))?
        } else {
            Bound::first_free(&automatic).map_err(|e| words::couldnt_listen(&e))?
        };
        let (id, redirect) = (id.clone(), redirect(bound.address().port()));
        if let Some(draft) = oauth {
            let request = draft.begin(id.clone(), redirect).ok_or("Choose an OAuth client.")?;
            let starting = hub.send(|api: McpOAuthClient| api.begin(request));
            cx.spawn(async move |this, cx| {
                let answer = starting.await.map_err(ClientError::from);
                let _ = this.update(cx, |this, cx| this.oauth_started(id, answer, cx));
            })
            .detach();
            return Ok(Starting { bound: Some(bound) });
        }
        let to = to.asked();
        let starting = hub.ask(ToolSignInStart { id: id.clone(), to, redirect });
        // Not with the sign-in, so a start that's answered after it was put away is still cancelled.
        cx.spawn(async move |this, cx| {
            let answer = starting.recv().await;
            let _ = this.update(cx, |this, cx| this.started(id, answer.map(begun), false, cx));
        })
        .detach();
        Ok(Starting { bound: Some(bound) })
    }

    fn oauth_started(&mut self, id: ToolSignInId, answer: client_core::Result<Started>, cx: &mut Context<Self>) {
        let message = match answer {
            Ok(Started::Page(page)) => return self.started(id, Ok(Begun::Page(page)), true, cx),
            Err(e) => return self.started(id, Err(e), true, cx),
            Ok(Started::RegistrationRequired) => {
                if let Some(current) = self.under_way.as_mut().filter(|u| u.id == id)
                    && let Some(draft) = current.oauth.as_mut()
                {
                    draft.registration_required();
                }
                "The service requires a registered OAuth client."
            }
            Ok(Started::Failed(why)) => return self.oauth_failed(&id, why, cx),
        };
        self.failed(&id, message.into(), cx);
    }

    fn oauth_failed(&mut self, id: &ToolSignInId, why: Problem, cx: &mut Context<Self>) {
        self.failed(id, problem(why).into(), cx);
        // A draft with stale discovery or a stale client revision would reopen without asking the hub again.
        if matches!(
            why,
            Problem::Changed
                | Problem::ReviewIssuer
                | Problem::ReviewPermissions
                | Problem::CheckServer
                | Problem::MissingSecret
        ) && let Some(current) = self.under_way.as_mut().filter(|u| &u.id == id)
        {
            current.oauth = None;
        }
    }

    fn started(&mut self, id: ToolSignInId, answer: client_core::Result<Begun>, seven: bool, cx: &mut Context<Self>) {
        let Some(UnderWay { to, stands, oauth, .. }) = self.under_way.take_if(|under_way| under_way.id == id) else {
            // Put away before the hub answered, which may have been before the hub had it to forget.
            if matches!(answer, Ok(Begun::Page(_))) {
                self.cancel_at_hub(id, seven);
            }
            return;
        };
        let Stands::Starting(Starting { bound: Some(bound) }) = stands else { return };
        let stands = match answer {
            Ok(Begun::Page(page)) => self.wait(&id, &page, bound, oauth.as_ref(), cx),
            Ok(Begun::NoPage(no_page)) => Stands::NoWay(no_page),
            Err(e) => Stands::Failed(couldnt_start(&e)),
        };
        self.under_way = Some(UnderWay { id, to, stands, oauth });
        cx.notify();
    }

    fn wait(
        &self,
        id: &ToolSignInId,
        page: &ToolSignInPage,
        bound: Bound,
        draft: Option<&Draft>,
        cx: &mut Context<Self>,
    ) -> Stands {
        let failed = |why: String| {
            self.cancel_at_hub(id.clone(), draft.is_some());
            Stands::Failed(why)
        };
        let Some(page) = SignInPage::checked(page) else { return failed(words::NO_PAGE.to_string()) };
        let flow = sent_back::Flow::Tools { issuer: draft.map(|d| d.settings.issuer.clone()) };
        let listening =
            match sent_back::listen(bound, page.state().clone(), flow, Timers::of(cx).tool_sign_in_sends_back) {
                Ok(listening) => listening,
                Err(e) => return failed(words::couldnt_listen(&e)),
            };
        cx.open_url(page.url());
        let (id, ended) = (id.clone(), listening.ended());
        let sent_back = cx.spawn(async move |this, cx| {
            let ended = ended.recv_async().await;
            let _ = this.update(cx, |this, cx| this.sent_back(&id, ended.ok(), cx));
        });
        Stands::Waiting(Waiting { page, _listening: listening, _sent_back: sent_back })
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
        let Some(UnderWay { id, stands: Stands::Finishing(finishing), oauth, .. }) = &mut self.under_way else {
            return;
        };
        let round = hub.round();
        if finishing.sent.as_ref().is_some_and(|(sent_in, _)| *sent_in == round) {
            return;
        }
        let returned = finishing.returned.clone();
        let seven = oauth.is_some();
        let id = id.clone();
        let answering = cx.spawn(async move |this, cx| {
            let answer = if seven {
                let finish = Finish { id: id.clone(), returned };
                hub.send(|api: McpOAuthClient| api.finish(finish)).await.map_err(ClientError::from)
            } else {
                hub.ask(ToolSignInFinish { id: id.clone(), returned }).recv().await.map(|s| Finished::SignedIn(s.id))
            };
            let _ = this.update(cx, |this, cx| this.finished(&id, answer, cx));
        });
        finishing.sent = Some((round, answering));
    }

    fn refused(&mut self, id: &ToolSignInId, code: &OAuthErrorCode, cx: &mut Context<Self>) {
        if let Some(draft) = self.under_way.as_ref().filter(|u| &u.id == id).and_then(|u| u.oauth.as_ref()) {
            self.failed(id, refusal(draft, code), cx);
        }
    }

    /// A finish cut off by a disconnect is sent again on the next connection.
    pub(super) fn finished(
        &mut self,
        id: &ToolSignInId,
        answer: client_core::Result<Finished>,
        cx: &mut Context<Self>,
    ) {
        match answer {
            Ok(Finished::Failed(why, None)) => self.oauth_failed(id, why, cx),
            Ok(Finished::Failed(_, Some(code))) => self.refused(id, &code, cx),
            Ok(Finished::Declined) => self.failed(id, DECLINED.into(), cx),
            Ok(Finished::RejectedClient) => self.failed(id, REJECTED_CLIENT.into(), cx),
            Ok(Finished::SignedIn(_)) => {
                self.under_way.take_if(|under_way| under_way.id == *id);
                cx.notify();
            }
            Err(e) if e.is_disconnected() => {}
            Err(e) => self.failed(id, couldnt_finish(&e), cx),
        }
    }

    /// The hub forgets it, in case it has it waiting still.
    fn failed(&mut self, id: &ToolSignInId, why: String, cx: &mut Context<Self>) {
        let Some(under_way) = self.under_way.as_mut().filter(|under_way| under_way.id == *id) else { return };
        let seven = under_way.oauth.is_some();
        under_way.stands = Stands::Failed(why);
        self.cancel_at_hub(id.clone(), seven);
        cx.notify();
    }

    /// Asks the hub to cancel the sign-in. Without a hub to ask, it forgets it by itself once it has waited as long as
    /// one does.
    fn cancel_at_hub(&self, id: ToolSignInId, seven: bool) {
        if let Some(hub) = &self.hub {
            // Not waited for: nothing here goes by it, and it runs to the end whatever the window does.
            if seven {
                drop(hub.send(|api: McpOAuthClient| api.cancel(id)));
            } else {
                drop(hub.ask(ToolSignInCancel { id }));
            }
        }
    }
}
