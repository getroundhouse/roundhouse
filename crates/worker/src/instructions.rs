//! What every agent and its subagents are told in their system prompts. The text isn't Markdown, since the checks pass
//! over a change that touches only Markdown.

use protocol::model::GithubRepositoryName;

const FOR_EVERY_AGENT: &str = include_str!("instructions.txt");

const LINKS_DRAWN: &str = "rather than writing its number alone, and the app draws it as a chip that says what it is \
                           and where it stands, in place of the link's words.";

/// Worded to hold whether or not the agent has the tools, since a chat keeps its first system prompt until it's
/// compacted. Which pull requests they cover differs by MCP version, so it's left to the server's instructions.
const OF_THE_TOOLS: &str = include_str!("instructions_tools.txt");

pub(crate) fn instructions(repository: Option<&GithubRepositoryName>) -> String {
    format!("{FOR_EVERY_AGENT}\n{}\n\n{OF_THE_TOOLS}", links(repository))
}

/// Names the repository's real owner and name, which an agent left to work them out guesses, as from whoever commented
/// on an issue.
fn links(repository: Option<&GithubRepositoryName>) -> String {
    match repository {
        Some(repository) => format!(
            "This workspace's repository is `{repository}` on GitHub. To mention an issue or a pull request on GitHub, \
             link to it there, such as `[#1021](https://github.com/{repository}/pull/1021)` for one of this \
             repository's, {LINKS_DRAWN} Link to one in another repository by that repository's own owner and name."
        ),
        None => format!(
            "To mention an issue or a pull request on GitHub, link to it there, such as \
             `[#1021](https://github.com/owner/name/pull/1021)`, {LINKS_DRAWN} Take the owner and name from the \
             address of the repository it's in, such as `git remote -v` shows for this one, rather than from anyone's \
             login."
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context_dir::Folder;

    #[test]
    fn the_instructions_name_each_folder_the_worker_makes() {
        for folder in Folder::ALL {
            let named = format!("`{}/`", folder.path());
            let told = instructions(None);
            assert!(told.contains(&named), "{folder:?} isn't named as the worker makes it");
        }
    }

    #[test]
    fn every_agent_is_sent_to_the_tools_and_told_to_follow_with_them() {
        let told = instructions(None);

        assert!(told.starts_with(FOR_EVERY_AGENT) && told.contains(".\n\nWhen Roundhouse serves you tools"), "{told}");
        assert!(told.contains(".\n\nWhen what you do next waits on a pull request"), "{told}");
        assert!(told.ends_with("the agent that started it follows it.\n"), "{told}");
    }

    #[test]
    fn an_agent_is_told_its_workspaces_repository_on_github_to_link_to() {
        let told = instructions(Some(&GithubRepositoryName::named("cli/cli")));

        assert!(told.contains("This workspace's repository is `cli/cli` on GitHub."), "{told}");
        assert!(told.contains("`[#1021](https://github.com/cli/cli/pull/1021)`"), "{told}");
        assert!(!told.contains("owner/name"), "nothing's left to guess: {told}");
        assert!(told.contains("link's words. Link to one in another repository"), "{told}");
    }

    #[test]
    fn an_agent_whose_repository_isnt_on_github_is_told_where_an_owner_and_name_come_from() {
        let told = instructions(None);

        assert!(!told.contains("This workspace's repository is"), "{told}");
        assert!(told.contains("`[#1021](https://github.com/owner/name/pull/1021)`"), "{told}");
        assert!(
            told.contains("such as `git remote -v` shows for this one, rather than from anyone's login."),
            "{told}"
        );
    }
}
