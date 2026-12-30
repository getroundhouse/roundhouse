//! What every agent and its subagents are told in their system prompts. The file uses `.txt` since the checks skip
//! changes to Markdown files alone.

use protocol::model::GithubRepositoryName;

/// A chat can keep its first prompt until compaction even as tools change. Keep the guidance conditional and
/// leave which pull requests the tools cover to the server, since that varies by MCP version.
pub(crate) fn instructions(repository: Option<&GithubRepositoryName>) -> String {
    format!(include_str!("instructions.txt"), github_links = github_links(repository))
}

/// Without a repository name, an agent may guess the owner from whoever commented on an issue.
fn github_links(repository: Option<&GithubRepositoryName>) -> String {
    let (name, source) = match repository {
        Some(repository) => (
            repository.as_str(),
            format!(
                "This workspace's repository is `{repository}` on GitHub. For another repository, take the owner and \
                 name from its URL."
            ),
        ),
        None => (
            "owner/name",
            "Get the owner and name from the repository URL (`git remote -v` for this worktree). Never infer them \
             from a login."
                .to_owned(),
        ),
    };
    format!(
        "Link to each GitHub issue or pull request, even when you mention only the number, as in \
         `[#1021](https://github.com/{name}/pull/1021)`. {source}"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context_dir::Folder;

    #[test]
    fn the_instructions_name_each_folder_the_worker_makes() {
        for folder in [Folder::Context, Folder::Attachments] {
            let named = format!("`{}/`", folder.path());
            let told = instructions(None);
            assert!(told.contains(&named), "{folder:?} isn't named as the worker makes it");
        }
    }

    #[test]
    fn every_agent_is_sent_to_the_tools_and_told_to_follow_with_them() {
        let told = instructions(None);

        assert!(told.contains("Use the `roundhouse` tools when available"), "{told}");
        assert!(told.contains("Use GitHub's native stacked pull requests where appropriate"), "{told}");
        assert!(told.contains("set `follow` to `true`"), "{told}");
        assert!(told.contains("Stop following when you no longer need updates"), "{told}");
        assert!(told.contains("Start the follow and end your turn"), "{told}");
        assert!(told.contains("Leave the follow to the main agent"), "{told}");
    }

    #[test]
    fn agents_name_the_starting_branch_and_leave_pushed_branches_alone_unless_asked() {
        let told = instructions(None);

        assert!(told.contains("`<workspace>/start`"), "{told}");
        assert!(told.contains("before your first commit or push"), "{told}");
        assert!(told.contains("Once a branch has been pushed, rename it only if the person explicitly asks"), "{told}");
    }

    #[test]
    fn delegated_work_can_start_with_a_title_without_being_renamed() {
        let told = instructions(None);
        assert!(told.contains("use `initial_title`"), "{told}");
        assert!(told.contains("Rename an existing chat or workspace only when the person asks"), "{told}");
    }

    #[test]
    fn delegated_work_uses_the_persons_model_preferences_unless_directed() {
        let told = instructions(None);

        assert!(told.contains("unless the person or project gives guidance"), "{told}");
        assert!(told.contains("Pass a requested level directly"), "{told}");
        assert!(told.contains("the person's model scale"), "{told}");
        assert!(told.contains("check the destination's model catalog"), "{told}");
        assert!(told.contains("tell the person before substituting another"), "{told}");
    }

    #[test]
    fn agents_are_told_which_decisions_to_leave_to_the_person() {
        let told = instructions(None);

        assert!(told.contains("Bring decisions outside the task to the person"), "{told}");
        assert!(told.contains("only if the person explicitly agreed to lose that work"), "{told}");
    }

    #[test]
    fn agents_are_told_when_to_use_a_question_tool_a_proposal_or_chat() {
        let told = instructions(None);
        let (_, section) = told.split_once("**Asking for input**\n\n").unwrap();
        let (input, _) = section.split_once("\n\n**").unwrap();

        assert!(input.contains("**Use your question tool** for clarifications"), "{input}");
        assert!(input.contains("If you're a subagent, bring these decisions to your parent agent"), "{input}");
        assert!(input.contains("**Use a Roundhouse proposal** if any option takes more than a sentence"), "{input}");
        assert!(input.contains("If the appropriate tool isn't available, ask in chat."), "{input}");
        assert!(input.contains("continue work that doesn't depend on the answer"), "{input}");
        assert!(input.contains("Replies arrive as prompts. Question replies include the full answers."), "{input}");
        assert!(
            input.contains("`get_proposal` to read the full reply for the revision named in the prompt"),
            "{input}"
        );
        assert!(input.contains("whether the person or another agent replied"), "{input}");
        assert!(input.contains("Unanswered questions remain undecided."), "{input}");
        assert!(input.contains("Withdraw pending proposals and question cards"), "{input}");
    }

    #[test]
    fn the_rules_for_link_text_and_the_github_example_appear_together() {
        let repository = GithubRepositoryName::named("cli/cli");
        for told in [instructions(Some(&repository)), instructions(None)] {
            let (_, section) = told.split_once("**Links in replies**\n\n").unwrap();
            let (rule, rest) = section.split_once("\n\n").unwrap();
            let (links, _) = rest.split_once("\n\n").unwrap();

            assert!(rule.contains("projects, workspaces, chats, proposals, GitHub issues and pull requests"), "{rule}");
            assert!(rule.contains("keep descriptive wording outside them"), "{rule}");
            assert!(links.contains("use the links Roundhouse's tools return"), "{links}");
            assert!(links.contains("even when you mention only the number"), "{links}");
            assert!(links.contains("[the file guide](docs/guide/files.md:113)"), "{links}");
            assert!(links.contains("[the function](src/model.rs:23-27)"), "{links}");
            assert_eq!(told.matches("[#1021](").count(), 1, "{told}");
        }
    }

    #[test]
    fn an_agent_is_told_its_workspaces_repository_on_github_to_link_to() {
        let told = instructions(Some(&GithubRepositoryName::named("cli/cli")));

        assert!(told.contains("This workspace's repository is `cli/cli` on GitHub."), "{told}");
        assert!(told.contains("`[#1021](https://github.com/cli/cli/pull/1021)`"), "{told}");
        assert!(!told.contains("owner/name"), "nothing's left to guess: {told}");
        assert!(told.contains("For another repository, take the owner and name from its URL."), "{told}");
    }

    #[test]
    fn an_agent_whose_repository_isnt_on_github_is_told_where_an_owner_and_name_come_from() {
        let told = instructions(None);

        assert!(!told.contains("This workspace's repository is"), "{told}");
        assert!(told.contains("`[#1021](https://github.com/owner/name/pull/1021)`"), "{told}");
        assert!(told.contains("repository URL") && told.contains("`git remote -v`"), "{told}");
        assert!(told.contains("Never infer them from a login."), "{told}");
    }
}
