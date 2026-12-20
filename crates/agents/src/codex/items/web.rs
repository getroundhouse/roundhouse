use protocol::capability::calls::call::{Fetch, FindInPage, WebSearch};
use protocol::capability::calls::output::WebResult;
use protocol::capability::calls::{Call, CallOutput};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
pub(super) struct Searched {
    pub(super) id: String,
    #[serde(default)]
    query: String,
    #[serde(default)]
    action: Option<Action>,
    #[serde(default)]
    results: Option<Vec<Found>>,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum Action {
    Search {
        #[serde(default)]
        query: Option<String>,
    },
    OpenPage {
        #[serde(default)]
        url: Option<String>,
    },
    /// `url` is `None` for the page opened last.
    FindInPage {
        #[serde(default)]
        url: Option<String>,
        #[serde(default)]
        pattern: Option<String>,
    },
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
struct Found {
    #[serde(default)]
    title: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    snippet: Option<String>,
}

impl Searched {
    pub(super) fn call(&self) -> Call {
        match &self.action {
            Some(Action::Search { query }) => Call::WebSearch(WebSearch {
                query: query.clone().unwrap_or_else(|| self.query.clone()),
                only_domains: Vec::new(),
                not_domains: Vec::new(),
            }),
            Some(Action::OpenPage { url }) => Call::Fetch(Fetch { url: url.clone().unwrap_or_default(), asking: None }),
            Some(Action::FindInPage { url, pattern }) => Call::FindInPage(FindInPage {
                url: url.clone().unwrap_or_default(),
                pattern: pattern.clone().unwrap_or_default(),
            }),
            Some(Action::Other) | None => {
                Call::Other { tool: "webSearch".into(), input: json!({ "query": self.query }) }
            }
        }
    }

    /// Empty words where Codex omitted `results`, so they aren't taken for zero matches.
    pub(super) fn output(self) -> CallOutput {
        let Some(found) = self.results else {
            return CallOutput::Words { text: String::new() };
        };
        let results = found
            .into_iter()
            .map(|found| WebResult { title: found.title, url: found.url, snippet: found.snippet })
            .collect();
        CallOutput::WebResults { results, summary: None }
    }
}
