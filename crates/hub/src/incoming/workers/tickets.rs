use protocol::client::{ApiError, ErrorCode};
use protocol::dialing::{HubAddress, Ticket, TicketSecret, WorkerProtocol, WorkerTicket};
use protocol::model::InstanceId;

use super::Workers;
use crate::remote::random_text;

impl Workers {
    /// Save the ticket on the instance before handing it out. It survives a hub restart and replaces any unused one.
    pub(crate) async fn ticket(&self, instance_id: &InstanceId, hub: HubAddress) -> Result<WorkerTicket, ApiError> {
        self.ticket_with(instance_id, hub, WorkerProtocol::Legacy).await
    }

    pub(crate) async fn ticket_with(
        &self,
        instance_id: &InstanceId,
        hub: HubAddress,
        protocol: WorkerProtocol,
    ) -> Result<WorkerTicket, ApiError> {
        let secret = TicketSecret::from(random_text::<32>()?);
        let (store, id, recorded) = (self.store.clone(), instance_id.clone(), secret.clone());
        let recorded = tokio::task::spawn_blocking(move || store.instance_ticket(&id, &recorded))
            .await
            .map_err(|e| ApiError::new(ErrorCode::Internal, e.to_string()))??;
        if !recorded {
            return Err(ApiError::new(ErrorCode::NotFound, format!("the hub has no record of instance {instance_id}")));
        }
        Ok(WorkerTicket::from(&Ticket { hub, secret, protocol }))
    }
}
