use protocol::model::{GithubLoginKind, InstalledApp, RepositoryUnseen};

use crate::github_app_pages::{install_page, installed_on_owner};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Warning {
    pub(crate) wrong: String,
    /// Why, and what to do.
    pub(crate) then: String,
    /// When a push warning shares the card with a pull request warning.
    pub(crate) read: Option<String>,
    pub(crate) answers: Vec<Answer>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Answer {
    /// Labelled `label`.
    OnGithub { label: &'static str, page: String },
    /// Opens Git in Settings.
    OpenGit,
}

impl Warning {
    /// `approve_at` names the page where a sign-in's organization approves Roundhouse.
    pub(crate) fn unseen(unseen: &RepositoryUnseen) -> Self {
        let RepositoryUnseen { repository, username, said, .. } = unseen;
        let wrong = format!("Roundhouse can't see {repository} on GitHub as {username}.");
        let (to_do, answer) = advice(unseen);
        let then = format!(
            "So it can't show this workspace's pull request or its checks. GitHub says: {} {to_do}",
            sentence(said)
        );
        Self { wrong, then, read: None, answers: answer.into_iter().chain([Answer::OpenGit]).collect() }
    }

    pub(crate) fn blocked(
        wrong: String,
        then: String,
        install_at: Option<String>,
        unseen: Option<&RepositoryUnseen>,
    ) -> Self {
        let mut answers = Vec::new();
        if let Some(page) = &install_at {
            answers.push(Answer::OnGithub { label: "Install on GitHub", page: page.clone() });
        }
        let read = unseen.map(|unseen| {
            let RepositoryUnseen { repository, username, .. } = unseen;
            let (to_do, action) = advice(unseen);
            if let Some(Answer::OnGithub { label, page }) = action
                && Some(&page) != install_at.as_ref()
            {
                answers.push(Answer::OnGithub { label, page });
            }
            let to_do = if unseen.login == GithubLoginKind::SignIn && unseen.installation.is_none() {
                format!("If {} restricts access, approve Roundhouse for the organization.", unseen.owner())
            } else {
                to_do
            };
            format!("GitHub can’t find {repository} for {username}. {to_do}")
        });
        answers.push(Answer::OpenGit);
        Self { wrong, then, read, answers }
    }
}

fn advice(unseen: &RepositoryUnseen) -> (String, Option<Answer>) {
    let RepositoryUnseen { repository, username, login, installation, approve_at, .. } = unseen;
    let owner = unseen.owner();
    let ask = format!("ask {owner} to give {username} access");
    let connect = "connect an account that can see it";
    match (login, installation) {
        (_, Some(InstalledApp { slug, on })) if installed_on_owner(repository, on) => {
            let to_do = format!("Install the app on {owner} with access to {repository}, or {connect}.");
            (to_do, Some(Answer::OnGithub { label: "Install on GitHub", page: install_page(Some(slug)) }))
        }
        (_, Some(InstalledApp { on, .. })) => {
            let to_do = format!(
                "Its app is installed only on {on}, so it can't see {owner}'s private repositories. {}.",
                capitalized(connect)
            );
            (to_do, None)
        }
        (GithubLoginKind::SignIn, None) => {
            let to_do = format!(
                "If {owner} limits which apps can reach it, approve Roundhouse for {owner}. Otherwise, {ask}, or \
                     {connect}."
            );
            (to_do, approve_at.clone().map(|page| Answer::OnGithub { label: "Approve on GitHub", page }))
        }
        (GithubLoginKind::Token, None) => (format!("Give the token access to it, {ask}, or {connect}."), None),
        (GithubLoginKind::Gh, None) => (format!("Log gh in as someone who can see it, {ask}, or {connect}."), None),
        (GithubLoginKind::App | GithubLoginKind::Unknown, None) => {
            (format!("{}, or {connect}.", capitalized(&ask)), None)
        }
    }
}

/// `words` ending as a sentence does, so what follows them starts a new one.
pub(crate) fn sentence(words: &str) -> String {
    let words = words.trim();
    if words.ends_with(['.', '!', '?', '…']) { words.to_string() } else { format!("{words}.") }
}

/// What another system said, as a separate sentence, however it began and ended.
pub(crate) fn separate_sentence(said: &str) -> String {
    capitalized(&sentence(said))
}

fn capitalized(words: &str) -> String {
    let mut letters = words.chars();
    letters.next().map_or_default(|first| first.to_uppercase().chain(letters).collect())
}
