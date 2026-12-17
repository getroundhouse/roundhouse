use gpui_kit::assets::IconName as Lucide;
use gpui_kit::{AnyElement, Context, IntoElement as _, ParentElement as _};
use look::Region;
use protocol::model::{GithubRepositoryName, GithubUsername, InstalledApp, Reach};

use super::{PaneEvent, WorkspacePane};
use crate::github_app_pages::{install_page, installed_on_owner};
use crate::warnings::sentence;

pub const OPEN_GIT: &str = "push-line-git";

pub const INSTALL_APP: &str = "push-line-install";

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Said {
    pub(super) wrong: String,
    /// GitHub's words, if it gave any, and what to do.
    pub(super) then: String,
    /// When what to do is done there.
    pub(super) install_at: Option<String>,
}

type ToDo = (String, Option<String>);

/// Nothing while a push would be taken, or the hub couldn't tell, since a push that fails then says why itself, or the
/// reach is `Unknown`, a newer hub's. A workspace on a provider that leaves GitHub to its machines has no reach to
/// say, as client-core's copy of the workspace gives it. *Unconfirmed.*
pub(super) fn said(reach: &Reach) -> Option<Said> {
    let (repository, username, (then, install_at)) = match reach {
        Reach::Refused { repository, username, reason, installation } => {
            (repository, username, refused(repository, username, reason, installation.as_ref()))
        }
        Reach::NotFound { repository, username, installation } => {
            (repository, username, not_found(repository, username, installation.as_ref()))
        }
        Reach::TokenRefused { repository, username, installation } => {
            (repository, username, token_refused(installation.as_ref()))
        }
        // As git says it as it refuses the push.
        Reach::Blocked { repository, reason } => {
            let wrong = format!("The project’s GitHub account can't push to {repository}.");
            return Some(Said { wrong, then: sentence(reason), install_at: None });
        }
        Reach::Pushes { .. } | Reach::CouldntTell { .. } | Reach::NotOnGithub | Reach::Unknown => return None,
    };
    let wrong = format!("Agents can't push to {repository} as {username}, the project’s GitHub account.");
    Some(Said { wrong, then, install_at })
}

/// A GitHub App's `installation` can be given access only on the owner it's installed on, since its bot reaches
/// only that owner's repositories.
fn refused(
    repository: &GithubRepositoryName,
    username: &GithubUsername,
    reason: &str,
    installation: Option<&InstalledApp>,
) -> ToDo {
    let github_says = format!("GitHub says: {}", sentence(reason));
    let owner = repository.owner();
    let Some(InstalledApp { slug, on }) = installation else {
        let then = format!(
            "{github_says} Choose another account for this project or connect an account that can push there, or ask {owner} to give \
             {username} access or to approve Roundhouse."
        );
        return (then, None);
    };
    if !installed_on_owner(repository, on) {
        let then = format!(
            "{github_says} Its app is installed only on {on}, so it can't push to {owner}'s repositories. Choose \
             another account for this project or connect an account that can push there."
        );
        return (then, None);
    }
    let then = format!(
        "{github_says} Install the app on {owner} with access to {repository}, choose another account for this project, or connect an \
         account that can push there."
    );
    (then, Some(install_page(Some(slug))))
}

fn not_found(
    repository: &GithubRepositoryName,
    username: &GithubUsername,
    installation: Option<&InstalledApp>,
) -> ToDo {
    let none = format!("GitHub has no such repository that {username} can see.");
    let owner = repository.owner();
    let Some(InstalledApp { slug, on }) = installation else {
        let then = format!(
            "{none} Check that it's where origin pushes, choose another account for this project or connect an account that can see \
             it, or ask {owner} to give {username} access."
        );
        return (then, None);
    };
    if !installed_on_owner(repository, on) {
        let then = format!(
            "{none} Its app is installed only on {on}, so it can't see {owner}'s private repositories. Check that \
             it's where origin pushes, choose another account for this project, or connect an account that can see it."
        );
        return (then, None);
    }
    let then = format!(
        "{none} Check that it's where origin pushes, install the app on {owner} with access to it, choose another \
         account for this project, or connect an account that can see it."
    );
    (then, Some(install_page(Some(slug))))
}

fn token_refused(installation: Option<&InstalledApp>) -> ToDo {
    let Some(InstalledApp { slug, on }) = installation else {
        let then = "GitHub doesn't take its token, as when it has been revoked there. Connect it again or sign in with \
                    GitHub again, or choose another account for this project.";
        return (then.to_string(), None);
    };
    let then = format!(
        "GitHub doesn't take its token, as when the app has been uninstalled from {on}. Install it there again and \
         connect it again, or choose another account for this project."
    );
    (then, Some(install_page(Some(slug))))
}

impl WorkspacePane {
    pub(super) fn push_line(
        &self,
        providers: &protocol::client::providers::Configurations,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let Said { wrong, then, install_at } = said(self.shown.github_reach(providers)?)?;
        // One paragraph, so what to do wraps on from what's wrong.
        let words = format!("{wrong} {then}");
        let size = look::ControlSize::Small;
        let install = install_at.map(|page| {
            look::button(INSTALL_APP, look::ButtonKind::Borderless, size, "Install on GitHub")
                .icon(Lucide::ExternalLink)
                .on_click(move |_, _, cx| cx.open_url(&page))
        });
        let open_git = look::button(OPEN_GIT, look::ButtonKind::Borderless, size, "Open Settings")
            .on_click(cx.listener(|_, _, _, cx| cx.emit(PaneEvent::OpenGit)));
        let banner = look::banner(look::BannerKind::Warning).region(Region::PushLine).child(words);
        Some(install.into_iter().chain([open_git]).fold(banner, look::Banner::answer).into_any_element())
    }
}
