use std::time::Instant;

use protocol::client::github_accounts::{self, ConnectGh, GithubLoginsClient, LOGIN_TIMEOUT};
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{
    GhLogin, GithubAccount, GithubAccountId, GithubSignIn, GithubSignInId, GithubToken, HubSettings, MachineLogins,
};

use super::{Connection, Reply, Result};
use crate::Hub;

impl Hub {
    pub fn gh_login(&self) -> Reply<GhLogin> {
        let deadline = Instant::now() + LOGIN_TIMEOUT;
        self.start_read(move |connection| Ok(connection.github_logins(deadline)?.gh_login().enqueue()?.wait()?))
    }

    pub fn machine_logins(&self) -> Reply<MachineLogins> {
        let deadline = Instant::now() + LOGIN_TIMEOUT;
        self.start_read(move |connection| Ok(connection.github_logins(deadline)?.machine_logins().enqueue()?.wait()?))
    }

    pub fn connect_gh(&self) -> Reply<()> {
        let deadline = Instant::now() + LOGIN_TIMEOUT;
        self.start(move |connection| {
            let call = connection.github_logins(deadline)?.connect_gh();
            let mut attempt = connection.lasting().recorder.begin::<ConnectGh>(false);
            let result =
                call.enqueue().and_then(rrpc::Pending::wait).map_err(crate::ClientError::from).and_then(|answer| {
                    match answer {
                        ConnectGh::Connected => Ok(()),
                        ConnectGh::Conflict(why) => Err(ApiError::new(ErrorCode::Conflict, why).into()),
                        ConnectGh::Invalid(why) => Err(ApiError::new(ErrorCode::InvalidRequest, why).into()),
                        ConnectGh::Unavailable(why) => Err(ApiError::new(ErrorCode::Unavailable, why).into()),
                    }
                });
            if let (Some(attempt), Err(error)) = (&mut attempt, &result) {
                attempt.failed(error);
            }
            result
        })
    }
}

impl Connection {
    /// A new account, or with `account`, in place of that account's login, as renewing it does.
    pub fn github_account_connect(
        &self,
        token: GithubToken,
        account: Option<GithubAccountId>,
    ) -> Result<GithubAccount> {
        self.call(github_accounts::GithubAccountConnect { token, id: account })
    }

    fn github_logins(&self, deadline: Instant) -> Result<GithubLoginsClient> {
        Ok(GithubLoginsClient::new(self.ready_application()?.client(deadline)))
    }

    /// Forgets the account's login, and keeps its record.
    pub fn github_account_disconnect(&self, id: &GithubAccountId) -> Result<GithubAccount> {
        self.call(github_accounts::GithubAccountDisconnect { id: id.clone() })
    }

    /// `None` makes each machine's own login the default.
    pub fn github_account_set_default(&self, account: Option<GithubAccountId>) -> Result<HubSettings> {
        self.call(github_accounts::GithubAccountSetDefault { apply_to: Vec::new(), account })
    }

    /// `id` is a new one from [`new_github_sign_in_id`]. Its record says the code to type and where.
    pub fn github_sign_in_start(&self, id: &GithubSignInId) -> Result<GithubSignIn> {
        self.call(github_accounts::GithubSignInStart { id: id.clone() })
    }

    pub fn github_sign_in_cancel(&self, id: &GithubSignInId) -> Result<GithubSignIn> {
        self.call(github_accounts::GithubSignInCancel { id: id.clone() })
    }
}

/// A new ID for a sign-in with GitHub, chosen by the client, so sending its start again is the same sign-in.
pub fn new_github_sign_in_id() -> GithubSignInId {
    GithubSignInId::from(uuid::Uuid::new_v4().to_string())
}

#[cfg(test)]
#[test]
fn github_logins_never_use_the_control_connection() {
    use protocol::client::ClientRequest;

    let (connection, heard) = super::queries::control_pipe("desktop");
    // Make the connection ready without starting the hub's background records subscription.
    let kept = std::sync::Arc::new(crate::hub::Kept::new());
    kept.set_ready(Some(connection));
    let hub = Hub::of(kept);

    assert!(hub.machine_logins().wait().unwrap_err().is_unsupported());
    assert!(hub.gh_login().wait().unwrap_err().is_unsupported());
    assert!(hub.connect_gh().wait().unwrap_err().is_unsupported());
    assert!(heard.try_iter().all(|request| matches!(request, ClientRequest::Hello(_))));
}
