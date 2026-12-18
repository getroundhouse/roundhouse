//! Checked before the browser is opened on it, since a server anyone can name leads to it.

use protocol::client::tool_sign_ins::ToolSignInPage;
use url::Url;

use super::{sent_back, words};
use crate::loopback::Query;

protocol::tokens!(
    /// It says the redirect is this sign-in's.
    State,
);

pub(super) struct SignInPage {
    url: Url,
    host: String,
    state: State,
}

impl SignInPage {
    /// The sign-in's page, if it's on the web, with no login in its address, and one `state` in it. A page with none
    /// would have any redirect taken for this sign-in's.
    pub(super) fn checked(page: &ToolSignInPage) -> Option<SignInPage> {
        Self::parse(page.as_str())
    }

    fn parse(address: &str) -> Option<SignInPage> {
        let url = Url::parse(address).ok()?;
        let on_the_web = matches!(url.scheme(), "http" | "https");
        let bare = url.username().is_empty() && url.password().is_none();
        let host = url.host_str()?.to_string();
        let state = Query::new(url.query()?).value("state").filter(|state| !state.is_empty())?;
        (on_the_web && bare).then(|| SignInPage { url, host, state: State::new(state) })
    }

    pub(super) fn host(&self) -> &str {
        &self.host
    }

    pub(super) fn state(&self) -> &State {
        &self.state
    }

    pub(super) fn url(&self) -> &str {
        self.url.as_str()
    }
}

/// The browser uses the same loopback callback for both grants. Only a tool server can choose its own issuer.
pub(crate) fn listen_for_plan(
    bound: crate::loopback::Bound,
    page: &protocol::client::account_sign_ins::AccountSignInPage,
    limit: std::time::Duration,
) -> Result<crate::loopback::Listening<protocol::client::tool_sign_ins::ToolSignInReturned>, String> {
    let checked = SignInPage::parse(page.as_str()).ok_or(words::NO_PAGE)?;
    let url = &checked.url;
    let redirect = protocol::client::tool_sign_ins::redirect(bound.address().port());
    let query = crate::loopback::Query::new(url.query().unwrap_or_default());
    if url.origin().ascii_serialization() != "https://auth.openai.com"
        || url.path() != "/api/accounts/authorize"
        || query.value("redirect_uri").as_deref() != Some(redirect.as_str())
    {
        return Err(words::NO_PAGE.to_string());
    }
    sent_back::listen(bound, checked.state().clone(), sent_back::Flow::Plan, limit)
        .map_err(|e| words::couldnt_listen(&e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chatgpt_has_to_send_the_browser_back_to_this_listener() {
        use protocol::client::account_sign_ins::AccountSignInPage;
        use protocol::client::tool_sign_ins::redirect;

        let bound = crate::loopback::Bound::new().unwrap();
        let other = crate::loopback::Bound::new().unwrap();
        let wrong = redirect(other.address().port());
        let page = AccountSignInPage::new(format!(
            "https://auth.openai.com/api/accounts/authorize?state=made-up&redirect_uri={wrong}"
        ));
        assert!(listen_for_plan(bound, &page, std::time::Duration::from_secs(1)).is_err());
    }

    #[test]
    fn a_page_is_opened_only_on_the_web_with_no_login_and_one_state() {
        let checked = |page: &str| SignInPage::checked(&ToolSignInPage::new(page));

        let page = checked("https://auth.example.com/authorize?state=a%2Bb&scope=read").unwrap();
        assert_eq!((page.host(), page.state().as_str()), ("auth.example.com", "a+b"));
        assert_eq!(page.url(), "https://auth.example.com/authorize?state=a%2Bb&scope=read");
        assert!(checked("http://127.0.0.1:5000/authorize?state=s").is_some(), "a server the person runs");
        for refused in [
            "file:///Applications/Example.app?state=s",
            "javascript:alert(1)?state=s",
            "example:open?state=s",
            "example://open/page?state=s",
            "https://ada:secret@auth.example.com/authorize?state=s",
            "https://auth.example.com/authorize",
            "https://auth.example.com/authorize?state=",
            "https://auth.example.com/authorize?state=s&state=t",
            "not a url",
        ] {
            assert!(checked(refused).is_none(), "{refused}");
        }
    }
}
