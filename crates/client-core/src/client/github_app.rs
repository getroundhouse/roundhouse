//! The calls about apps of your own: GitHub Apps the person makes through GitHub's manifest flow, which agents act as.

use protocol::client::github_apps::{self, GithubAppManifest, GithubManifestCode};
use protocol::model::{GithubApp, GithubAppId};

use super::{Connection, Result};

impl Connection {
    /// The manifest sends the person back to `redirect_url` once they've made the app, and the client sends it to
    /// GitHub as it is.
    pub fn github_app_manifest_write(&self, name: &str, redirect_url: &str) -> Result<GithubAppManifest> {
        self.call(github_apps::GithubAppManifestWrite {
            name: name.to_string(),
            redirect_url: redirect_url.to_string(),
        })
    }

    /// `code` is what GitHub sent the person back with once they made the app.
    pub fn github_app_make(&self, code: GithubManifestCode) -> Result<GithubApp> {
        self.call(github_apps::GithubAppMake { code })
    }

    pub fn github_app_installations_connect(&self, id: GithubAppId) -> Result<GithubApp> {
        self.call(github_apps::GithubAppInstallationsConnect { id })
    }

    /// Returns the app's record as it last was, and the feed then says it has been removed.
    pub fn github_app_remove(&self, id: GithubAppId) -> Result<GithubApp> {
        self.call(github_apps::GithubAppRemove { id })
    }
}
