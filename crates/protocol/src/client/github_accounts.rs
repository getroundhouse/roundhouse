use serde::{Deserialize, Serialize};

use super::{ClientRequest, ClientResponse, Reply, Request};
use crate::model::{
    GhLogin, GithubAccount, GithubAccountId, GithubSignIn, GithubSignInId, GithubToken, HubSettings, MachineLogins,
};

/// The hub never sends the token back. Without `id`, it makes a new account, which becomes the default if it's the
/// first. With `id`, it renews that account's login in place, keeping it the default if it was. A token the hub holds
/// already changes nothing, without asking GitHub. *Unconfirmed:* finding the account of a token the hub holds without
/// asking GitHub.
///
/// Refused with `Conflict` when another account holds the token, or it's another GitHub user's than `id`'s.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct GithubAccountConnect {
    pub token: GithubToken,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<GithubAccountId>,
}

impl Request for GithubAccountConnect {
    type Reply = GithubAccount;

    fn into_request(self) -> ClientRequest {
        ClientRequest::GithubAccountConnect(self)
    }
}

/// Asks for `gh`'s login on the hub's machine, without its token. The hub asks each time, and keeps nothing of it.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct HubGhLogin;

impl Request for HubGhLogin {
    type Reply = GhLogin;

    fn into_request(self) -> ClientRequest {
        ClientRequest::HubGhLogin
    }
}

/// Who `gh` and the SSH key on the hub's machine are on GitHub, which is who agents on the local provider are there.
/// The hub reads them each time it's asked, and never refuses for what it read, which says what it couldn't tell.
/// *Unconfirmed:* reading them only when asked.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct HubMachineLogins;

impl Request for HubMachineLogins {
    type Reply = MachineLogins;

    fn into_request(self) -> ClientRequest {
        ClientRequest::HubMachineLogins
    }
}

impl Reply for MachineLogins {
    fn read(response: ClientResponse) -> Result<Self, ClientResponse> {
        let ClientResponse::MachineLogins(logins) = response else { return Err(response) };
        Ok(logins)
    }
}

impl Reply for GhLogin {
    fn read(response: ClientResponse) -> Result<Self, ClientResponse> {
        let ClientResponse::GhLogin(login) = response else { return Err(response) };
        Ok(login)
    }
}

/// The hub keeps only which user `gh`'s login is for, and reads its token from `gh` each time it checks its logins.
/// Refused with `Conflict` when there's no `gh` or it isn't logged in to github.com.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct GithubAccountConnectGh;

impl Request for GithubAccountConnectGh {
    type Reply = GithubAccount;

    fn into_request(self) -> ClientRequest {
        ClientRequest::GithubAccountConnectGh
    }
}

impl Reply for GithubAccount {
    fn read(response: ClientResponse) -> Result<Self, ClientResponse> {
        let ClientResponse::GithubAccount(account) = response else { return Err(response) };
        Ok(account)
    }
}

/// Forgets the account and its login, and answers with its record as it last was. Disconnecting the default leaves no
/// default. The token isn't revoked on GitHub.
///
/// An app of your own's installation keeps its record, with no login, since the hub's looks for where the app is
/// installed would otherwise connect it again.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct GithubAccountDisconnect {
    pub id: GithubAccountId,
}

impl Request for GithubAccountDisconnect {
    type Reply = GithubAccount;

    fn into_request(self) -> ClientRequest {
        ClientRequest::GithubAccountDisconnect(self)
    }
}

/// `None` leaves no default, so the hub reads nothing of GitHub and blocks the workers it sets up GitHub for. Refused
/// with `Conflict` when the account's login can't be used now.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct GithubAccountSetDefault {
    #[serde(default)]
    pub account: Option<GithubAccountId>,
}

impl Request for GithubAccountSetDefault {
    type Reply = HubSettings;

    fn into_request(self) -> ClientRequest {
        ClientRequest::GithubAccountSetDefault(self)
    }
}

/// Starts signing in through GitHub's device flow, which the hub follows whether or not any client is there. Approved,
/// it makes an account, or renews the login of the same GitHub user's signed-in account, but not one held by a token.
/// Starting one removes every sign-in that has ended. Refused with `Conflict` when as many sign-ins as may wait at once
/// are waiting.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct GithubSignInStart {
    pub id: GithubSignInId,
}

impl Request for GithubSignInStart {
    type Reply = GithubSignIn;

    fn into_request(self) -> ClientRequest {
        ClientRequest::GithubSignInStart(self)
    }
}

impl Reply for GithubSignIn {
    fn read(response: ClientResponse) -> Result<Self, ClientResponse> {
        let ClientResponse::GithubSignIn(sign_in) = response else { return Err(response) };
        Ok(sign_in)
    }
}

/// One GitHub has approved meanwhile stays approved.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct GithubSignInCancel {
    pub id: GithubSignInId,
}

impl Request for GithubSignInCancel {
    type Reply = GithubSignIn;

    fn into_request(self) -> ClientRequest {
        ClientRequest::GithubSignInCancel(self)
    }
}
