const GITHUB_API: &str = "https://api.github.com";

const GITHUB_LOGIN: &str = "https://github.com";

const GITHUB_GIT: &str = "https://github.com";

/// The device flow needs no client secret, so this ID is all a hub has of the app, and it's no secret.
const ROUNDHOUSE_APP: &str = "Ov23liWtqywYN3M2m6EU";

#[derive(Clone, Debug)]
pub struct GithubConfig {
    pub(crate) api: String,
    /// GitHub's device flow, such as `https://github.com`.
    pub(crate) login: String,
    /// Where repositories are served over HTTPS, such as `https://github.com`, for asking whether a push would be
    /// taken.
    pub(crate) git: String,
    pub(crate) client_id: GithubClientId,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct GithubClientId(String);

impl GithubClientId {
    pub(crate) fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

impl GithubConfig {
    pub fn github() -> Self {
        Self::of(GITHUB_API.to_string(), GITHUB_LOGIN.to_string(), GITHUB_GIT.to_string())
    }

    /// Everything at the value of `ENV_TEST_GITHUB_API`, such as a stand-in's address, and otherwise GitHub's
    /// addresses.
    #[cfg(any(test, feature = "testing"))]
    pub fn from_env(var: impl Fn(&str) -> Option<String>) -> Self {
        match var(protocol::testing::ENV_TEST_GITHUB_API) {
            Some(address) => Self::of(address.clone(), address.clone(), address),
            None => Self::github(),
        }
    }

    /// Where the person signed in grants an organization access to the app. An organization that restricts OAuth Apps
    /// shows a sign-in's token none of its private repositories until then.
    pub fn app_page(&self) -> String {
        format!("{}/settings/connections/applications/{}", self.login, self.client_id.as_str())
    }

    fn of(api: String, login: String, git: String) -> Self {
        Self { api, login, git, client_id: GithubClientId::new(ROUNDHOUSE_APP) }
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn at(address: String) -> Self {
        let client_id = GithubClientId::new("a-made-up-client-id");
        Self { api: address.clone(), login: address.clone(), git: address, client_id }
    }
}
