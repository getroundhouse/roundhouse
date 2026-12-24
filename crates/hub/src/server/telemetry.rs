use protocol::client::telemetry::{Batch, Receipt, Telemetry};
use rrpc::{Context, HandlerResult};

use super::lists::failure;
use super::rpc::Service;

impl Telemetry for Service {
    async fn submit(&self, cx: Context, batch: Batch) -> HandlerResult<Receipt> {
        let authorize = || self.access.authorize_registered().map_err(|e| failure(e.code));
        authorize()?;
        let access = self.access.clone();
        let submit = self
            .hub
            .telemetry
            .client(access.key.clone(), batch, self.hub.now_ms(), move || access.authorize_registered().is_ok());
        let receipt = self.read_until(cx.deadline(), submit).await?;
        authorize()?;
        cx.reply(receipt)
    }
}

#[cfg(test)]
#[tokio::test]
async fn only_registered_devices_can_submit_bounded_batches_on_client_seven() {
    use hub_telemetry::testing::batch;
    use protocol::client::telemetry::{Signal, TelemetryClient};
    use protocol::telemetry::MAX_BATCH_BYTES;

    use super::tests::{application_session, revocable_service};

    let dir = tempfile::tempdir().unwrap();
    let hub = crate::hub::tests::hub_in(dir.path());
    let client = hub.updates.clients.connection();
    let (service, revoke) = revocable_service(hub.clone(), &client);
    let api_session = application_session(service, None);
    let api = TelemetryClient::new(api_session.client());
    let logs = batch(Signal::Logs, 1);
    for invalid in [
        Batch { sequence: 0, ..logs.clone() },
        Batch { producer: "arbitrary text".into(), ..logs.clone() },
        Batch { age_ms: 86_400_000, ..logs.clone() },
        Batch { otlp: vec![0; MAX_BATCH_BYTES + 1].into(), ..logs.clone() },
    ] {
        assert_eq!(api.submit(invalid).await, Ok(Receipt::Rejected));
    }
    for signal in [Signal::Logs, Signal::Metrics, Signal::Traces] {
        assert_eq!(api.submit(batch(signal, 1)).await, Ok(Receipt::Committed));
    }
    revoke.send_replace(true);
    assert_eq!(api.submit(logs).await, Err(rrpc::Error::Unauthorized));
}
