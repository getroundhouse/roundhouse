//! A client sends the manifest to GitHub's form under the account the app is for,
//! `https://github.com/settings/apps/new` for the person's account or
//! `https://github.com/organizations/{org}/settings/apps/new` for an organization's, since the app is private, so only
//! that one can install it. GitHub's answer to the code says whose the app is, so the manifest doesn't.

use serde::{Deserialize, Serialize};

use super::{ClientRequest, ClientResponse, Reply, Request};
use crate::model::{GithubApp, GithubAppId};

/// Asks the hub for a GitHub App's manifest, so it's the hub that decides what an app asks for. `redirect_url` is where
/// GitHub sends the person with the code to give [`GithubAppMake`].
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct GithubAppManifestWrite {
    pub name: String,
    pub redirect_url: String,
}

impl Request for GithubAppManifestWrite {
    type Reply = GithubAppManifest;

    fn into_request(self) -> ClientRequest {
        ClientRequest::GithubAppManifestWrite(self)
    }
}

/// The client sends it to GitHub as it is, as the form's `manifest`, so a client sends what a newer hub asks for too.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct GithubAppManifest {
    pub manifest: serde_json::Value,
}

impl Reply for GithubAppManifest {
    fn read(response: ClientResponse) -> Result<Self, ClientResponse> {
        let ClientResponse::GithubAppManifest(manifest) = response else { return Err(response) };
        Ok(manifest)
    }
}

crate::tokens!(
    /// Good for the app's key within an hour, and until then all it takes to have the key, so it's a secret.
    GithubManifestCode,
);

/// Makes the app from the code GitHub gave, then connects its installations, as [`GithubAppInstallationsConnect`]
/// does. That can fail, as before the person has installed the app, which leaves the app made. Sending the same code
/// again answers with the app's record.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct GithubAppMake {
    pub code: GithubManifestCode,
}

impl Request for GithubAppMake {
    type Reply = GithubApp;

    fn into_request(self) -> ClientRequest {
        ClientRequest::GithubAppMake(self)
    }
}

impl Reply for GithubApp {
    fn read(response: ClientResponse) -> Result<Self, ClientResponse> {
        let ClientResponse::GithubApp(app) = response else { return Err(response) };
        Ok(app)
    }
}

/// Connects the installation on the app's owner, the only one a private app has, as an account whose user is the app's
/// bot. The hub also looks once a minute, but connects none that was disconnected, since that was the person's choice.
/// Refused with `Conflict` when the hub can't use the app's key. What was connected before a failure stays connected.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct GithubAppInstallationsConnect {
    pub id: GithubAppId,
}

impl Request for GithubAppInstallationsConnect {
    type Reply = GithubApp;

    fn into_request(self) -> ClientRequest {
        ClientRequest::GithubAppInstallationsConnect(self)
    }
}

/// Forgets its installations' tokens, then its key. Each installation's account stays, holding no login, since the
/// default can name one, so a default that was one blocks until another is chosen. The app isn't deleted or uninstalled
/// on GitHub.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct GithubAppRemove {
    pub id: GithubAppId,
}

impl Request for GithubAppRemove {
    type Reply = GithubApp;

    fn into_request(self) -> ClientRequest {
        ClientRequest::GithubAppRemove(self)
    }
}
