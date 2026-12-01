//! What every agent and its subagents are told in their system prompts. The text isn't Markdown, since the checks pass
//! over a change that touches only Markdown. Rules in `docs/spec/` say what it tells, so a change here may change one.

use protocol::model::{AgentKind, GithubRepositoryName};

const FOR_EVERY_AGENT: &str = include_str!("instructions.txt");

const LINKS_DRAWN: &str = "rather than writing its number alone, and the app draws it as a chip that says what it is \
                           and where it stands, in place of the link's words.";

/// Worded to hold whether or not the agent has the tools, since a chat keeps its first system prompt until it's
/// compacted. Which pull requests they cover differs by MCP version, so it's left to the server's instructions.
const OF_THE_TOOLS: &str = include_str!("instructions_tools.txt");

/// Only for an agent that hears how a tool call it left in the background ended, since the tool server offers no wait
/// to one that doesn't, such as Codex.
const OF_WAITING: &str = include_str!("instructions_waits.txt");

pub(crate) fn instructions(kind: AgentKind, repository: Option<&GithubRepositoryName>) -> String {
    let mut told = format!("{FOR_EVERY_AGENT}\n{}\n\n{OF_THE_TOOLS}", links(repository));
    if can_wait(kind) {
        told = format!("{told}\n{OF_WAITING}");
    }
    told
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

fn can_wait(kind: AgentKind) -> bool {
    agents::descriptions()
        .into_iter()
        .find(|description| description.kind == kind)
        .is_some_and(|description| description.capabilities.background.tool_tasks.is_some())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context_dir::Folder;

    #[test]
    fn the_instructions_name_each_folder_the_worker_makes() {
        for folder in Folder::ALL {
            let named = format!("`{}/`", folder.path());
            let told = instructions(AgentKind::Codex, None);
            assert!(told.contains(&named), "{folder:?} isn't named as the worker makes it");
        }
    }

    #[test]
    fn every_agent_is_sent_to_the_tools_and_only_one_that_can_wait_with_them_is_told_to() {
        let (claude, codex) = (instructions(AgentKind::Claude, None), instructions(AgentKind::Codex, None));

        assert!(
            codex.starts_with(FOR_EVERY_AGENT) && codex.contains(".\n\nWhen Roundhouse serves you tools"),
            "{codex}"
        );
        assert!(!codex.contains("`gh run watch`") && !codex.contains("end your turn"), "never to wait: {codex}");
        assert!(claude.starts_with(&codex) && claude.contains(".\n\nWhen what you do next waits"), "{claude}");
        assert!(claude.ends_with("the agent that started it waits.\n"), "{claude}");
    }

    #[test]
    fn an_agent_is_told_its_workspaces_repository_on_github_to_link_to() {
        let told = instructions(AgentKind::Claude, Some(&GithubRepositoryName::named("cli/cli")));

        assert!(told.contains("This workspace's repository is `cli/cli` on GitHub."), "{told}");
        assert!(told.contains("`[#1021](https://github.com/cli/cli/pull/1021)`"), "{told}");
        assert!(!told.contains("owner/name"), "nothing's left to guess: {told}");
        assert!(told.contains("link's words. Link to one in another repository"), "{told}");
    }

    #[test]
    fn an_agent_whose_repository_isnt_on_github_is_told_where_an_owner_and_name_come_from() {
        let told = instructions(AgentKind::Claude, None);

        assert!(!told.contains("This workspace's repository is"), "{told}");
        assert!(told.contains("`[#1021](https://github.com/owner/name/pull/1021)`"), "{told}");
        assert!(
            told.contains("such as `git remote -v` shows for this one, rather than from anyone's login."),
            "{told}"
        );
    }

    #[test]
    fn only_a_kind_that_hears_how_a_call_left_in_the_background_ended_can_wait() {
        assert!(can_wait(AgentKind::Claude), "Claude's CLI runs a wait as an MCP task");
        assert!(!can_wait(AgentKind::Codex), "Codex's speaks a version of MCP without tasks");
        assert!(!can_wait(AgentKind::Antigravity), "Antigravity's CLI does not negotiate MCP tasks");
    }
}
