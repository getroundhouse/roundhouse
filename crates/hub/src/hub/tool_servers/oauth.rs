use std::sync::Arc;

use protocol::client::mcp_oauth::{Begin, Finish, Finished, Manage, Problem, Review, Saved, Settings, Started, Target};
use protocol::client::tool_sign_ins::{NoToolSignIn, ToolSignInFinish, ToolSignInPage};
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{ProjectId, ToolScopes, ToolSignInId};
use tool_sign_in::{Failure, Found, RedirectUri, TakenAs, Way};

use super::super::{Hub, off_thread};
use super::sign_in_calls::End;
use super::waiting::{Stage, WaitingSignIn};
use crate::incoming::ClientAccess;
use crate::tool_servers::{Prepared, Reviewed, SigningIn};

impl Hub {
    pub(crate) async fn oauth_clients(&self, project: ProjectId) -> Result<Vec<Saved>, ApiError> {
        let servers = self.tool_servers.clone();
        off_thread(move || servers.clients(&project)).await
    }

    pub(crate) async fn oauth_manage(&self, access: ClientAccess, request: Manage) -> Result<Vec<Saved>, ApiError> {
        let servers = self.tool_servers.clone();
        off_thread(move || servers.manage_client(&access, request)).await
    }

    async fn oauth_target(&self, target: Target) -> Result<SigningIn, ApiError> {
        let servers = self.tool_servers.clone();
        off_thread(move || servers.oauth_target(&target)).await
    }

    pub(crate) async fn oauth_inspect(&self, target: Target) -> Result<Review, ApiError> {
        let to = self.oauth_target(target.clone()).await?;
        let way = match self.tool_sign_ins.client.discover(to.url()).await {
            Ok(Found::SignIn(way)) => way,
            Ok(Found::NoSignIn) => return Ok(Review::NoSignIn),
            Ok(Found::NoWay(NoToolSignIn::NoS256 { .. })) => return Ok(Review::NoPkce),
            Ok(Found::NoWay(_)) | Err(Failure::OtherIssuer { .. }) => return Ok(Review::Unverified),
            Err(e) => return Err(e.into()),
        };
        let issuer = way.issuer().as_str().to_owned();
        let mut clients = self.oauth_clients(target.project).await?;
        clients.retain(|c| c.registration.issuer == issuer);
        let current =
            clients.iter().find(|c| c.servers.contains(&target.server)).map(|c| c.registration.client_id.clone());
        let (required, selected) = to.permissions(&way);
        let mut selected = values(&selected);
        if !way.offered().has("offline_access") && !required.has("offline_access") {
            selected.retain(|id| id != "offline_access");
        }
        Ok(Review::Settings(Settings {
            issuer,
            setup: way.setup(),
            clients,
            offered: values(way.offered()),
            required: values(&required),
            selected,
            current,
        }))
    }

    pub(crate) async fn oauth_begin(&self, access: ClientAccess, request: Begin) -> Result<Started, ApiError> {
        let Begin { id, target, issuer, client, redirect, scopes } = request;
        let redirect = RedirectUri::parse(&redirect).map_err(|e| invalid(e.to_string()))?;
        let mut to = self.oauth_target(target.clone()).await?;
        to.reviewed = Some(Reviewed { access, target, client });
        let waiting = &self.tool_sign_ins.waiting;
        let attempt = waiting.begin(&id, to, self.now_ms())?;
        let result = self.open_oauth(&id, &attempt, &issuer, &scopes, redirect).await;
        if !matches!(result, Ok(Started::Page(_))) {
            waiting.end(&id, &attempt);
        }
        result
    }

    async fn open_oauth(
        &self,
        id: &ToolSignInId,
        attempt: &Arc<WaitingSignIn>,
        issuer: &str,
        scopes: &[String],
        redirect: RedirectUri,
    ) -> Result<Started, ApiError> {
        let client = &self.tool_sign_ins.client;
        let way = match client.discover(attempt.to.url()).await {
            Ok(Found::SignIn(way)) if issuer == way.issuer().as_str() => way,
            Ok(_) | Err(Failure::OtherIssuer { .. }) => return Ok(Started::Failed(Problem::ReviewIssuer)),
            Err(e) => return Err(e.into()),
        };
        let Some(scopes) = validated(&attempt.to, &way, scopes) else {
            return Ok(Started::Failed(Problem::ReviewPermissions));
        };
        self.waits_still(id, attempt)?;
        let (servers, waiting) = (self.tool_servers.clone(), attempt.clone());
        let (way, supplied) = off_thread(move || {
            let review = waiting.to.reviewed.as_ref().ok_or_else(|| invalid("Missing setup."))?;
            let supplied = servers.supplied(review, &way)?;
            Ok::<_, ApiError>((way, supplied))
        })
        .await?;
        let selected = match supplied {
            Prepared::Failed(why) => return Ok(Started::Failed(why)),
            Prepared::Supplied(app) => app,
            Prepared::Automatic => {
                let prior = attempt.to.registered().filter(|(id, app)| !self.tool_sign_ins.in_doubt.holds(id, app));
                match client.client_for(&way, &redirect, prior.map(|(_, app)| app)).await? {
                    TakenAs::Client(app) => app,
                    TakenAs::NoWay(_) => return Ok(Started::RegistrationRequired),
                }
            }
        };
        let started = client.begin_with_scopes(*way, selected, scopes, redirect)?;
        self.waits_still(id, attempt)?;
        if let Some((server, app)) =
            attempt.to.registered().filter(|(_, app)| started.pending.registration() == Some(*app))
        {
            self.tool_sign_ins.in_doubt.used(server, app);
        }
        *attempt.stage.lock().await = Stage::OnPage { pending: Box::new(started.pending) };
        Ok(Started::Page(ToolSignInPage::new(started.page.as_str())))
    }

    pub(crate) async fn oauth_finish(&self, access: &ClientAccess, request: Finish) -> Result<Finished, ApiError> {
        let asked = ToolSignInFinish { id: request.id, returned: request.returned };
        match self.finish_from(asked, Some(&access.key)).await {
            Ok(server) => Ok(Finished::SignedIn(server.id)),
            Err(End::Provider(e)) if e.is_invalid_client() => Ok(Finished::RejectedClient),
            Err(End::Provider(Failure::RefusedByPerson)) => Ok(Finished::Declined),
            Err(End::Provider(Failure::WrongIssuer)) => Ok(Finished::Failed(Problem::ReviewIssuer, None)),
            Err(End::Provider(Failure::NoTokens(error) | Failure::RefusedAtPage(error))) => {
                let code = error.as_str();
                let safe = protocol::client::mcp_oauth::error_identifier(code).then(|| code.to_owned());
                Ok(Finished::Failed(Problem::StartAgain, safe))
            }
            Err(End::Provider(Failure::WrongState)) => Ok(Finished::Failed(Problem::StartAgain, None)),
            Err(End::Provider(e)) => Err(e.into()),
            Err(End::Other(e)) if e.code == ErrorCode::NotFound => Ok(Finished::Failed(Problem::StartAgain, None)),
            Err(End::Other(e)) => Err(e),
        }
    }

    pub(crate) fn oauth_cancel(&self, access: &ClientAccess, id: &ToolSignInId) {
        self.tool_sign_ins.waiting.cancel_from(id, Some(&access.key));
    }
}

fn invalid(message: impl Into<String>) -> ApiError {
    ApiError::new(ErrorCode::InvalidRequest, message)
}

fn values(scopes: &ToolScopes) -> Vec<String> {
    scopes.iter().map(str::to_owned).collect()
}

fn validated(to: &SigningIn, way: &Way, chosen: &[String]) -> Option<ToolScopes> {
    let scopes = ToolScopes::of(chosen);
    let (required, _) = to.permissions(way);
    if scopes.iter().len() != chosen.len()
        || !scopes.has_all(&required)
        || (scopes.is_empty() && !way.offered().is_empty())
    {
        return None;
    }
    way.reviewed_scopes(scopes)
}
