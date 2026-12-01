use client_core::OlderSide;
use client_ui::needs_updating;
use gpui_kit::{AnyElement, Context, IntoElement as _};

use super::view::{switch_to_local, try_again};
use super::{AppView, ConnectionFailure, pairing};
use crate::names::MACHINE;
use crate::updates::{self, OwnUpdate};

struct Failed {
    heading: String,
    says: String,
    then: Then,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Then {
    TryAgain,
    PairAgain,
    RestartToUpdate,
    /// `checking` says it's under way.
    CheckForUpdates {
        checking: bool,
    },
}

impl AppView {
    pub(super) fn remote_failed(&self, failure: &ConnectionFailure, cx: &mut Context<Self>) -> AnyElement {
        let hub_name = self.hub.remote.as_ref().map_or("the hub", |hub| hub.hub_name.as_str());
        let own = updates::own_update(cx);
        let Failed { heading, says, then } = words(hub_name, self.hub.build_version, failure, &own);
        look::empty(look::EmptyKind::Failed, heading)
            .says(says)
            .answer(switch_to_local("failed-switch-local"))
            .answer(Self::main_button(then, cx))
            .into_any_element()
    }

    fn main_button(then: Then, cx: &mut Context<Self>) -> look::Button {
        let button =
            |id: &'static str, words| look::button(id, look::ButtonKind::Main, look::ControlSize::Large, words);
        match then {
            Then::TryAgain => try_again(cx),
            Then::PairAgain => {
                button("pair-hub-again", "Pair again…").on_click(move |_, window, cx| pairing::open(window, cx))
            }
            Then::RestartToUpdate => button("failed-restart-to-update", "Restart to update")
                .on_click(cx.listener(|t, _, _, cx| t.restart_to_update(cx))),
            Then::CheckForUpdates { checking } => button("failed-check-for-updates", "Check for updates")
                .waiting(checking)
                .on_click(|_, _, cx| updates::check_now(cx)),
        }
    }
}

#[cfg(any(test, feature = "testing"))]
impl AppView {
    /// As if the app had tried to connect to it, which takes another machine's hub for real.
    pub fn show_failed(&mut self, hub: super::PairedHub, failure: ConnectionFailure, cx: &mut Context<Self>) {
        // The link is still this machine's hub's, so what it says next would show in its place.
        self.following = None;
        self.hub.remote = Some(hub);
        self.set_linking(super::Linking::Failed(failure), cx);
        cx.notify();
    }
}

fn words(hub_name: &str, app: &str, failure: &ConnectionFailure, own: &OwnUpdate<'_>) -> Failed {
    match failure {
        ConnectionFailure::Unreachable { hosts } => {
            let at = if hosts.is_empty() { String::new() } else { format!(" at {}", hosts.join(" or ")) };
            Failed {
                heading: format!("Can’t reach {hub_name}"),
                says: format!(
                    "Couldn’t connect{at}. Retrying automatically — check that {hub_name} is awake and that both \
                     machines have the internet."
                ),
                then: Then::TryAgain,
            }
        }
        ConnectionFailure::Revoked => Failed {
            heading: format!("Access to {hub_name} was revoked"),
            says: format!(
                "{hub_name} doesn’t list this computer, or no longer does. Create a new pairing link there to \
                 reconnect."
            ),
            then: Then::PairAgain,
        },
        ConnectionFailure::KeyChanged { host } => Failed {
            heading: format!("{hub_name} presented a different key"),
            says: format!(
                "{host} no longer matches its saved key. Check that you’re reaching {hub_name} before pairing again."
            ),
            then: Then::PairAgain,
        },
        ConnectionFailure::NoKey(detail) => Failed {
            heading: "Can’t use this computer’s key".to_string(),
            says: format!(
                "{detail}. A paired hub knows this computer by a key the system keeps for the app, so it can’t reach \
                 {hub_name} until that’s fixed."
            ),
            then: Then::TryAgain,
        },
        ConnectionFailure::RemoteProtocolBreak(older) => across_a_break(hub_name, app, older, own),
        ConnectionFailure::RemoteOther(detail) | ConnectionFailure::Local(detail) => {
            Failed { heading: format!("Couldn’t connect to {hub_name}"), says: detail.clone(), then: Then::TryAgain }
        }
    }
}

fn across_a_break(hub_name: &str, app: &str, older: &OlderSide, own: &OwnUpdate<'_>) -> Failed {
    let said = needs_updating(hub_name, MACHINE, Some(app), older);
    let (more, then) = match (older, own) {
        (OlderSide::Hub { .. }, _) => (None, Then::TryAgain),
        (OlderSide::Client { .. }, OwnUpdate::Ready(next)) => {
            (Some(format!("Roundhouse {next} is downloaded.")), Then::RestartToUpdate)
        }
        (OlderSide::Client { .. }, OwnUpdate::Checking) => (None, Then::CheckForUpdates { checking: true }),
        (OlderSide::Client { .. }, OwnUpdate::NothingNewer) => {
            (Some(format!("No newer release was found for this {MACHINE}.")), Then::CheckForUpdates { checking: false })
        }
        (OlderSide::Client { .. }, OwnUpdate::NotFound) => (None, Then::CheckForUpdates { checking: false }),
        (OlderSide::Client { .. }, OwnUpdate::Never) => {
            (Some(format!("Update Roundhouse on this {MACHINE} to reconnect.")), Then::TryAgain)
        }
    };
    let says = match more {
        Some(more) => format!("{} {more}", said.says),
        None => said.says,
    };
    Failed { heading: said.heading, says, then }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_app_offers_its_own_update_only_while_it_is_the_older_side() {
        let app = OlderSide::Client { hub_version: "0.1.9".to_string() };
        let hub = OlderSide::Hub { version: Some("0.1.1".to_string()) };
        let cases = [
            (&app, OwnUpdate::Ready("0.1.9"), Then::RestartToUpdate),
            (&app, OwnUpdate::Checking, Then::CheckForUpdates { checking: true }),
            (&app, OwnUpdate::NothingNewer, Then::CheckForUpdates { checking: false }),
            (&app, OwnUpdate::NotFound, Then::CheckForUpdates { checking: false }),
            (&app, OwnUpdate::Never, Then::TryAgain),
            (&hub, OwnUpdate::Ready("0.1.9"), Then::TryAgain),
        ];

        for (older, own, then) in cases {
            let failure = ConnectionFailure::RemoteProtocolBreak(older.clone());
            assert_eq!(words("Studio", "0.1.5", &failure, &own).then, then, "{older:?} with {own:?}");
        }
    }
}
