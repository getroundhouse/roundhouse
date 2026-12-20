use std::sync::Arc;
use std::time::Duration;

use protocol::client::{ApiError, ErrorCode};
use protocol::model::ProviderName;
use protocol::worker::{Hello, HelloReply};
use providers::Provider;
use tokio::time::Instant;
use tracing::{Instrument as _, Span};

use super::following::{Credential, Following, SET_WITHIN, Servers};
use super::{Serves, WorkerLink};
use crate::hub::Hub;
use crate::versions;

pub(super) struct Followings {
    workspace: bool,
    pub(super) credential: Following<Credential>,
    pub(super) tool_servers: Following<Servers>,
}

impl Followings {
    /// A workspace's worker is sent its project's tool servers, and one that builds a base image none. Each is sent
    /// the credential, since each clones.
    pub(super) async fn of(
        link: &Arc<WorkerLink>,
        hub: &Hub,
        provider: &dyn Provider,
        serves: &Serves,
        reconnect: bool,
    ) -> Result<Self, ApiError> {
        let name = ProviderName::from(provider.name());
        let supplied = provider.capabilities().has(protocol::provider::Feature::ProjectGithub);
        let credential = match serves {
            Serves::Workspace { id, .. } => {
                // Reconnects take the saved assignment. Local workers started before assignments used machine logins.
                let managed =
                    if name.is_local() { !reconnect && !hub.leaves_github_to_machine(&name) } else { supplied };
                let worker = hub.worker_credential(id.clone(), managed, reconnect).await?;
                Credential::Workspace { worker, local: name.is_local() }
            }
            Serves::BaseImage { project } if supplied => {
                Credential::Project(project.clone(), hub.project_credentials())
            }
            Serves::BaseImage { .. } | Serves::ProjectGit => Credential::Machine,
        };
        let tool_servers = match serves {
            Serves::Workspace { project, .. } => Servers::new(hub.sent_tool_servers(), project.clone()),
            Serves::BaseImage { .. } | Serves::ProjectGit => Servers::none(),
        };
        Ok(Self {
            workspace: serves.workspace().is_some(),
            credential: Following::new(Arc::clone(link), credential),
            tool_servers: Following::new(Arc::clone(link), tool_servers),
        })
    }

    /// Has `hub` look at a workspace's agents again each time `link` has a tool server as it wasn't before.
    pub(super) fn follow(self, hub: &Arc<Hub>, link: &Arc<WorkerLink>, serves: &Serves, span: &Span) {
        tokio::spawn(self.credential.follow().instrument(span.clone()));
        if let Some(workspace_id) = serves.workspace() {
            // Before the servers are followed, so it misses none.
            let reconnecting = Arc::clone(hub).reconnect_as_changed(workspace_id.clone(), Arc::clone(link));
            tokio::spawn(reconnecting.instrument(span.clone()));
        }
        tokio::spawn(self.tool_servers.follow().instrument(span.clone()));
    }
}

impl WorkerLink {
    /// The sets are queued right behind the hello, before its answer, so nothing reaches the worker before them, not
    /// even what answers its first ask. A worker whose hello then fails has been sent the credential and the servers'
    /// keys too. *Unconfirmed:* queueing the sets before the hello's answer.
    pub(super) async fn greet(&self, within: Duration, mut followings: Followings) -> Result<Followings, ApiError> {
        let streams = matches!(&self.carrier, super::carrier::Carrier::Dialed(_));
        let hello = Hello {
            durable_retries_v1: true,
            streams,
            metrics_v1: streams && followings.workspace,
            protocol_version: versions::WORKERS.newest,
            oldest_protocol_version: Some(versions::WORKERS.oldest),
            // So a restart leaves it running, for the next hub. The hub says when it means it to stop.
            keep_running_without_hub: true,
        };
        let greeted = tokio::time::timeout(within, async {
            let hello = self.send(hello).await?;
            let credential = followings.credential.queue().await?;
            let tool_servers = followings.tool_servers.queue().await?;
            Ok::<_, ApiError>((hello.await?, credential, tool_servers))
        })
        .await;
        let Ok(greeted) = greeted else {
            return Err(ApiError::new(ErrorCode::Worker, format!("the worker didn't answer within {within:?}")));
        };
        let (
            HelloReply {
                durable_retries_v1: _,
                streams,
                protocol_version,
                build,
                reports_what_it_holds,
                takes_history,
            },
            credential,
            tool_servers,
        ) = greeted?;
        if !versions::WORKERS.speaks(protocol_version) {
            let message =
                format!("the worker chose protocol {protocol_version}, and this hub speaks {}", versions::WORKERS);
            return Err(ApiError::new(ErrorCode::VersionMismatch, message));
        }
        let _ = self.build.set(build);
        let _ = self.version.set(protocol_version);
        let _ = self.reports.set(reports_what_it_holds);
        let _ = self.takes_history.set(takes_history);
        let Followings { credential: following, tool_servers: servers, .. } = &mut followings;
        // The worker handles these in order. A stalled credential also holds up the tool servers, so take the
        // answers in that order against the same deadline.
        let deadline = Instant::now() + SET_WITHIN;
        following.answered(credential, deadline).await?;
        servers.answered(tool_servers, deadline).await?;
        // Goes at worker protocol 8 if 7 requires streams on iroh. A worker on 6 can still omit
        // acceptance. Workers reached through a command always share one stream.
        if streams && let super::Carrier::Dialed(connection) = &self.carrier {
            let _ = self.streams.set(connection_rpc::Calls::new(connection.clone()));
        }
        Ok(followings)
    }
}

#[cfg(test)]
mod tests {
    use protocol::worker::{WorkerRequest, WorkerResponse};
    use tokio::sync::watch;

    use super::*;
    use crate::tool_servers::SentToolServers;

    #[tokio::test(start_paused = true)]
    async fn greeting_reports_the_first_set_the_worker_doesnt_answer() {
        for (credential_answered, missing) in [(false, "git credential"), (true, "tool servers")] {
            let link = WorkerLink::answering(move |request| {
                if matches!(request, WorkerRequest::Hello(_)) {
                    return Some(Ok(WorkerResponse::Hello(HelloReply {
                        durable_retries_v1: false,
                        streams: false,
                        protocol_version: versions::WORKERS.newest,
                        build: None,
                        reports_what_it_holds: false,
                        takes_history: Vec::new(),
                    })));
                }
                if matches!(request, WorkerRequest::ToolServersSet(_)) {
                    return None;
                }
                assert!(matches!(request, WorkerRequest::GitCredentialSet(_)), "unexpected request {request:?}");
                credential_answered.then_some(Ok(WorkerResponse::Ok))
            });
            let (_, servers) = watch::channel(SentToolServers::default());
            let followings = Followings {
                workspace: true,
                credential: Following::new(link.clone(), Credential::Machine),
                tool_servers: Following::new(link.clone(), Servers::new(servers, "r".into())),
            };

            let Err(refused) = link.greet(Duration::from_secs(1), followings).await else {
                panic!("greeting should time out");
            };

            assert_eq!(refused.code, ErrorCode::Worker);
            assert_eq!(refused.message, format!("the worker didn't answer its {missing} within 10s"));
        }
    }
}
