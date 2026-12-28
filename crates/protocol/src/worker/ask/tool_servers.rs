use super::super::TokenNumber;
use crate::model::{ToolScopes, ToolServerId};

/// Asked once the server answered a call with `refused` with a 401. The hub renews only the token it has, so every
/// worker asking about one token has the same answer from one renewal: another token, the same one when there's none
/// to be had for now, or needing the person to sign in.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenewToolServer {
    #[n(1)]
    pub server: ToolServerId,
    #[n(2)]
    pub refused: TokenNumber,
}

/// Says the server answered a call with `refused` with a 403, for want of `wants`. The hub keeps them beside the
/// sign-in, for signing in again to ask for. The token is still good for the rest, so only the refused call fails.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AskForToolAccess {
    #[n(1)]
    pub server: ToolServerId,
    #[n(2)]
    pub refused: TokenNumber,
    /// The server's own text, which the hub checks the number and the length of.
    #[n(3)]
    pub wants: ToolScopes,
}

#[rrpc::message(open)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolAccess {
    /// The server's record says it needs more access, and signing in to it again asks for it.
    #[n(1)]
    SignInAgain,
    /// Nothing is kept, since signing in again would change nothing.
    #[n(2)]
    NotAskedFor,
    /// Nothing is kept, since the hub has another token than the one that was refused, which may be allowed more.
    #[n(3)]
    OtherToken,
    #[n(4)]
    Unknown,
}
