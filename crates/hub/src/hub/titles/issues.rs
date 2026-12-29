//! Only GitHub issue links can add context to the first prompt. Use the same lookup and permissions as a
//! reference shown in the chat. No link is opened by the agent.
use std::time::Duration;

use protocol::model::{Reference, ReferenceAsk, ReferenceRead, WorkspaceId};
use protocol::short_text::one_line;

use super::super::Hub;

fn issue_in(prompt: &str) -> Option<ReferenceAsk> {
    prompt
        .split(|c: char| c.is_whitespace() || "[]()<>\u{60}\"'".contains(c))
        .find_map(|word| ReferenceAsk::github_issue_url(word.trim_end_matches(['.', ',', '!'])))
}

impl Hub {
    pub(super) async fn issue_headline(&self, workspace: &WorkspaceId, prompt: &str) -> Option<String> {
        if let Some(ask) = issue_in(prompt) {
            let read = self.references_read(workspace, vec![ask]);
            if let Ok(Ok(found)) = tokio::time::timeout(Duration::from_secs(2), read).await
                && let Some(ReferenceRead::Found { reference }) = found.first()
                && let Reference::Issue(issue) = reference.as_ref()
            {
                return Some(one_line(&issue.summary.said.about.title, 240));
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use protocol::model::GithubRepositoryName;

    use super::*;

    #[test]
    fn only_an_issue_link_goes_to_the_hubs_github_lookup() {
        let ask = issue_in("Fix [this](https://github.com/org/demo/issues/15#issuecomment-1).").unwrap();
        assert_eq!(ask.repository, GithubRepositoryName::new("org", "demo").unwrap());
        assert_eq!(ask.number.get(), 15);
        for link in [
            "https://example.org/https://github.com/org/demo/issues/15",
            "https://github.com/org/demo/pull/15",
            "http://github.com/org/demo/issues/15",
            "https://github.com/org/demo/issues/0",
            "https://github.com/org/demo/issues/4/edit",
        ] {
            assert!(issue_in(link).is_none());
        }
    }
}
