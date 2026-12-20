use std::time::Instant;

use protocol::client::ErrorCode;
use protocol::client::github_accounts::{ConnectGh, GithubLogins};
use protocol::model::{GhLogin, MachineLogins};
use rrpc::{Context, Error, HandlerResult};

use super::lists::failure;
use super::rpc::Service;
use crate::hub::Counted;

impl GithubLogins for Service {
    async fn machine_logins(&self, cx: Context) -> HandlerResult<MachineLogins> {
        cx.reply(self.read_until(cx.deadline(), self.hub.hub_machine_logins()).await?)
    }

    async fn gh_login(&self, cx: Context) -> HandlerResult<GhLogin> {
        let login = self.read_until(cx.deadline(), self.hub.hub_gh_login()).await?;
        cx.reply(login.map_err(|e| failure(e.code))?)
    }

    async fn connect_gh(&self, cx: Context) -> HandlerResult<ConnectGh> {
        let deadline = cx.deadline();
        let login = self.read_until(deadline, self.hub.verified_gh_login()).await?;
        let result = match login {
            Err(e) => Err(e),
            Ok((owner, token)) => {
                let hub = self.hub.clone();
                let access = self.access.clone();
                let count = Counted::request(&hub);
                // Once the write starts, publish its records even if the caller stops waiting.
                tokio::spawn(async move {
                    let _count = count;
                    access.authorize_registered()?;
                    if Instant::now() >= deadline {
                        return Ok(None);
                    }
                    hub.github_account_connect_gh(owner, token).await.map(Some)
                })
                .await
                .map_err(|_| Error::Internal)?
            }
        };
        self.access.authorize().map_err(|e| failure(e.code))?;
        cx.reply(match result {
            Ok(Some(_)) => ConnectGh::Connected,
            Ok(None) => return Err(Error::Timeout),
            Err(e) if e.code == ErrorCode::Conflict => ConnectGh::Conflict(e.message),
            Err(e) if e.code == ErrorCode::InvalidRequest => ConnectGh::Invalid(e.message),
            Err(e) if e.code == ErrorCode::Unavailable => ConnectGh::Unavailable(e.message),
            Err(e) => return Err(failure(e.code)),
        })
    }
}

#[cfg(test)]
mod tests {
    use protocol::client::v7::ClientToHub;

    use super::*;
    use crate::hub::tests::hub_in;
    use crate::server::tests::{WAIT, revocable_service};

    #[tokio::test]
    async fn expired_and_revoked_calls_cannot_read_or_connect_a_login() {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_in(dir.path());
        let client = hub.updates.clients.connection();
        let (service, revoke) = revocable_service(hub, &client);
        for (deadline, error) in [(Instant::now(), Error::Timeout), (Instant::now() + WAIT, Error::Unauthorized)] {
            if error == Error::Unauthorized {
                revoke.send(true).unwrap();
            }
            let cx =
                |name| Context::incoming(ClientToHub::spec().method(name).unwrap(), deadline, None, false).unwrap();
            assert_eq!(service.machine_logins(cx("GithubLogins.machine_logins")).await.err(), Some(error));
            assert_eq!(service.gh_login(cx("GithubLogins.gh_login")).await.err(), Some(error));
            assert_eq!(service.connect_gh(cx("GithubLogins.connect_gh")).await.err(), Some(error));
        }
    }
}
