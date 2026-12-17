//! The hub asks the server and its authorization server between working out a sign-in and keeping it, never under the
//! files' lock.

use protocol::client::tool_sign_ins::ToolSignInTo;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{
    ProjectId, ToolServer, ToolServerAuth, ToolServerId, ToolServerName, ToolServerUrl, ToolSignInId, ToolSignInStatus,
};
use protocol::worker::TokenNumber;
use tool_sign_in::{Registration, SignedIn};
use tracing::warn;

use super::kept::KeptSignIn;
use super::secret::{ToolServerSecret, refused};
use super::servers::gone;
use super::signing_in::{Before, To};
use super::{SigningIn, ToolServerChange, ToolServers};
use crate::error::internal;
use crate::login_files::{Locked, LoginFile, Stored};
use crate::store::AddingToolServer;

impl ToolServers {
    // Goes at client protocol 8. Client 6 can't choose or reuse a saved registration.
    pub(crate) fn signing_in(&self, to: ToolSignInTo) -> Result<SigningIn, ApiError> {
        let target = self.sign_in_target(to)?;
        if let Some(id) = target.to.there()
            && self.store.bound_client(id)?.is_some()
        {
            return Err(refused("signing in with this saved OAuth client requires a newer app"));
        }
        Ok(target)
    }

    pub(super) fn sign_in_target(&self, to: ToolSignInTo) -> Result<SigningIn, ApiError> {
        let files = self.files.lock();
        match to {
            ToolSignInTo::New { id, name, url } => self.signing_in_to_new(id, &name, &url, None),
            ToolSignInTo::NewInProject { id, name, url, project } => {
                self.signing_in_to_new(id, &name, &url, Some(project))
            }
            ToolSignInTo::Again { id } => {
                let (server, file) = self.store.tool_server(&id)?.ok_or_else(|| gone(&id))?;
                let (ToolServerAuth::SignIn { .. }, Some(file)) = (server.auth, file) else {
                    return Err(ApiError::new(ErrorCode::InvalidRequest, "that MCP server has no sign-in"));
                };
                let before = kept_in(&files, &id, &file).map(Before::of);
                Ok(SigningIn { reviewed: None, to: To::Again { id, file }, url: server.url, before })
            }
            ToolSignInTo::Edit { id, name, url } => {
                let (server, file) = self.store.tool_server(&id)?.ok_or_else(|| gone(&id))?;
                let changes = self.changes(&server, name, url)?;
                let url = changes.url_of(&server).clone();
                let before = file.as_ref().and_then(|file| kept_in(&files, &id, file)).map(Before::of);
                // What another server was asked to allow is nothing to this one.
                let before = before.map(|before| if changes.move_it(&server) { before.moved() } else { before });
                Ok(SigningIn {
                    reviewed: None,
                    to: To::Edit { id, changes, at: server.url.place(), file },
                    url,
                    before,
                })
            }
            // Not `Unsupported`, which says the hub signs in to no server at all.
            ToolSignInTo::Unknown => {
                Err(ApiError::new(ErrorCode::InvalidRequest, "this hub doesn't know what that would sign in to"))
            }
        }
    }

    /// Refused with `Conflict`, keeping nothing, when another server has taken the name or the ID meanwhile, or the
    /// server has gone or is another. The tokens are on disk before the record says it's signed in to.
    pub(crate) fn keep_sign_in(
        &self,
        made_by: ToolSignInId,
        to: &SigningIn,
        signed_in: SignedIn,
        given_at_ms: i64,
    ) -> Result<ToolServerChange, ApiError> {
        self.changing(|files| {
            if let Some(review) = &to.reviewed {
                let grant = signed_in.renewable.clone();
                self.with_binding(files, review, &grant, |binding| {
                    self.keep_sign_in_to(files, made_by, to, signed_in, given_at_ms, binding)
                })
            } else {
                self.keep_sign_in_to(files, made_by, to, signed_in, given_at_ms, None)
            }
        })
    }

    fn keep_sign_in_to(
        &self,
        files: &Locked<'_, ToolServerSecret>,
        made_by: ToolSignInId,
        to: &SigningIn,
        signed_in: SignedIn,
        given_at_ms: i64,
        binding: Option<&crate::store::Binding<'_>>,
    ) -> Result<ToolServerChange, ApiError> {
        match &to.to {
            To::New { id, name, project } => {
                let project = project.as_ref();
                self.free_for_new(id, name, project)?;
                let kept =
                    KeptSignIn::new(made_by, to.device().cloned(), signed_in, given_at_ms, TokenNumber::FIRST, None);
                let auth = ToolServerAuth::SignIn { status: kept.status() };
                let secret = ToolServerSecret::SignIn(Box::new(kept));
                let server = files.connect(&secret, |file| {
                    let adding = AddingToolServer { id, name, url: &to.url, auth: &auth, secret: Some(file), project };
                    Ok((self.store.add_with_client(&adding, binding)?, None))
                })?;
                self.added(server)
            }
            To::Again { id, file } => {
                // One removed, and added again under its ID, has another file.
                if self.store.tool_server(id)?.is_none_or(|(_, holds)| holds.as_ref() != Some(file)) {
                    return Err(changed_meanwhile());
                }
                let before = kept_in(files, id, file);
                let number = KeptSignIn::next_number(before.as_ref());
                let kept =
                    KeptSignIn::new(made_by, to.device().cloned(), signed_in, given_at_ms, number, before.as_ref());
                self.keep(files, id, file, kept)
            }
            To::Edit { id, changes, at, file } => {
                let there = self.store.tool_server(id)?;
                let (server, holds) = there
                    .filter(|(server, holds)| holds == file && server.url.place() == *at)
                    .ok_or_else(changed_meanwhile)?;
                if let Some(name) = &changes.name {
                    self.free_to_rename(name, id)?;
                }
                let before = holds.as_ref().and_then(|file| kept_in(files, id, file));
                // On from what another server's were too, so its worker's word of one of those is never of one of
                // these.
                let number = KeptSignIn::next_number(before.as_ref());
                let before = before.filter(|_| !changes.move_it(&server));
                let kept =
                    KeptSignIn::new(made_by, to.device().cloned(), signed_in, given_at_ms, number, before.as_ref());
                let auth = ToolServerAuth::SignIn { status: kept.status() };
                let secret = ToolServerSecret::SignIn(Box::new(kept));
                if to.reviewed.is_some() {
                    return files.connect(&secret, |file| {
                        let known = crate::store::KnownBy { auth: &auth, secret: Some(file) };
                        let edit = changes.editing(Some(known));
                        let changed = self.store.edit_with_client(id, &edit, binding)?.ok_or_else(changed_meanwhile)?;
                        Ok((ToolServerChange::to(changed), holds))
                    });
                }
                self.keep_secret(files, (server, holds), changes, &auth, &secret)
            }
        }
    }

    /// Forgets `registration` if the server's kept sign-in was made with it, so signing in again registers again. The
    /// sign-in itself stays until it's refused.
    pub(crate) fn forget_registration(&self, to: &SigningIn, registration: &Registration) -> Result<(), ApiError> {
        let (Some(id), Some(file)) = (to.to.there(), to.to.file()) else { return Ok(()) };
        self.changing(|files| {
            let holds = self.store.tool_server(id)?.is_some_and(|(_, holds)| holds.as_ref() == Some(file));
            let kept = if holds { kept_in(files, id, file) } else { None };
            if let Some(kept) = kept.filter(|kept| kept.registration.as_ref() == Some(registration)) {
                self.keep(files, id, file, kept.unregistered())?;
            }
            Ok(())
        })
    }

    /// If it was the last to, for finishing it again.
    pub(crate) fn signed_in_by(
        &self,
        id: &ToolSignInId,
        device: Option<&protocol::model::DeviceId>,
    ) -> Result<Option<ToolServer>, ApiError> {
        let files = self.files.lock();
        for (server, file) in self.signed_in()? {
            if kept_in(&files, &server.id, &file)
                .is_some_and(|kept| kept.made_by == *id && kept.device.as_ref() == device)
            {
                return Ok(Some(server));
            }
        }
        Ok(None)
    }

    /// The file first, so a hub that stops between leaves a record that [`ToolServers::tidy`] mends.
    pub(super) fn keep(
        &self,
        files: &Locked<'_, ToolServerSecret>,
        id: &ToolServerId,
        file: &LoginFile,
        kept: KeptSignIn,
    ) -> Result<ToolServerChange, ApiError> {
        let status = kept.status();
        files
            .replace(file, &ToolServerSecret::SignIn(Box::new(kept)))
            .map_err(|e| internal(format!("couldn't keep the sign-in: {e}")))?;
        self.say(id, status)
    }

    pub(super) fn say(&self, id: &ToolServerId, status: ToolSignInStatus) -> Result<ToolServerChange, ApiError> {
        let auth = ToolServerAuth::SignIn { status };
        if let Some(server) = self.store.set_tool_server_auth(id, &auth)? {
            return Ok(ToolServerChange::to(server));
        }
        let (server, _) = self.store.tool_server(id)?.ok_or_else(|| gone(id))?;
        Ok(ToolServerChange::none(server))
    }

    pub(super) fn signed_in(&self) -> Result<Vec<(ToolServer, LoginFile)>, ApiError> {
        let servers = self.store.tool_servers_with_secrets()?.into_iter();
        let signed_in = servers.filter(|(server, _)| matches!(server.auth, ToolServerAuth::SignIn { .. }));
        Ok(signed_in.filter_map(|(server, file)| Some((server, file?))).collect())
    }

    /// Where a hub stopped between the two. A status only a newer build knows is left as it is.
    pub(super) fn say_as_kept(&self, files: &Locked<'_, ToolServerSecret>) -> Result<(), ApiError> {
        for (server, file) in self.signed_in()? {
            let ToolServerAuth::SignIn {
                status:
                    ToolSignInStatus::Works
                    | ToolSignInStatus::NeedsSignIn
                    | ToolSignInStatus::NeedsMoreAccess
                    | ToolSignInStatus::CantRenew,
            } = server.auth
            else {
                continue;
            };
            if let Some(kept) = kept_in(files, &server.id, &file) {
                self.say(&server.id, kept.status())?;
            }
        }
        Ok(())
    }

    /// A new server, for `project` alone, or for every project where that's none.
    fn signing_in_to_new(
        &self,
        id: ToolServerId,
        name: &str,
        url: &str,
        project: Option<ProjectId>,
    ) -> Result<SigningIn, ApiError> {
        let (name, url) = (ToolServerName::typed(name)?, ToolServerUrl::typed(url)?);
        self.free_for_new(&id, &name, project.as_ref())?;
        Ok(SigningIn { reviewed: None, to: To::New { id, name, project }, url, before: None })
    }

    fn free_for_new(
        &self,
        id: &ToolServerId,
        name: &ToolServerName,
        project: Option<&ProjectId>,
    ) -> Result<(), ApiError> {
        if self.store.tool_server(id)?.is_some() {
            return Err(ApiError::new(ErrorCode::Conflict, "the hub has that MCP server already"));
        }
        self.free_in(name, id, project)
    }
}

fn changed_meanwhile() -> ApiError {
    let message = "the MCP server was removed, or changed to another, while it was being signed in to";
    ApiError::new(ErrorCode::Conflict, message)
}

/// `None` where it holds none this build reads, and where it can't be read, which is said, so one server's file stops
/// nothing of another's.
pub(super) fn kept_in(files: &Locked<'_, ToolServerSecret>, id: &ToolServerId, file: &LoginFile) -> Option<KeptSignIn> {
    match files.read(file) {
        Ok(Stored::Secret(ToolServerSecret::SignIn(kept))) => Some(*kept),
        Ok(Stored::Secret(ToolServerSecret::Key(_) | ToolServerSecret::OAuth(_)) | Stored::Newer | Stored::Nothing) => {
            None
        }
        Err(e) => {
            warn!(name: "tool_sign_in.read_failed", server_id = %id, error = %e, "Couldn't read a tool server's sign-in");
            None
        }
    }
}
