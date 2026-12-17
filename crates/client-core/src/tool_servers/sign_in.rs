use protocol::model::{ToolServerAuth, ToolServerId, ToolSignInId, ToolSignInStatus};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignIn {
    pub to: ToolServerId,
    pub stands: SignInStands,
}

/// There's none once it has signed in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SignInStands {
    UnderWay { id: ToolSignInId, can_reopen: bool },
    CameToNothing(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignInFor {
    /// Signing in is needed for any agent to use it at all, since its sign-in is gone.
    Use,
    /// Signing in again is wanted for a call it refused. It works for the rest.
    MoreAccess,
}

impl SignInFor {
    pub(super) fn of(auth: &ToolServerAuth) -> Option<Self> {
        match auth {
            ToolServerAuth::SignIn { status } => match status {
                ToolSignInStatus::NeedsSignIn => Some(SignInFor::Use),
                ToolSignInStatus::NeedsMoreAccess => Some(SignInFor::MoreAccess),
                ToolSignInStatus::Works | ToolSignInStatus::CantRenew | ToolSignInStatus::Unknown => None,
            },
            ToolServerAuth::Key { .. } | ToolServerAuth::Neither | ToolServerAuth::Unknown => None,
        }
    }
}

impl SignIn {
    pub(super) fn stands_of(&self, server: &ToolServerId) -> Option<&SignInStands> {
        (self.to == *server).then_some(&self.stands)
    }
}
