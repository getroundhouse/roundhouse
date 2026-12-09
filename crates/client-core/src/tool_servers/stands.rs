use protocol::capability::setup::{ConnectsAgain, ServerState, ToolServerState};
use protocol::model::{ToolServer, ToolServerId};

use super::{SignIn, SignInFor, SignInStands};
use crate::calls::count;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stands {
    /// Nobody has said, as of every server of an agent that says nothing of its servers.
    NotSaid,
    Tools(u32),
    /// With how many tools not known.
    Connected,
    Starting,
    /// One of the hub's servers, which the person signs in to from a client, with how this client's sign-in to it
    /// stands.
    NeedsSignIn {
        server: ToolServerId,
        wanted: SignInFor,
        sign_in: Option<SignInStands>,
    },
    /// One set up in the CLI, which no client can sign in to.
    SignInFromItsCli,
    /// With why, on one line, where the agent says.
    CantBeReached {
        why: Option<String>,
    },
    /// By the CLI's settings.
    TurnedOff,
    /// One of the hub's the agent is to connect to again once its turn ends, since the person has signed in to it or
    /// edited it. `connected` is whether it's connected to it as it was.
    WhenItsTurnEnds {
        connected: bool,
    },
    /// One of the hub's that the agent doesn't have yet, which the hub gives it once it can without stopping anything,
    /// or which it has once it's restarted.
    NotConnected,
    /// One the agent has that the hub no longer does, or that the chat's project no longer does.
    Removed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Plain,
    /// What's coming, without anyone doing anything.
    Coming,
    /// Something's in the way.
    Problem,
}

impl Stands {
    pub(super) fn of_the_clis(said: &ToolServerState) -> Self {
        match said.state {
            ServerState::NeedsSignIn => Stands::SignInFromItsCli,
            ServerState::Starting
            | ServerState::Connected
            | ServerState::Failed
            | ServerState::Disabled
            | ServerState::Unknown => Self::said(said),
        }
    }

    /// `said` is `None` where the agent wasn't launched with it, and `agents_said` is whether it has said which it has.
    pub(super) fn of_the_hubs(
        server: &ToolServer,
        said: Option<&ToolServerState>,
        agents_said: bool,
        sign_in: Option<&SignIn>,
    ) -> Self {
        // As the hub knows of its sign-ins, whatever the agent makes of what its worker answered. The same goes for
        // one that works and wants more access, since what there is to do comes before how many tools it has.
        if let Some(wanted) = SignInFor::of(&server.auth) {
            let sign_in = sign_in.and_then(|sign_in| sign_in.stands_of(&server.id)).cloned();
            return Stands::NeedsSignIn { server: server.id.clone(), wanted, sign_in };
        }
        let Some(said) = said else {
            return if agents_said { Stands::NotConnected } else { Stands::NotSaid };
        };
        // As the hub decides it, which it does from more than its record and what the agent says. A newer hub's word
        // this build doesn't know leaves what the agent says.
        match said.connects_again {
            Some(ConnectsAgain::WhenItsTurnEnds) => {
                Stands::WhenItsTurnEnds { connected: said.state == ServerState::Connected }
            }
            Some(ConnectsAgain::Unknown) | None => Self::said(said),
        }
    }

    fn said(said: &ToolServerState) -> Self {
        match said.state {
            ServerState::Connected => said.tools.map_or(Stands::Connected, Stands::Tools),
            ServerState::Starting => Stands::Starting,
            ServerState::Failed => Stands::CantBeReached { why: said.error.clone() },
            // One of the hub's that isn't a sign-in's, which the agent can't use whatever it makes of why.
            ServerState::NeedsSignIn => Stands::CantBeReached { why: None },
            ServerState::Disabled => Stands::TurnedOff,
            ServerState::Unknown => Stands::NotSaid,
        }
    }

    pub fn words(&self) -> Option<String> {
        let words = match self {
            Stands::NotSaid => return None,
            Stands::Tools(tools) => return Some(count(usize::try_from(*tools).unwrap_or(usize::MAX), "tool", "tools")),
            Stands::Connected => "Connected",
            Stands::Starting => "Starting",
            Stands::NeedsSignIn { sign_in: Some(SignInStands::UnderWay), .. } => "Signing in",
            Stands::NeedsSignIn { wanted, sign_in: None | Some(SignInStands::CameToNothing(_)), .. } => match wanted {
                SignInFor::Use => "Needs you to sign in",
                SignInFor::MoreAccess => "Needs you to sign in again",
            },
            Stands::SignInFromItsCli => "Sign in from its CLI",
            Stands::CantBeReached { .. } => "Can't be reached",
            Stands::TurnedOff => "Turned off",
            Stands::WhenItsTurnEnds { .. } => "When its turn ends",
            Stands::NotConnected => "Not connected",
            Stands::Removed => "Removed",
        };
        Some(words.to_string())
    }

    pub fn tone(&self) -> Tone {
        match self {
            Stands::NotSaid
            | Stands::Tools(_)
            | Stands::Connected
            | Stands::Starting
            | Stands::TurnedOff
            | Stands::Removed => Tone::Plain,
            Stands::WhenItsTurnEnds { .. }
            | Stands::NotConnected
            | Stands::NeedsSignIn { sign_in: Some(SignInStands::UnderWay), .. } => Tone::Coming,
            Stands::NeedsSignIn { sign_in: None | Some(SignInStands::CameToNothing(_)), .. }
            | Stands::SignInFromItsCli
            | Stands::CantBeReached { .. } => Tone::Problem,
        }
    }

    /// Said on the line under it, of one the agent doesn't have yet.
    pub fn when_it_connects(&self) -> Option<&'static str> {
        matches!(self, Stands::NotConnected).then_some("Connects once the agent is idle, or on reload")
    }

    /// One of the hub's that needs it, with no sign-in under way.
    pub fn to_sign_in_to(&self) -> Option<&ToolServerId> {
        match self {
            Stands::NeedsSignIn { server, sign_in: None | Some(SignInStands::CameToNothing(_)), .. } => Some(server),
            Stands::NeedsSignIn { sign_in: Some(SignInStands::UnderWay), .. }
            | Stands::NotSaid
            | Stands::Tools(_)
            | Stands::Connected
            | Stands::Starting
            | Stands::SignInFromItsCli
            | Stands::CantBeReached { .. }
            | Stands::TurnedOff
            | Stands::WhenItsTurnEnds { .. }
            | Stands::NotConnected
            | Stands::Removed => None,
        }
    }

    /// Whether or not they're signing in.
    pub fn sign_in_for(&self) -> Option<SignInFor> {
        match self {
            Stands::NeedsSignIn { wanted, .. } => Some(*wanted),
            Stands::NotSaid
            | Stands::Tools(_)
            | Stands::Connected
            | Stands::Starting
            | Stands::SignInFromItsCli
            | Stands::CantBeReached { .. }
            | Stands::TurnedOff
            | Stands::WhenItsTurnEnds { .. }
            | Stands::NotConnected
            | Stands::Removed => None,
        }
    }

    /// Says on one line why it can't be reached, where the agent says, why this client's sign-in to it came to nothing,
    /// or that it's signed in to again for more access.
    pub fn why(&self) -> Option<&str> {
        match self {
            Stands::CantBeReached { why } => why.as_deref(),
            Stands::NeedsSignIn { sign_in: Some(SignInStands::CameToNothing(why)), .. } => Some(why),
            Stands::NeedsSignIn { wanted: SignInFor::MoreAccess, sign_in: None, .. } => Some("Wants more access"),
            Stands::NeedsSignIn { wanted: SignInFor::Use, sign_in: None, .. }
            | Stands::NeedsSignIn { sign_in: Some(SignInStands::UnderWay), .. }
            | Stands::NotSaid
            | Stands::Tools(_)
            | Stands::Connected
            | Stands::Starting
            | Stands::SignInFromItsCli
            | Stands::TurnedOff
            | Stands::WhenItsTurnEnds { .. }
            | Stands::NotConnected
            | Stands::Removed => None,
        }
    }
}
