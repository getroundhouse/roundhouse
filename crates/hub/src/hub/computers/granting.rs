//! What a person at any of the hub's clients does about computers: offers one, answers a request, and takes a
//! permission back.

use std::time::Instant;

use protocol::client::ApiError;
use protocol::computer::{Answer, GrantId, Offer, Permissions, Refusal};
use protocol::model::{ApprovalId, ClientDevice, SessionId};

use super::{ClientLink, Joined};
use crate::hub::{Edit, Hub};
use crate::incoming::ClientAccess;
use crate::store::Scan;

impl Hub {
    /// Called as a client connects, with how to call it back.
    pub(crate) fn client_joined(&self, device: ClientDevice, access: ClientAccess, client: rrpc::Client) -> Joined {
        self.computers.offers.join(device, access, client)
    }

    pub(crate) async fn offer_computer(&self, link: &ClientLink, offer: Option<Offer>) -> Result<(), Refusal> {
        let (device, access) = (link.device().clone(), offer.as_ref().map(|offer| offer.access.clone()));
        // The offer changes first, so nothing starts under what the person just took away.
        link.offer(offer)?;
        let forgotten = self.blocking(move |store| store.forget_other_access(&device, access.as_ref())).await;
        // What's left names an access the computer no longer gives, so it allows nothing.
        forgotten.map_err(|_| Refusal::Busy)
    }

    pub(crate) async fn revoke_grant(
        &self,
        access: &ClientAccess,
        grant: GrantId,
        deadline: Instant,
    ) -> Result<rrpc::Result<()>, ApiError> {
        let access = access.clone();
        self.blocking(move |store| store.revoke_on_computer(&grant, deadline, || access.registered())).await
    }

    pub(crate) fn grant_changes(&self) -> tokio::sync::watch::Receiver<()> {
        self.store.grant_changes()
    }

    pub(crate) async fn computer_permissions(&self, scan: Scan) -> Result<Permissions, ApiError> {
        self.blocking(move |store| store.computer_permissions(&scan)).await
    }
}

impl Edit<'_> {
    pub(crate) async fn answer_computer_request(
        &self,
        chat: &SessionId,
        id: &ApprovalId,
        answer: Answer,
    ) -> rrpc::Result<Result<(), Refusal>> {
        if !id.is_for_computer() {
            return Ok(Err(Refusal::WrongScope));
        }
        let Ok(session) = self.read(self.hub.live_session(chat)).await? else {
            return Ok(Err(Refusal::Expired));
        };
        session.answer_about_computer(id, self, answer).await
    }
}
