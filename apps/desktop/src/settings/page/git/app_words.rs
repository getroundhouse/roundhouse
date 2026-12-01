use client_core::records::Snapshot;
use client_core::{ClientError, refusals};
use protocol::client::ErrorCode;
use protocol::model::{GithubAccountId, GithubAppSaid};

use super::added::listed;
use crate::manifest_flow::{NotAnOrganization, Under};

pub(super) const CHOICE_SAYS: &str = "Make a GitHub App under your account or an organization, then install it on \
                                      the repositories agents should reach. Only the hub holds its key.";

pub(super) const APP: &str = "App";

pub(super) const NOT_INSTALLED: &str = "Not installed";

pub(super) const ORGANIZATION_SAYS: &str =
    "As in its address on GitHub. Only its owners and app managers can make an app under it.";

pub(super) const NAME_SAYS: &str = "No other app on GitHub can have it. GitHub names its bot after it.";

pub(super) const CHOOSE: &str = "Choose where to make it, and its name";
pub(super) const MAKE: &str = "Make it on GitHub";
pub(super) const INSTALL: &str = "Install it on the repositories agents should reach";

pub(super) const OPENING: &str = "Opening GitHub…";

pub(super) const MAKING: &str = "Taking its key from GitHub…";

pub(super) const INSTALL_SAYS: &str = "Choose the repositories on GitHub. Roundhouse looks for it as you come back \
                                       here, and the hub looks every minute.";

pub(super) fn gone() -> String {
    refusals::gone("app")
}

pub(super) const LOOKING: &str = "Looking for it on GitHub…";

pub(super) fn title(installed: bool) -> &'static str {
    if installed { "Made an app of your own" } else { "Make an app of your own" }
}

pub(super) fn lead(bot: Option<&str>) -> String {
    match bot {
        Some(bot) => format!("Agents act as its bot, {bot}, rather than as you. Only the hub holds its key."),
        None => "Agents act as its bot, rather than as you. Only the hub holds its key.".to_string(),
    }
}

pub(super) fn lead_installed(bot: &str, on: &str, default: bool) -> String {
    if default {
        format!(
            "{bot} is installed on {on}. It's the default, so agents push as it wherever Roundhouse sets up GitHub."
        )
    } else {
        format!("{bot} is installed on {on}. Make it the default from its menu for agents to push as it.")
    }
}

pub(super) fn chosen(under: &Under, name: &str) -> String {
    match under {
        Under::Account => format!("Under your account, as {name}"),
        Under::Organization(organization) => format!("Under {}, as {name}", organization.as_str()),
    }
}

pub(super) fn made(name: &str, said: Option<&GithubAppSaid>) -> [String; 2] {
    match said {
        Some(said) => [format!("Under {}, as {name}", said.owner.name), format!("Made {} on GitHub", said.slug)],
        None => [format!("As {name}"), "Made on GitHub".to_string()],
    }
}

pub(super) fn installed_on(on: &str) -> String {
    format!("Installed on {on}")
}

pub(super) fn on_github(until: Option<&str>) -> [String; 2] {
    let says = "Make it on the page your browser opened, where you can change its name if another app has it. \
                GitHub sends you back here once it's made.";
    let waiting = match until {
        Some(until) => format!("Waiting for GitHub to send you back, until {until}."),
        None => "Waiting for GitHub to send you back.".to_string(),
    };
    [says.to_string(), waiting]
}

pub(super) fn stopped_waiting(minutes: u64) -> String {
    format!("Roundhouse stopped waiting for GitHub after {minutes} minutes. Open GitHub again to make it.")
}

pub(super) fn not_an_organization(not: &NotAnOrganization) -> String {
    if not.0.is_empty() {
        return "Type the organization's name.".to_string();
    }
    format!("{} isn't an organization's name. GitHub's have only letters, numbers and single hyphens.", not.0)
}

pub(super) fn couldnt_listen(e: &std::io::Error) -> String {
    format!("Couldn't listen for GitHub on this {}: {e}", crate::names::MACHINE)
}

pub(super) fn not_written(e: &ClientError) -> String {
    match e {
        ClientError::Api(api) if api.code == ErrorCode::InvalidRequest => {
            format!("Choose another name: {}.", api.message)
        }
        e => refusals::couldnt("open GitHub", e),
    }
}

/// The `bool` says whether giving it the same code again might work.
pub(super) fn not_made(e: &ClientError) -> (String, bool) {
    match e {
        ClientError::Api(api) if api.code == ErrorCode::InvalidRequest => (
            "GitHub no longer takes the code it sent you back with, so the hub has no key for the app it made. Delete \
             the app on GitHub, in your Developer settings, or choose another name, and start again."
                .to_string(),
            false,
        ),
        e => (
            format!(
                "The hub couldn't take the app's key from GitHub: {}. GitHub takes its code for an hour, so try again.",
                refusals::reason(e)
            ),
            true,
        ),
    }
}

pub(super) fn couldnt(what: &str, e: &ClientError) -> String {
    if e.is_not_found() {
        return gone();
    }
    refusals::couldnt(what, e)
}

pub(super) fn not_looked(e: &ClientError) -> String {
    couldnt("look for it on GitHub", e)
}

pub(super) fn remove_asks(name: &str) -> String {
    format!("Remove {name}?")
}

pub(super) fn remove_says(default: bool) -> &'static str {
    if default {
        "The hub forgets its key and its installation's login, so agents can't act as its bot. Nothing is deleted on \
         GitHub: delete the app there to be rid of it. Its installation stays the default, so agents on the providers \
         Roundhouse sets up can't push until you make another account the default."
    } else {
        "The hub forgets its key and its installation's login, so agents can't act as its bot. Nothing is deleted on \
         GitHub: delete the app there to be rid of it."
    }
}

pub(super) fn disconnect_says(default: bool) -> &'static str {
    if default {
        "The hub forgets its token, and makes no more until you connect it again. The app stays installed on GitHub. \
         It stays the default, so agents on the providers Roundhouse sets up can't push until you connect it again or \
         make another account the default."
    } else {
        "The hub forgets its token, and makes no more until you connect it again. The app stays installed on GitHub."
    }
}

pub(super) fn default_name(records: &Snapshot, default: Option<&GithubAccountId>) -> String {
    let added = listed(records.github_accounts(), default).into_iter().find(|account| account.installation.is_none());
    let name = added.and_then(|account| records.github_username(account).known());
    name.map_or_else(String::new, |name| format!("{name}-roundhouse"))
}
