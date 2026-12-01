#![expect(clippy::unwrap_used, reason = "only tests use it, so failing loudly is what it should do")]

use crate::loopback::browsing::{Fetched, fetch};

#[derive(Debug)]
pub struct Form {
    /// Where it's posted, with the `state` after it.
    pub action: String,
    pub manifest: serde_json::Value,
}

impl Form {
    pub fn state(&self) -> &str {
        self.action.split_once("?state=").unwrap().1
    }
}

pub fn form(page: &str) -> Form {
    let quoted = |after: &str| unescaped(page.split_once(after).unwrap().1.split_once('"').unwrap().0);
    let action = quoted("action=\"");
    let manifest = serde_json::from_str(&quoted("name=\"manifest\" value=\"")).unwrap();
    Form { action, manifest }
}

/// Sends the browser back as GitHub does once the person has made the app, with `code` and the form's `state`.
pub fn come_back(page_url: &str, code: &str) -> Fetched {
    let form = form(&fetch(page_url).body);
    let back = form.manifest["redirect_url"].as_str().unwrap();
    fetch(&format!("{back}?code={code}&state={}", form.state()))
}

fn unescaped(text: &str) -> String {
    let replaced = [("&quot;", "\""), ("&lt;", "<"), ("&gt;", ">"), ("&#39;", "'"), ("&amp;", "&")];
    replaced.into_iter().fold(text.to_string(), |text, (escaped, was)| text.replace(escaped, was))
}
