use protocol::client::{ApiError, ErrorCode};
use protocol::model::{AccountId, AgentKind, LoginToken};
use tool_sign_in::chatgpt::{Registration, Session};

use super::secret::Secret;
use super::{AccountChange, Logins};
use crate::error::internal;
use crate::login_files::{Locked, LoginFile};
use crate::store::{Connected, Connecting};

/// A sign-in to an existing account must still be replacing the login that was there when the browser opened.
#[derive(Clone, Debug)]
pub(crate) struct Returning {
    pub(crate) id: AccountId,
    pub(crate) registration: Registration,
    pub(crate) file: Option<LoginFile>,
}

pub(crate) struct KeptPlan {
    pub(crate) file: LoginFile,
    pub(crate) session: Box<Session>,
}

/// Keep the expiry with the token it describes. A different run can renew the account before this run uses it.
pub(crate) struct PlanAccess {
    pub(crate) token: LoginToken,
    pub(crate) expires_at_ms: i64,
}

impl PlanAccess {
    pub(crate) fn of(session: &Session) -> Self {
        Self { token: LoginToken::new(session.access.as_str()), expires_at_ms: session.expires_at_ms }
    }
}

fn changed() -> ApiError {
    ApiError::new(ErrorCode::Conflict, "that login changed in Agents. Try again.")
}

fn read(files: &Locked<'_, Secret>, file: &LoginFile) -> Result<Box<Session>, ApiError> {
    match files.read(file).map_err(|e| internal(format!("couldn't read the sign-in: {e}")))?.secret() {
        Some(Secret::ChatGpt(session)) => Ok(session),
        Some(Secret::Token(_)) | None => Err(ApiError::new(ErrorCode::Conflict, "sign in again in Agents")),
    }
}

impl Logins {
    /// A registration stays after disconnect, so the next sign-in can only be to that user and workspace.
    pub(crate) fn returning_to(
        &self,
        agent: AgentKind,
        id: AccountId,
    ) -> Result<(Returning, Option<Box<Session>>), ApiError> {
        let files = self.files.lock();
        let registration = self
            .store
            .registrations(agent)?
            .into_iter()
            .find(|(account, _)| *account == id)
            .map(|(_, saved)| saved)
            .ok_or_else(|| ApiError::new(ErrorCode::InvalidRequest, "that account has no ChatGPT registration"))?;
        let file = self.store.login_row(&id)?.file;
        let session = file.as_ref().map(|file| read(&files, file)).transpose()?;
        Ok((Returning { id, registration, file }, session))
    }

    pub(crate) fn connect_plan(
        &self,
        agent: AgentKind,
        returning: Option<&Returning>,
        session: Session,
        now_ms: i64,
    ) -> Result<AccountChange, ApiError> {
        let files = self.files.lock();
        let registration = &session.registration;
        let known = self.store.registrations(agent)?;
        let same = known.iter().find(|(_, saved)| saved.same_account(registration));
        let (id, name) = if let Some(to) = returning {
            if same.is_none_or(|(id, _)| *id != to.id)
                || !to.registration.same_account(registration)
                || self.store.login_row(&to.id)?.file != to.file
            {
                return Err(changed());
            }
            let name = self.record(&to.id)?.name.unwrap_or_else(|| registration.email.clone());
            (to.id.clone(), name)
        } else {
            if same.is_some() {
                return Err(ApiError::new(ErrorCode::Conflict, "that account is already in Agents. Choose Renew."));
            }
            let id = AccountId::from(format!("{}-login-{}", agent.as_str(), uuid::Uuid::new_v4()));
            let mut names = std::collections::HashSet::new();
            for (other, _) in &known {
                if let Some(name) = self.record(other)?.name {
                    names.insert(name);
                }
            }
            let mut name = registration.email.clone();
            let mut next = 2;
            while names.contains(&name) {
                name = format!("{} ({next})", registration.email);
                next += 1;
            }
            (id, name)
        };
        let registration = registration.clone();
        files.connect(&Secret::ChatGpt(Box::new(session)), |file| {
            let connecting = Connecting {
                account: &id,
                agent,
                name: &name,
                file,
                connected_at_ms: now_ms,
                ends_at_ms: None,
                registration: Some(&registration),
            };
            let Connected { account, replaced, defaults } = self.store.connect_login(&connecting)?;
            Ok((AccountChange { account, changed: true, defaults }, replaced))
        })
    }

    pub(crate) fn plan(&self, id: &AccountId) -> Result<KeptPlan, ApiError> {
        let files = self.files.lock();
        let file = self.store.login_row(id)?.file.ok_or_else(changed)?;
        let session = read(&files, &file)?;
        Ok(KeptPlan { file, session })
    }

    /// Refresh rotates the token, so the new session has to last before a worker sees the new access token.
    pub(crate) fn replace_plan(&self, id: &AccountId, old: &KeptPlan, new: Session) -> Result<(), ApiError> {
        let files = self.files.lock();
        if self.store.login_row(id)?.file.as_ref() != Some(&old.file)
            || !old.session.registration.same_account(&new.registration)
            || read(&files, &old.file)? != old.session
        {
            return Err(changed());
        }
        files
            .replace(&old.file, &Secret::ChatGpt(Box::new(new)))
            .map_err(|e| internal(format!("couldn't save the renewed sign-in: {e}")))
    }
}
