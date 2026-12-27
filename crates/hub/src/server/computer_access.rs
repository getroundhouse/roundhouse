use protocol::computer::{Answer, ComputerAccess, GrantId, Offer, Permissions, Refusal};
use protocol::model::{ApprovalId, SessionId};
use rrpc::{Context, Feed, HandlerResult, Result};

use super::lists::{List, failure};
use super::rpc::Service;
use crate::hub::{Edit, Hub};
use crate::store::Scan;

impl ComputerAccess for Service {
    async fn advertise(&self, cx: Context, offer: Option<Offer>) -> HandlerResult<std::result::Result<(), Refusal>> {
        self.access.registered()?;
        // The device is the one this connection proved, whatever the offer says.
        let Some(link) = &self.link else { return cx.reply(Err(Refusal::NotConnected)) };
        cx.reply(self.hub.offer_computer(link, offer).await)
    }

    async fn decide(
        &self,
        cx: Context,
        chat: SessionId,
        id: ApprovalId,
        answer: Answer,
    ) -> HandlerResult<std::result::Result<(), Refusal>> {
        let edit = Edit::new(&self.hub, &self.access, cx.deadline())?;
        cx.reply(edit.answer_computer_request(&chat, &id, answer).await?)
    }

    async fn revoke(&self, cx: Context, grant: GrantId) -> HandlerResult<std::result::Result<(), Refusal>> {
        self.hub.revoke_grant(&self.access, grant, cx.deadline()).await.map_err(|error| failure(error.code))??;
        cx.reply(Ok(()))
    }

    async fn permissions(&self, cx: Context) -> Result<Feed<Permissions, Permissions>> {
        self.list(cx, self.hub.grant_changes()).await
    }
}

impl List for Permissions {
    type Change = Self;

    async fn read(hub: &Hub, scan: Scan) -> Result<(Self, Option<i64>)> {
        hub.computer_permissions(scan).await.map(|list| (list, None)).map_err(|error| failure(error.code))
    }

    fn through(&self) -> u64 {
        self.through
    }

    fn changes(&self, next: &Self) -> Option<Self> {
        (self.grants != next.grants).then(|| next.clone())
    }
}
