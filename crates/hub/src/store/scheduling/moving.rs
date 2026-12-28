use protocol::model::{AccountId, AgentKind, RunId};

use super::super::run_logins::needs_an_account;
use super::super::sessions::move_session;
use super::super::{Store, StoreError};
use super::Schedule;

/// Why a chat can't move to another account yet. Nothing has changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum InTheWay {
    /// The account was checked for another agent than the chat has now.
    AgentChanged,
    /// On another account, so it has to end first.
    Run(RunId),
    /// A prompt or something else asked of the chat, even before its worker disconnected, may be starting an agent on
    /// the old account.
    Launch,
}

impl Store {
    /// For a chat with nothing starting or running, so it can move to one as soon as it says so. `false` if it's on
    /// one by now.
    pub(crate) fn needs_an_account(&self, chat: &mut Schedule) -> Result<bool, StoreError> {
        chat.change(self, |tx, id, _, _| needs_an_account(tx, id))
    }

    /// Decided and saved by the chat's own task, so no launch or event comes between.
    pub(crate) fn move_chat(
        &self,
        chat: &mut Schedule,
        agent: AgentKind,
        account: &AccountId,
    ) -> Result<Result<(), InTheWay>, StoreError> {
        let id = chat.id.clone();
        let saved = chat.read(self)?;
        if saved.conversation.agent != agent {
            return Ok(Err(InTheWay::AgentChanged));
        }
        let run = saved.execution.as_ref().and_then(|execution| execution.run.as_ref()).map(|run| run.id);
        match run.filter(|run| saved.runs(*run).is_some()) {
            Some(run) if self.run_login(&id, run)?.as_ref() != Some(account) => return Ok(Err(InTheWay::Run(run))),
            None if saved.launch.is_some() || saved.handoff.is_some() => return Ok(Err(InTheWay::Launch)),
            Some(_) | None => {}
        }
        chat.change(self, |tx, id, _, _| {
            if let Some(account) = move_session(tx, id, account)? {
                tx.account_used(account);
            }
            Ok(Ok(()))
        })
    }
}
