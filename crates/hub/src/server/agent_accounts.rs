use protocol::client::accounts::{AgentAccounts, Choice, ChoiceOutcome};
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{AccountId, AgentKind, Reserve};
use rrpc::{Context, Error, HandlerResult};

use super::lists::failure;
use super::rpc::Service;

impl AgentAccounts for Service {
    async fn set_default(&self, cx: Context, agent: AgentKind, choice: Choice) -> HandlerResult<ChoiceOutcome> {
        let result = self.hub.choose_default(self.access.clone(), cx.deadline(), agent, choice).await;
        outcome(&cx, result)
    }

    async fn set_reserve(&self, cx: Context, account: AccountId, percent: Option<u8>) -> HandlerResult<ChoiceOutcome> {
        self.access.authorize_registered().map_err(|e| failure(e.code))?;
        let reserve = match percent.map(Reserve::try_from).transpose() {
            Ok(value) => value,
            Err(e) => return cx.reply(ChoiceOutcome::Invalid(e.to_string())),
        };
        let result = self.hub.set_reserve(self.access.clone(), cx.deadline(), account, reserve).await;
        outcome(&cx, result)
    }
}

fn outcome(cx: &Context, result: Result<Option<()>, ApiError>) -> HandlerResult<ChoiceOutcome> {
    match result {
        Ok(Some(())) => cx.reply(ChoiceOutcome::Saved),
        Ok(None) => Err(Error::Timeout),
        Err(e) if e.code == ErrorCode::Conflict => cx.reply(ChoiceOutcome::Conflict(e.message)),
        Err(e) if e.code == ErrorCode::InvalidRequest => cx.reply(ChoiceOutcome::Invalid(e.message)),
        Err(e) if e.code == ErrorCode::NotFound => cx.reply(ChoiceOutcome::Missing(e.message)),
        Err(e) => Err(failure(e.code)),
    }
}
