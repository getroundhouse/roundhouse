/// The site an address is on, as a person names it: its host without `www.`, such as `example.org` for
/// `https://www.example.org/docs`. A fetch's line and the browser's summaries both say a page by it. A name and
/// password an address has before its host aren't part of it, since a chat's line shows it. A `\` ends the host as a
/// `/` does, as the URL standard reads an `http` or `https` address, so the site is the one a browser goes to.
pub fn site(address: &str) -> &str {
    let rest = address.split_once("://").map_or(address, |(_, rest)| rest);
    let host = rest.split(['/', '\\', '?', '#']).next().unwrap_or(rest);
    let host = host.rsplit_once('@').map_or(host, |(_, host)| host);
    host.trim_prefix("www.")
}

/// The site of an `http` or `https` address, or `None` for any other, such as `about:blank`, a file or the browser's
/// own pages, which aren't on a site a person knows.
pub fn web_site(address: &str) -> Option<&str> {
    let address = address.trim();
    let (scheme, _) = address.split_once("://")?;
    let site = site(address);
    (["http", "https"].iter().any(|web| scheme.eq_ignore_ascii_case(web)) && !site.is_empty()).then_some(site)
}

#[cfg(test)]
mod tests {
    use super::{site, web_site};

    #[test]
    fn a_page_is_known_by_its_site() {
        assert_eq!(site("https://www.example.org/docs/a?b=1"), "example.org");
        assert_eq!(site("docs.rs/signals"), "docs.rs");
        assert_eq!(site("https://ada:secret@www.example.org/docs"), "example.org", "without who signs in");
        assert_eq!(site("https://evil.example\\@good.example/"), "evil.example", "where a browser goes");
        assert_eq!(site("file:///etc/hosts"), "", "an address with no host has no site");
    }

    #[test]
    fn only_a_web_address_is_on_a_web_site() {
        assert_eq!(web_site(" HTTPS://www.example.org/docs "), Some("example.org"));
        assert_eq!(web_site("http://127.0.0.1:8080/"), Some("127.0.0.1:8080"));
        for address in ["chrome://version", "about:blank", "file:///etc/hosts", "example.org", "https:///", ""] {
            assert_eq!(web_site(address), None, "{address}");
        }
    }
}
