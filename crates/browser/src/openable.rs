use url::Url;

/// Why an address isn't one the browser opens.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum NotOpened {
    #[error("isn't an address")]
    NotAnAddress,
    /// Such as `file:`, which Chrome opens as a file of the machine, or `chrome:`, its own pages.
    #[error("is a `{0}:` address")]
    Scheme(String),
}

/// An `http` or `https` address, as Chrome would read it, so what's checked is what's sent. Chrome opens anything it's
/// given, a file of the machine included, so [`crate::Tab::navigate`] takes only this. No private address is refused,
/// as the owner decided.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Openable(Url);

impl Openable {
    pub fn parse(given: &str) -> Result<Self, NotOpened> {
        let url = Url::parse(given.trim()).map_err(|_| NotOpened::NotAnAddress)?;
        match url.scheme() {
            "http" | "https" => Ok(Self(url)),
            other => Err(NotOpened::Scheme(other.to_string())),
        }
    }

    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_http_and_https_addresses_open_as_chrome_would_read_them() {
        // A tab or a line break anywhere in an address, and a control character at either end, are left out as the
        // URL standard reads it, and so is what's sent.
        let opened = [
            "https://example.com/a?b#c",
            " http://192.168.1.1/ ",
            "HTTPS://EXAMPLE.COM",
            "http://localhost:3000",
            "\u{1}https://example.com/",
            "https://name:password@example.com/",
        ]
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
            "fi\tle:///etc/hosts",
            "java\nscript:alert(1)",
            "\u{1}file:///etc/hosts",
            "blob:https://example.com/x",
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
                Ok("https://example.com/".to_string()),
                Ok("https://name:password@example.com/".to_string()),
            ]
        );
        let schemes = [
            "file",
            "file",
            "chrome",
            "view-source",
            "devtools",
            "chrome-extension",
            "javascript",
            "data",
            "about",
            "file",
            "javascript",
            "file",
            "blob",
        ];
        for (refused, scheme) in refused.iter().zip(schemes) {
            assert_eq!(refused, &Err(NotOpened::Scheme(scheme.to_string())));
        }
        assert_eq!(refused[13..], [Err(NotOpened::NotAnAddress), Err(NotOpened::NotAnAddress)]);
    }
}
