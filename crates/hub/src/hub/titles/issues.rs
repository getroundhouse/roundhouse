//! Only GitHub issue links can add context to the first prompt. Use the same lookup and permissions as a
//! reference shown in the chat. No link is opened by the agent.
use std::time::Duration;

use protocol::model::{GithubRepositoryName, IssueNumber, Reference, ReferenceAsk, ReferenceRead, WorkspaceId};
use protocol::short_text::one_line;

use super::super::Hub;

fn issue_in(prompt: &str) -> Option<ReferenceAsk> {
    prompt.split(|c: char| c.is_whitespace() || "[]()<>\u{60}\"'".contains(c)).find_map(|word| {
        let path = word.strip_prefix("https://github.com/")?.split(['?', '#']).next()?;
        let mut parts = path.trim_end_matches(['.', ',', '!', '/']).split('/');
        let repository = GithubRepositoryName::new(parts.next()?, parts.next()?).ok()?;
        if parts.next()? != "issues" {
            return None;
        }
        let number = IssueNumber::try_from(parts.next()?.parse::<u64>().ok()?).ok()?;
        parts.next().is_none().then_some(ReferenceAsk { repository, number })
    })
}

impl Hub {
    pub(super) async fn with_headline(&self, workspace: &WorkspaceId, prompt: String) -> String {
        if self.title_updates.enabled()
            && let Some(ask) = issue_in(&prompt)
        {
            let read = self.references_read(workspace, vec![ask]);
            if let Ok(Ok(found)) = tokio::time::timeout(Duration::from_secs(2), read).await
                && let Some(ReferenceRead::Found { reference }) = found.first()
                && let Reference::Issue(issue) = reference.as_ref()
            {
                let title = one_line(&issue.summary.said.about.title, 240);
                return format!("{prompt}\n\nLinked GitHub issue title: {title}");
            }
        }
        prompt
    }
}

#[cfg(test)]
mod tests {
    use github::{References, Script, StandIn};
    use protocol::client::switches::Switch;

    use super::*;
    use crate::hub::tests::hub_reading_github;

    #[tokio::test]
    async fn only_the_headline_of_a_readable_issue_is_added_when_updates_are_on() {
        let dir = tempfile::tempdir().unwrap();
        let references = References::default();
        references.set(protocol::fixtures::issue("example/project", 15, "Sign-in emails arrive too late"));
        let github = StandIn::with(Script { references: Some(references.clone()), ..Script::default() }).await;
        let hub = hub_reading_github(dir.path(), github.api());
        let workspace = "w".into();
        let prompt = "Fix https://github.com/example/project/issues/15";
        assert_eq!(hub.with_headline(&workspace, prompt.into()).await, prompt);
        assert_eq!(references.queries(), 0);
        hub.set_test_switch(Switch::KeepTitlesUpToDate, true).await;
        let headline = hub.with_headline(&workspace, prompt.into()).await;
        assert_eq!(headline, format!("{prompt}\n\nLinked GitHub issue title: Sign-in emails arrive too late"));
        let missing = "Fix https://github.com/example/project/issues/17";
        assert_eq!(hub.with_headline(&workspace, missing.into()).await, missing);
    }

    #[test]
    fn only_an_issue_link_goes_to_the_hubs_github_lookup() {
        let ask = issue_in("Fix [this](https://github.com/org/demo/issues/15#issuecomment-1).").unwrap();
        assert_eq!(ask.repository, GithubRepositoryName::new("org", "demo").unwrap());
        assert_eq!(ask.number.get(), 15);
        for link in [
            "https://example.org/https://github.com/org/demo/issues/15",
            "https://github.com/org/demo/pull/15",
            "https://github.com/org/demo/issues/0",
            "https://github.com/org/demo/issues/4/edit",
        ] {
            assert!(issue_in(link).is_none());
        }
    }
}
