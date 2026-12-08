use url::Url;

/// Why an address isn't one the browser opens.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub(crate) enum NotOpened {
    #[error("isn't an address")]
    NotAnAddress,
    /// Such as `file:`, which Chrome opens as a file of the hub's machine, or `chrome:`, its own pages.
    #[error("is a `{0}:` address")]
    Scheme(String),
}

/// An `http` or `https` address, as Chrome would read it, so what's checked is what's sent. Chrome opens anything it's
/// given, a file of the hub's machine included, so this is the check that stops it. No private address is refused, as
/// the owner decided.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Openable(Url);

impl Openable {
    pub(crate) fn parse(given: &str) -> Result<Self, NotOpened> {
        let url = Url::parse(given.trim()).map_err(|_| NotOpened::NotAnAddress)?;
        match url.scheme() {
            "http" | "https" => Ok(Self(url)),
            other => Err(NotOpened::Scheme(other.to_string())),
        }
    }

    pub(crate) fn as_str(&self) -> &str {
        self.0.as_str()
    }
}

/// Whether a tab showing `address` is one whose page a tool may read or act on: one the browser opens, or the blank
/// page a new tab starts on. A page can't send its tab to any other, as `crates/browser`'s tests of real Chrome show,
/// but going back can return to one, so every tool checks. A `blob:` address of an `http` or `https` page holds what
/// that page made, which a page can open in a tab, and holds nothing of the hub's machine. `data:` and `about:srcdoc`
/// are refused: Chrome doesn't let a page open either as a tab, and neither says whose it is. *Unconfirmed.*
pub(crate) fn shown(address: &str) -> bool {
    if address == "about:blank" {
        return true;
    }
    let Ok(url) = Url::parse(address) else { return false };
    match url.scheme() {
        "http" | "https" => true,
        "blob" => Url::parse(url.path()).is_ok_and(|inner| matches!(inner.scheme(), "http" | "https")),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_http_and_https_addresses_open_as_chrome_would_read_them() {
        let opened =
            ["https://example.com/a?b#c", " http://192.168.1.1/ ", "HTTPS://EXAMPLE.COM", "http://localhost:3000"]
                .map(|given| Openable::parse(given).map(|to| to.as_str().to_string()));
        let refused = [
            "file:///etc/hosts",
            "FILE:///etc/hosts",
            "chrome://version",
            "view-source:https://example.com",
            "devtools://devtools/bundled/inspector.html",
            "chrome-extension://abc/page.html",
            "javascript:alert(1)",
            "data:text/html,hi",
            "about:blank",
            "example.com",
            "",
        ]
        .map(|given| Openable::parse(given).map(|to| to.as_str().to_string()));

        assert_eq!(
            opened,
            [
                Ok("https://example.com/a?b#c".to_string()),
                Ok("http://192.168.1.1/".to_string()),
                Ok("https://example.com/".to_string()),
                Ok("http://localhost:3000/".to_string()),
            ]
        );
        let schemes =
            ["file", "file", "chrome", "view-source", "devtools", "chrome-extension", "javascript", "data", "about"];
        for (refused, scheme) in refused.iter().zip(schemes) {
            assert_eq!(refused, &Err(NotOpened::Scheme(scheme.to_string())));
        }
        assert_eq!(refused[9..], [Err(NotOpened::NotAnAddress), Err(NotOpened::NotAnAddress)]);
    }

    #[test]
    fn a_tab_is_read_only_while_it_shows_a_page_the_browser_opens_or_the_blank_page() {
        let read = ["https://example.com/", "http://127.0.0.1:8080/x", "about:blank", "blob:https://example.com/0f3c"];
        let not = [
            "file:///etc/hosts",
            "chrome://version/",
            "chrome-error://chromewebdata/",
            "view-source:https://example.com/",
            "about:srcdoc",
            "about:blank#x",
            "data:text/html,hi",
            "blob:null/0f3c",
            "",
        ];

        assert_eq!(read.map(shown), [true; 4]);
        assert_eq!(not.map(shown), [false; 9]);
    }
}
