//! The hub asks the authorization server between finding and keeping, never under the files' lock.

use std::time::Duration;

use protocol::client::ApiError;
use protocol::model::{ToolServer, ToolServerId};
use protocol::worker::TokenNumber;
use tool_sign_in::{RefreshToken, Renewable, Renewal};
use tracing::{info, warn};

use super::kept::{KeptSignIn, KeptTokens};
use super::secret::ToolServerSecret;
use super::sign_ins::kept_in;
use super::{Credentials, ToolServerChange, ToolServers};
use crate::login_files::{Locked, LoginFile};
use crate::store::later_ms;

/// Authorization servers give ones that last an hour or so, so this leaves a check each minute a few tries before the
/// token ends.
pub(crate) const RENEWED_WITH_LEFT: Duration = Duration::from_mins(5);

/// A server's sign-in that's due to be renewed, as it was found, which tells, once its authorization server has
/// answered, whether it's that sign-in still.
#[derive(Clone, Debug)]
pub(crate) struct Due {
    pub(crate) server: ToolServerId,
    pub(crate) renewable: Renewable,
    pub(crate) refresh: RefreshToken,
    pub(crate) of: Held,
}

/// The file they're in, which no other server's ever is, and which of those it has held.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Held {
    file: LoginFile,
    number: TokenNumber,
}

impl Held {
    pub(crate) fn renewed(&self) -> Self {
        Self { file: self.file.clone(), number: self.number.next() }
    }
}

#[derive(Debug, Default)]
pub(crate) struct Checked {
    pub(crate) due: Vec<Due>,
    pub(crate) changed: Vec<ToolServer>,
}

impl ToolServers {
    /// One nothing renews works until its access token ends, and is then gone. One whose end nobody said is used until
    /// it's refused.
    pub(crate) fn check_sign_ins(&self, now_ms: i64) -> Result<Checked, ApiError> {
        self.changing(|files| self.check_sign_ins_in(files, now_ms))
    }

    fn check_sign_ins_in(&self, files: &Locked<'_, ToolServerSecret>, now_ms: i64) -> Result<Checked, ApiError> {
        let mut checked = Checked::default();
        for (server, file) in self.signed_in()? {
            let Some(kept) = kept_in(files, &server.id, &file) else { continue };
            let Some(KeptTokens { ends_at_ms: Some(ends_at_ms), refresh, .. }) = &kept.tokens else { continue };
            match refresh {
                Some(refresh) if *ends_at_ms < later_ms(now_ms, RENEWED_WITH_LEFT) => {
                    checked.due.push(due(server, file, &kept, refresh));
                }
                None if *ends_at_ms <= now_ms => {
                    info!(name: "tool_sign_in.ended", server_id = %server.id, "A tool server's sign-in ended, and nothing renews it");
                    checked.changed.push(self.keep(files, &server.id, &file, kept.gone())?.server);
                }
                Some(_) | None => {}
            }
        }
        Ok(checked)
    }

    /// A token the hub has another in place of is no news of that one.
    pub(crate) fn refused(&self, id: &ToolServerId, refused: TokenNumber) -> Result<Checked, ApiError> {
        self.changing(|files| {
            let mut checked = Checked::default();
            let Some((server, Some(file))) = self.store.tool_server(id)? else { return Ok(checked) };
            let Some(kept) = kept_in(files, id, &file).filter(|kept| kept.number == refused) else {
                return Ok(checked);
            };
            let Some(KeptTokens { refresh, .. }) = &kept.tokens else { return Ok(checked) };
            if let Some(refresh) = refresh {
                checked.due.push(due(server, file, &kept, refresh));
            } else {
                info!(
                    name: "tool_sign_in.token_refused",
                    server_id = %id,
                    "A tool server refused its sign-in, and nothing renews it"
                );
                checked.changed.push(self.keep(files, id, &file, kept.gone())?.server);
            }
            Ok(checked)
        })
    }

    #[cfg(test)]
    pub(crate) fn holds(&self, due: &Due) -> Result<bool, ApiError> {
        Ok(self.held_still(&self.files.lock(), due)?.is_some())
    }

    pub(crate) fn credentials(&self, due: &Due) -> Result<Option<Credentials>, ApiError> {
        let files = self.files.lock();
        if self.held_still(&files, due)?.is_none() {
            return Ok(None);
        }
        self.renewal_credentials(&files, &due.server, &due.renewable).map(Some)
    }

    /// A late rejection of a previous secret says nothing about its replacement.
    pub(crate) fn cant_renew(&self, due: &Due, rejected: &Credentials) -> Result<Option<ToolServerChange>, ApiError> {
        let files = self.files.lock();
        let Some(mut kept) = self.held_still(&files, due)? else { return Ok(None) };
        if kept.cant_renew || self.renewal_credentials(&files, &due.server, &due.renewable)? != *rejected {
            return Ok(None);
        }
        kept.cant_renew = true;
        self.keep(&files, &due.server, &due.of.file, kept).map(Some)
    }

    /// The new tokens are on disk before anything uses them. `None`, and nothing kept, when the server was removed or
    /// signed in to again meanwhile, since that isn't the sign-in that was asked about.
    pub(crate) fn renewed(
        &self,
        due: &Due,
        renewal: Renewal,
        answered_at_ms: i64,
    ) -> Result<Option<ToolServerChange>, ApiError> {
        self.changing(|files| self.renewed_in(files, due, renewal, answered_at_ms))
    }

    fn renewed_in(
        &self,
        files: &Locked<'_, ToolServerSecret>,
        due: &Due,
        renewal: Renewal,
        answered_at_ms: i64,
    ) -> Result<Option<ToolServerChange>, ApiError> {
        let server_id = &due.server;
        let Some(kept) = self.held_still(files, due)? else {
            info!(name: "tool_sign_in.renewal_let_go", %server_id, "Let go of what renewing a tool server's sign-in came to, as it's another now");
            return Ok(None);
        };
        let kept = match renewal {
            Renewal::Renewed(granted) => kept.renewed(granted, answered_at_ms),
            Renewal::SignInAgain(refused) => {
                warn!(name: "tool_sign_in.refused", %server_id, %refused, "A tool server's sign-in won't be renewed, so it needs signing in to");
                let gone = kept.gone();
                if refused.is_invalid_client() { gone.unregistered() } else { gone }
            }
        };
        self.keep(files, server_id, &due.of.file, kept).map(Some)
    }

    fn held_still(&self, files: &Locked<'_, ToolServerSecret>, due: &Due) -> Result<Option<KeptSignIn>, ApiError> {
        let holds = self.store.tool_server(&due.server)?.and_then(|(_, file)| file);
        let kept = holds.filter(|file| *file == due.of.file).and_then(|file| kept_in(files, &due.server, &file));
        Ok(kept.filter(|kept| kept.number == due.of.number && kept.tokens.is_some()))
    }
}

fn due(server: ToolServer, file: LoginFile, kept: &KeptSignIn, refresh: &RefreshToken) -> Due {
    Due {
        server: server.id,
        renewable: kept.renewable.clone(),
        refresh: refresh.clone(),
        of: Held { file, number: kept.number },
    }
}
