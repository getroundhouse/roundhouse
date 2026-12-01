use serde::{Deserialize, Serialize};

use super::super::{ProxiedServer, TokenNumber};
use super::{Answer, Ask, AskReply, WorkerAsk};
use crate::model::{ToolScopes, ToolServerId};

/// Asked once the server answered a call with `refused` with a 401. The hub renews only the token it has, so every
/// worker asking about one token has the same answer from one renewal: another token, the same one when there's none
/// to be had for now, or needing the person to sign in.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct RenewToolServer {
    pub server: ToolServerId,
    pub refused: TokenNumber,
}

impl Ask for RenewToolServer {
    type Answer = ProxiedServer;

    fn into_ask(self) -> WorkerAsk {
        WorkerAsk::RenewToolServer(self)
    }
}

impl Answer for ProxiedServer {
    fn read(reply: AskReply) -> Result<Self, AskReply> {
        let AskReply::ToolServer(answer) = reply else { return Err(reply) };
        Ok(answer)
    }
}

/// Says the server answered a call with `refused` with a 403, for want of `wants`. The hub keeps them beside the
/// sign-in, for signing in again to ask for. The token is still good for the rest, so only the refused call fails.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct AskForToolAccess {
    pub server: ToolServerId,
    pub refused: TokenNumber,
    /// The server's own text, which the hub checks the number and the length of.
    pub wants: ToolScopes,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ToolAccess {
    /// The server's record says it needs more access, and signing in to it again asks for it.
    SignInAgain,
    /// Nothing is kept, since signing in again would change nothing.
    NotAskedFor,
    /// Nothing is kept, since the hub has another token than the one that was refused, which may be allowed more.
    OtherToken,
    #[serde(other)]
    Unknown,
}

impl Ask for AskForToolAccess {
    type Answer = ToolAccess;

    fn into_ask(self) -> WorkerAsk {
        WorkerAsk::AskForToolAccess(self)
    }
}

impl Answer for ToolAccess {
    fn read(reply: AskReply) -> Result<Self, AskReply> {
        let AskReply::ToolAccess(answer) = reply else { return Err(reply) };
        Ok(answer)
    }
}
