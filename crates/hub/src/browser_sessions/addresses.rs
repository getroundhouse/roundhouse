use url::Url;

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
