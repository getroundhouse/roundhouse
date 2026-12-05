use protocol::capability::calls::CallOutput;

use super::count;

pub struct Fetch<'a> {
    pub url: &'a str,
    pub prompt: Option<&'a str>,
}

impl Fetch<'_> {
    pub const TITLE: &'static str = "Fetch";
}

pub struct WebSearch<'a> {
    pub query: &'a str,
}

impl WebSearch<'_> {
    pub const TITLE: &'static str = "Search the web";
}

pub fn site(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let host = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    host.trim_prefix("www.")
}

#[derive(Debug, PartialEq, Eq)]
pub struct Link {
    pub title: String,
    pub url: String,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Results<'a> {
    Pages { links: Vec<Link>, findings: &'a str },
    Words(&'a str),
    Unavailable,
}

impl<'a> Results<'a> {
    pub fn of(text: &'a str, output: &'a CallOutput) -> Self {
        match output {
            CallOutput::WebResults { results, summary } => Results::Pages {
                links: results.iter().map(|page| Link { title: page.title.clone(), url: page.url.clone() }).collect(),
                findings: summary.as_deref().map_or("", str::trim),
            },
            CallOutput::Command(_)
            | CallOutput::Lines(_)
            | CallOutput::Image { .. }
            | CallOutput::Document { .. }
            | CallOutput::Changed { .. }
            | CallOutput::Found(_)
            | CallOutput::Paths(_)
            | CallOutput::Page { .. }
            | CallOutput::Report { .. }
            | CallOutput::Mcp { .. }
            | CallOutput::Words { .. }
            | CallOutput::Encrypted
            | CallOutput::Backgrounded { .. }
            | CallOutput::Unknown => {
                let words = text.trim();
                if words.is_empty() { Results::Unavailable } else { Results::Words(words) }
            }
        }
    }

    pub fn links(&self) -> &[Link] {
        match self {
            Results::Pages { links, .. } => links,
            Results::Words(_) | Results::Unavailable => &[],
        }
    }

    pub fn findings(&self) -> &'a str {
        match self {
            Results::Pages { findings, .. } => findings,
            Results::Words(words) => words,
            Results::Unavailable => "",
        }
    }

    pub fn is_empty(&self) -> bool {
        self.links().is_empty() && self.findings().is_empty()
    }

    /// `None` for results given only as words, which can name pages, so they aren't counted.
    pub fn summary(&self) -> Option<String> {
        match self {
            Results::Pages { links, .. } => Some(match links.len() {
                0 => "Nothing found".to_string(),
                n => count(n, "result", "results"),
            }),
            Results::Words(_) => None,
            Results::Unavailable => Some("Results not available".to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use protocol::capability::calls::CallOutput;
    use protocol::capability::calls::output::WebResult;

    use super::super::typed;
    use super::{Link, Results, site};

    fn found(output: &CallOutput, expected: &Results, summary: Option<&str>) {
        let text = typed::output(output);
        let results = Results::of(&text, output);
        assert_eq!(&results, expected, "{output:?}");
        assert_eq!(results.summary().as_deref(), summary);
    }

    #[spec_link::spec("chats/tool-calls/web-calls.md", "opened")]
    #[test]
    fn a_typed_web_search_says_its_pages_apart_from_what_it_made_of_them() {
        let page =
            WebResult { title: "Railway signal".into(), url: "https://example.org/signal".into(), snippet: None };
        let link = Link { title: "Railway signal".into(), url: "https://example.org/signal".into() };
        let pages = CallOutput::WebResults { results: vec![page], summary: Some("A signal shows stop.\n".into()) };

        found(&pages, &Results::Pages { links: vec![link], findings: "A signal shows stop." }, Some("1 result"));
        let nothing = CallOutput::WebResults { results: Vec::new(), summary: None };
        found(&nothing, &Results::Pages { links: Vec::new(), findings: "" }, Some("Nothing found"));
    }

    #[spec_link::spec("chats/tool-calls.md", "a-call-never-shows-what-roundhouse-doesn-t-know")]
    #[test]
    fn a_web_search_said_in_words_says_no_count() {
        let words = CallOutput::Words { text: "Signals show stop, caution or clear.\n".into() };

        found(&words, &Results::Words("Signals show stop, caution or clear."), None);
    }

    #[spec_link::spec("chats/tool-calls.md", "an-opened-call-always-says-something")]
    #[test]
    fn a_web_search_without_result_details_says_results_not_available() {
        let empty = CallOutput::Words { text: "  \n".into() };
        found(&empty, &Results::Unavailable, Some("Results not available"));
        assert!(Results::of("", &empty).is_empty());

        let encrypted = CallOutput::Encrypted;
        found(&encrypted, &Results::Unavailable, Some("Results not available"));
    }

    #[spec_link::spec("chats/tool-calls/web-calls.md", "on-its-line")]
    #[test]
    fn a_page_is_known_by_its_site() {
        assert_eq!(site("https://www.example.org/docs/a?b=1"), "example.org");
        assert_eq!(site("docs.rs/signals"), "docs.rs");
    }
}
