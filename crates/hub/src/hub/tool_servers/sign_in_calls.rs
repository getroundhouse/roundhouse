use std::sync::Arc;

use protocol::client::tool_sign_ins::{
    ToolSignInBegun, ToolSignInFinish, ToolSignInPage, ToolSignInStart, ToolSignInTo,
};
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{ToolServer, ToolServerId, ToolSignInId};
use tool_sign_in::{Failure, Found, Pending, RedirectUri, Registration, Returned, Started, TakenAs, Way};
use tracing::{info, warn};

use super::super::{Hub, off_thread};
use super::ToolSignIns;
use super::waiting::{Stage, WaitingSignIn};
use crate::tool_servers::SigningIn;

impl Hub {
    /// It waits from before its server is asked how to sign in to it, so one cancelled meanwhile has no page.
    pub(crate) async fn tool_sign_in_start(&self, asked: ToolSignInStart) -> Result<ToolSignInBegun, ApiError> {
        if matches!(asked.to, ToolSignInTo::New { .. }) {
            return Err(crate::tool_servers::needs_project());
        }
        let ToolSignInStart { id, to, redirect } = asked;
        let servers = Arc::clone(&self.tool_servers);
        let to = off_thread(move || servers.signing_in(to)).await?;
        let sign_in = self.tool_sign_ins.waiting.begin(&id, to, self.now_ms())?;
        let found = self.find_sign_in(&id, &sign_in, &redirect).await;
        self.waits_still(&id, &sign_in)?;
        match found {
            Ok(Begun::Waits { page, pending }) => {
                if let Some((server, registration)) = used_again(&sign_in.to, &pending) {
                    self.tool_sign_ins.in_doubt.used(server, registration);
                }
                *sign_in.stage.lock().await = Stage::OnPage { pending };
                Ok(ToolSignInBegun::Page { page })
            }
            Ok(Begun::Not(why)) => {
                self.tool_sign_ins.waiting.end(&id, &sign_in);
                Ok(why)
            }
            Err(e) => {
                self.tool_sign_ins.waiting.end(&id, &sign_in);
                Err(e)
            }
        }
    }

    pub(crate) async fn tool_sign_in_finish(&self, asked: ToolSignInFinish) -> Result<ToolServer, ApiError> {
        self.finish_from(asked, None).await.map_err(|end| match end {
            End::Other(e) => e,
            End::Provider(e) => e.into(),
        })
    }

    pub(super) async fn finish_from(
        &self,
        asked: ToolSignInFinish,
        device: Option<&protocol::model::DeviceId>,
    ) -> Result<ToolServer, End> {
        let ToolSignInFinish { id, returned } = asked;
        let Some(sign_in) = self.tool_sign_ins.waiting.get(&id, self.now_ms()) else {
            return self.finished_before(id, device.cloned()).await.map_err(End::Other);
        };
        if sign_in.to.device() != device {
            return Err(End::Other(no_sign_in()));
        }
        // Held until it has ended, so one sent again meanwhile is answered with what this comes to.
        let stage = sign_in.stage.lock().await;
        let Stage::OnPage { pending } = &*stage else { return Err(End::Other(no_sign_in())) };
        if !self.tool_sign_ins.waiting.holds(&id, &sign_in) {
            return self.finished_before(id, device.cloned()).await.map_err(End::Other);
        }
        let signed_in = match self.tool_sign_ins.client.finish(pending, Returned::of_query(returned.as_str())).await {
            Ok(signed_in) => signed_in,
            // Nothing of this sign-in, so it still waits.
            Err(e @ Failure::WrongState) => return Err(End::Provider(e)),
            Err(e) => {
                self.tool_sign_ins.waiting.end(&id, &sign_in);
                if e.is_invalid_client() {
                    self.forget_registration(&sign_in, pending).await;
                }
                // Its page sends the person back only to a client it knows.
                if e.was_sent_back()
                    && let Some((server, _)) = used_again(&sign_in.to, pending)
                {
                    self.tool_sign_ins.in_doubt.settled(server);
                }
                return Err(End::Provider(e));
            }
        };
        // Cancelled as its tokens were asked for. One cancelled from here on is finished all the same.
        if !self.tool_sign_ins.waiting.holds(&id, &sign_in) {
            return Err(End::Other(no_sign_in()));
        }
        let given_at_ms = self.now_ms();
        let (servers, made_by, to) = (Arc::clone(&self.tool_servers), id.clone(), Arc::clone(&sign_in));
        let kept = off_thread(move || servers.keep_sign_in(made_by, &to.to, signed_in, given_at_ms)).await;
        self.tool_sign_ins.waiting.end(&id, &sign_in);
        let server = self.announce_tool_server(kept.map_err(End::Other)?);
        self.tool_sign_ins.in_doubt.settled(&server.id);
        info!(name: "tool_sign_in.signed_in", server_id = %server.id, "Signed in to a tool server");
        Ok(server)
    }

    pub(crate) fn tool_sign_in_cancel(&self, id: &ToolSignInId) {
        self.tool_sign_ins.waiting.cancel_from(id, None);
    }

    async fn finished_before(
        &self,
        id: ToolSignInId,
        device: Option<protocol::model::DeviceId>,
    ) -> Result<ToolServer, ApiError> {
        let servers = Arc::clone(&self.tool_servers);
        off_thread(move || servers.signed_in_by(&id, device.as_ref())).await?.ok_or_else(no_sign_in)
    }

    async fn find_sign_in(
        &self,
        id: &ToolSignInId,
        sign_in: &Arc<WaitingSignIn>,
        redirect: &str,
    ) -> Result<Begun, ApiError> {
        let redirect =
            RedirectUri::parse(redirect).map_err(|e| ApiError::new(ErrorCode::InvalidRequest, e.to_string()))?;
        Ok(match self.tool_sign_ins.client.find(sign_in.to.url()).await? {
            Found::SignIn(way) => {
                // Registering can't be undone, so one that was cancelled meanwhile doesn't.
                self.waits_still(id, sign_in)?;
                self.begin_sign_in(*way, &sign_in.to, redirect).await?
            }
            Found::NoSignIn => Begun::Not(ToolSignInBegun::NoSignIn),
            Found::NoWay(why) => Begun::Not(ToolSignInBegun::NoWay { why }),
        })
    }

    /// Asks to be allowed what the sign-in before was asked for and granted, and what the server has wanted since, as
    /// the client it was signed in with before where that's one to use again.
    async fn begin_sign_in(&self, way: Way, to: &SigningIn, redirect: RedirectUri) -> Result<Begun, Failure> {
        let ToolSignIns { client, in_doubt, .. } = &self.tool_sign_ins;
        let before = to.registered().filter(|(server, before)| !in_doubt.holds(server, before));
        let taken = client.client_for(&way, &redirect, before.map(|(_, before)| before)).await?;
        let taken_as = match taken {
            TakenAs::Client(taken_as) => taken_as,
            TakenAs::NoWay(why) => return Ok(Begun::Not(ToolSignInBegun::NoWay { why })),
        };
        let scopes = way.scopes().clone().and(&to.asked_before(way.issuer()));
        let Started { page, pending } = client.begin(way, taken_as, scopes, redirect)?;
        Ok(Begun::Waits { page: ToolSignInPage::new(page.as_str()), pending: Box::new(pending) })
    }

    pub(super) fn waits_still(&self, id: &ToolSignInId, sign_in: &Arc<WaitingSignIn>) -> Result<(), ApiError> {
        if self.tool_sign_ins.waiting.holds(id, sign_in) {
            return Ok(());
        }
        Err(ApiError::new(ErrorCode::Conflict, "the sign-in was cancelled"))
    }

    async fn forget_registration(&self, sign_in: &Arc<WaitingSignIn>, pending: &Pending) {
        let Some(registration) = pending.registration().cloned() else { return };
        let (servers, to) = (Arc::clone(&self.tool_servers), Arc::clone(sign_in));
        if let Err(e) = off_thread(move || servers.forget_registration(&to.to, &registration)).await {
            // The next sign-in registers again all the same, unless this hub stops first.
            warn!(
                name: "tool_sign_in.registration_kept",
                error = e.message,
                "Couldn't forget a registration that a tool server's authorization server doesn't know"
            );
        }
    }
}

enum Begun {
    Waits {
        page: ToolSignInPage,
        pending: Box<Pending>,
    },
    /// No sign-in, as the start is answered.
    Not(ToolSignInBegun),
}

fn used_again<'a>(to: &'a SigningIn, pending: &Pending) -> Option<(&'a ToolServerId, &'a Registration)> {
    to.registered().filter(|(_, before)| pending.registration() == Some(*before))
}

fn no_sign_in() -> ApiError {
    ApiError::new(ErrorCode::NotFound, "that sign-in to an MCP server has ended")
}

pub(super) enum End {
    Other(ApiError),
    Provider(Failure),
}
