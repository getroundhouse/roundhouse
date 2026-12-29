use client_core::mcp_oauth::{DECLINED, Draft, REJECTED_CLIENT, busy, problem, refusal};
use client_core::tool_sign_ins::{Begun, NoPage, begun, couldnt_finish, couldnt_start};
use client_core::{ClientError, Hub, new_tool_sign_in_id};
use gpui_kit::Context;
use protocol::client::mcp_oauth::{Finish, Finished, McpOAuthClient, OAuthErrorCode, Problem, Review, Started, Target};
use protocol::client::tool_sign_ins::{
    REDIRECT_PORTS, ToolSignInCancel, ToolSignInFinish, ToolSignInPage, ToolSignInReturned, ToolSignInStart, redirect,
};
use protocol::model::{ProjectId, ToolSignInId};

use super::page::SignInPage;
use super::under_way::{Finishing, SignInTo, Stands, Starting, UnderWay, Waiting};
use super::{ToolSigningIn, sent_back, words};
use crate::loopback::{Bound, Ended};
use crate::timers::Timers;

impl ToolSigningIn {
    /// The card or dialog may have been drawn before another sign-in started.
    pub(crate) fn start(&mut self, project: &ProjectId, to: SignInTo, cx: &mut Context<Self>) -> bool {
        if self.blocking_for(project, to.server_id()).is_some() {
            return false;
        }
        if let SignInTo::Again { id, .. } = &to
            && let Some(hub) = self.hub.as_ref().filter(|hub| hub.has_mcp_oauth())
        {
            let Some(records) = hub.records().map(|feed| feed.snapshot()) else { return false };
            let Some(server) = records.tool_server(id) else {
                return false;
            };
            let Some(project) = records.project(project).filter(|p| p.has_tool_server(id)) else {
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
            self.remember(project.id.clone(), UnderWay { id: id.clone(), to, stands, oauth: None });
            cx.spawn(async move |this, cx| {
                let answer = asked.await.map_err(ClientError::from);
                let _ = this.update(cx, |this, cx| this.resume(&id, target, answer, cx));
            })
            .detach();
            cx.notify();
            return true;
        }
        self.start_with(project, to, None, cx).is_some()
    }

    fn resume(
        &mut self,
        id: &ToolSignInId,
        target: Target,
        answer: client_core::Result<Review>,
        cx: &mut Context<Self>,
    ) {
        let Some((project, mut current)) = self.take(id) else { return };
        current.stands = match answer {
            Err(error) => Stands::Failed(couldnt_start(&error)),
            Ok(Review::Failed(why)) => Stands::Failed(problem(why).into()),
            Ok(review) => match Draft::reviewed(target, review) {
                Ok(draft) if draft.ready() && (!draft.supplied() || draft.settings.current.is_some()) => {
                    self.start_with(&project, current.to, Some(draft), cx);
                    return;
                }
                Ok(_) => Stands::Review("Check the client and permissions before signing in again.".into()),
                Err(why) => Stands::NoWay(NoPage::CantSignIn(why)),
            },
        };
        self.remember(project, current);
        cx.notify();
    }

    pub(crate) fn start_with(
        &mut self,
        project: &ProjectId,
        to: SignInTo,
        oauth: Option<Draft>,
        cx: &mut Context<Self>,
    ) -> Option<ToolSignInId> {
        if self.blocking_for(project, to.server_id()).is_some() {
            return None;
        }
        let id = new_tool_sign_in_id();
        let stands = match self.ask_to_start(&id, &to, oauth.as_ref(), cx) {
            Ok(starting) => Stands::Starting(starting),
            Err(why) => Stands::Failed(why),
        };
        self.remember(project.clone(), UnderWay { id: id.clone(), to, stands, oauth });
        cx.notify();
        Some(id)
    }

    pub(crate) fn open_page(&self, id: &ToolSignInId, cx: &mut Context<Self>) {
        if let Some(UnderWay { stands: Stands::Waiting(waiting), .. }) = self.find(id) {
            cx.open_url(waiting.page.url());
        }
    }

    pub(crate) fn put_away(&mut self, id: &ToolSignInId, cx: &mut Context<Self>) {
        let Some((_, ended)) = self.take(id) else { return };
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
                if let Some(current) = self.attempt(&id)
                    && let Some(draft) = current.oauth.as_mut()
                {
                    draft.registration_required();
                }
                "The service requires a registered OAuth client."
            }
            Ok(Started::Failed(why)) => return self.oauth_failed(&id, why, cx),
        };
        self.end(&id, Stands::Review(message.into()), cx);
    }

    fn oauth_failed(&mut self, id: &ToolSignInId, why: Problem, cx: &mut Context<Self>) {
        let message = problem(why).into();
        let stands = match why {
            Problem::CheckServer => Stands::NoWay(NoPage::CantSignIn(message)),
            Problem::StartAgain | Problem::ProjectMissing => Stands::Failed(message),
            _ => Stands::Review(message),
        };
        self.end(id, stands, cx);
        // A draft with stale discovery or a stale client revision would reopen without asking the hub again.
        if matches!(
            why,
            Problem::Changed
                | Problem::ReviewIssuer
                | Problem::ReviewPermissions
                | Problem::CheckServer
                | Problem::MissingSecret
        ) && let Some(current) = self.attempt(id)
        {
            current.oauth = None;
        }
    }

    fn started(&mut self, id: ToolSignInId, answer: client_core::Result<Begun>, seven: bool, cx: &mut Context<Self>) {
        let Some((project, UnderWay { to, stands, oauth, .. })) = self.take(&id) else {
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
        self.remember(project, UnderWay { id, to, stands, oauth });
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
                let Some(under_way) = self.attempt(id) else { return };
                under_way.stands = Stands::Finishing(Finishing { returned, sent: None });
                self.finish(cx);
                cx.notify();
            }
            // Nothing heard is the listener let go of, which only the sign-in going does, with this wait.
            Some(Ended::TimedOut) => self.end(id, Stands::TimedOut, cx),
            None => self.failed(id, "The sign-in page closed before approval.".into(), cx),
        }
    }

    /// The hub answers the same again when it's sent twice.
    fn finish(&mut self, cx: &mut Context<Self>) {
        let Some(hub) = self.hub.clone() else { return };
        for (_, UnderWay { id, stands, oauth, .. }) in &mut self.attempts {
            let Stands::Finishing(finishing) = stands else { continue };
            let round = hub.round();
            if finishing.sent.as_ref().is_some_and(|(sent_in, _)| *sent_in == round) {
                continue;
            }
            let returned = finishing.returned.clone();
            let seven = oauth.is_some();
            let id = id.clone();
            let hub = hub.clone();
            let answering = cx.spawn(async move |this, cx| {
                let answer = if seven {
                    let finish = Finish { id: id.clone(), returned };
                    hub.send(|api: McpOAuthClient| api.finish(finish)).await.map_err(ClientError::from)
                } else {
                    hub.ask(ToolSignInFinish { id: id.clone(), returned })
                        .recv()
                        .await
                        .map(|s| Finished::SignedIn(s.id))
                };
                let _ = this.update(cx, |this, cx| this.finished(&id, answer, cx));
            });
            finishing.sent = Some((round, answering));
        }
    }

    fn refused(&mut self, id: &ToolSignInId, code: &OAuthErrorCode, cx: &mut Context<Self>) {
        let Some(current) = self.find(id) else { return };
        if let Some(draft) = &current.oauth {
            let why = refusal(draft, code);
            let stands = match code.as_str() {
                "invalid_scope" if current.setup().is_some() => Stands::Permissions(why),
                "invalid_scope"
                | "unauthorized_client"
                | "invalid_request"
                | "unsupported_response_type"
                | "unsupported_grant_type" => Stands::Review(why),
                _ => Stands::Failed(why),
            };
            self.end(id, stands, cx);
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
            Ok(Finished::RejectedClient) => self.end(id, Stands::Review(REJECTED_CLIENT.into()), cx),
            Ok(Finished::SignedIn(_)) => {
                self.take(id);
                cx.notify();
            }
            Err(e) if e.is_disconnected() => {}
            Err(e) => self.failed(id, couldnt_finish(&e), cx),
        }
    }

    /// The hub forgets it, in case it has it waiting still.
    fn failed(&mut self, id: &ToolSignInId, why: String, cx: &mut Context<Self>) {
        self.end(id, Stands::Failed(why), cx);
    }

    fn end(&mut self, id: &ToolSignInId, stands: Stands, cx: &mut Context<Self>) {
        let Some(under_way) = self.attempt(id) else { return };
        let seven = under_way.oauth.is_some();
        under_way.stands = stands;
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
