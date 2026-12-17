use protocol::client::providers::{Providers, TestOutcome};
use protocol::model::ProviderName;
use providers::ProviderError;
use rrpc::{Context, Error, HandlerResult};
use tokio::time::{Instant, timeout_at};

use super::rpc::Service;
use crate::hub::Counted;
use crate::provider_link::ProbeError;

impl Providers for Service {
    async fn test(&self, cx: Context, provider: ProviderName) -> HandlerResult<TestOutcome> {
        let _count = Counted::request(&self.hub);
        self.access.authorize().map_err(|_| Error::Unauthorized)?;
        let deadline = Instant::from_std(cx.deadline());
        if Instant::now() >= deadline {
            return Err(Error::Timeout);
        }
        let mut revoked = self.access.revoked.clone();
        let probe = self.hub.test_provider(&provider, cx.deadline());
        let answer = tokio::select! {
            biased;
            Ok(_) = revoked.wait_for(|value| *value) => return Err(Error::Unauthorized),
            answer = timeout_at(deadline, probe) => answer.map_err(|_| Error::Timeout)?,
        };
        self.access.authorize().map_err(|_| Error::Unauthorized)?;
        // A ready result can win the last poll of a timeout.
        if Instant::now() >= deadline {
            return Err(Error::Timeout);
        }
        cx.reply(match answer {
            Ok(outcome) => outcome,
            Err(ProbeError::Unsupported) => return Err(Error::Unsupported),
            Err(ProbeError::Timeout) => return Err(Error::Timeout),
            Err(
                ProbeError::Environment(ProviderError::Io { source, .. })
                | ProbeError::Inventory(ProviderError::Io { source, .. }),
            ) if source.kind() == std::io::ErrorKind::TimedOut => return Err(Error::Timeout),
            Err(ProbeError::Environment(_)) => TestOutcome::EnvironmentUnavailable,
            Err(ProbeError::Inventory(_)) => TestOutcome::InventoryUnavailable,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use protocol::client::ErrorCode;
    use protocol::client::machines::{ChangeProvider, ProviderChange};
    use protocol::client::v7::ClientToHub;
    use protocol::model::ProviderStatus;
    use providers::WorkerReach;
    use rrpc::Reply;
    use rrpc_runtime::Limits;
    use test_worker::{InMemoryProvider, ProviderAsked, WorkerRegistry};
    use tokio::sync::watch;

    use super::*;
    use crate::clock::Clock;
    use crate::hub::Hub;
    use crate::hub::doubles::in_memory_hub;
    use crate::incoming::ClientAccess;
    use crate::server::tests::WAIT;

    async fn service(name: &str) -> (Service, Arc<ProviderAsked>, watch::Sender<bool>) {
        let mut config = in_memory_hub(Clock::fixed(10_000));
        let provider = InMemoryProvider::new(
            name,
            WorkerReach::Loopback,
            Arc::new(|_, _| panic!("unexpected launch")),
            WorkerRegistry::default(),
        );
        let asked = provider.asked();
        config.provider = Arc::new(provider);
        let hub = Hub::in_memory(config).await.unwrap();
        let (revoke, revoked) = watch::channel(false);
        let service = Service {
            paired: None,
            activity: hub.updates.clients.connection().reports.clone(),
            hub,
            access: ClientAccess { key: "phone".into(), revoked },
            limits: Limits::default(),
        };
        (service, asked, revoke)
    }

    async fn probe(service: &Service, name: &str, deadline: Instant) -> rrpc::Result<TestOutcome> {
        let method = ClientToHub::spec().method("Providers.test").unwrap();
        let name = ProviderName::from(name);
        let cx = Context::incoming(method, deadline.into_std(), None, &rrpc::encode((&name,))?, None, false)?;
        let Reply { value, revision } = service.test(cx, name).await?.into_reply()?;
        assert_eq!(revision, None);
        Ok(value)
    }

    #[tokio::test]
    async fn a_connected_provider_must_answer_both_reads_without_an_edit() {
        let (service, remote, _revoke) = service("remote").await;
        let hub = &service.hub;
        let before = hub.records().await.unwrap().providers;
        assert!(before.iter().any(|p| p.name.as_str() == "remote" && p.status == ProviderStatus::Connected));
        let saved = || hub.store().provider_configuration().unwrap().unwrap().settings;
        let settings = saved();
        let mut feed = hub.subscribe_feed();
        let check = || probe(&service, "remote", Instant::now() + WAIT);
        assert_eq!(check().await, Ok(TestOutcome::Reachable));
        remote.fail_lists(true);
        assert_eq!(check().await, Ok(TestOutcome::InventoryUnavailable));
        let legacy = ChangeProvider { name: "remote".into(), expected: None, change: ProviderChange::Test };
        let error = hub.change_provider(legacy).await.unwrap_err();
        assert_eq!(error.code, ErrorCode::Worker);
        remote.fail_lists(false);
        assert_eq!(check().await, Ok(TestOutcome::Reachable));
        remote.fail_environment_reads();
        assert_eq!(check().await, Ok(TestOutcome::EnvironmentUnavailable));
        assert_eq!(hub.records().await.unwrap().providers, before);
        assert_eq!(saved(), settings);
        assert!(matches!(feed.try_recv(), Err(tokio::sync::broadcast::error::TryRecvError::Empty)));
        assert_eq!(remote.instances_created(), 0);
        assert_eq!(remote.workers_started(), 0);
    }

    #[tokio::test]
    async fn revocation_ends_a_pending_check_and_refuses_the_next_one() {
        let (service, remote, revoke) = service("remote").await;
        let (arrived, resume) = remote.pause_environment();
        let deadline = Instant::now() + WAIT;
        let (result, ()) = tokio::join!(probe(&service, "remote", deadline), async {
            timeout_at(deadline, arrived).await.unwrap().unwrap();
            assert_eq!(service.hub.status().requests, 1);
            revoke.send_replace(true);
        });
        assert_eq!(result, Err(Error::Unauthorized));
        assert!(resume.send(()).is_err());
        assert_eq!(probe(&service, "remote", deadline).await, Err(Error::Unauthorized));
        assert_eq!(service.hub.status().requests, 0);
    }

    #[tokio::test(start_paused = true)]
    async fn a_short_remaining_budget_expires_even_if_a_success_is_ready_on_the_last_poll() {
        let (service, local, _revoke) = service(ProviderName::LOCAL).await;
        let left = Duration::from_millis(20);
        let (arrived, resume) = local.pause_environment();
        let deadline = Instant::now() + left;
        let mut check = std::pin::pin!(probe(&service, ProviderName::LOCAL, deadline));
        tokio::select! {
            ready = arrived => ready.unwrap(),
            early = &mut check => panic!("did not wait for the provider: {early:?}"),
        }
        tokio::time::advance(left).await;
        resume.send(()).unwrap();
        assert_eq!(check.await, Err(Error::Timeout));
        assert_eq!(probe(&service, ProviderName::LOCAL, deadline).await, Err(Error::Timeout));
        let (_arrived, held) = local.pause_environment();
        assert_eq!(probe(&service, ProviderName::LOCAL, Instant::now() + left).await, Err(Error::Timeout));
        assert!(held.send(()).is_err());
        assert_eq!(probe(&service, ProviderName::LOCAL, Instant::now() + WAIT).await, Ok(TestOutcome::Reachable));
    }
}
