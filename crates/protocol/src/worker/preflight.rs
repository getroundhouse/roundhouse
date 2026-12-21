//! One-off preflight jobs run on an ephemeral Worker 7 instance.

use rrpc_jobs::{Cancellable, Job, JobKind};

use crate::capability::settings::ModelCatalog;
use crate::model::{AgentAccount, AgentKind, AgentLogin, CliSource, CliVersion};

pub enum ModelDiscovery {}

impl JobKind for ModelDiscovery {
    type Progress = ModelDiscoveryProgress;
    type Result = ModelDiscoveryOutcome;

    const KIND: &'static str = "model_discovery";
}

impl Cancellable for ModelDiscovery {}

#[rrpc::message(open)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelDiscoveryProgress {
    #[n(1)]
    PreparingCli,
    #[n(2)]
    QueryingAgent,
    #[n(3)]
    Unknown,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModelDiscoveryOutcome {
    #[n(1)]
    Found {
        #[n(1)]
        catalog: ModelCatalog,
        /// Version of the CLI that answered, when known.
        #[n(2)]
        cli_version: Option<CliVersion>,
        /// The machine's ambient account identity when no hub login was supplied.
        #[n(3)]
        account: Option<AgentAccount>,
    },
    #[n(2)]
    Failed {
        #[n(1)]
        message: String,
    },
    /// No ambient credentials are configured on the worker's machine.
    #[n(3)]
    NotLoggedIn {
        /// Version of the CLI that answered, when known.
        #[n(1)]
        cli_version: Option<CliVersion>,
    },
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelDiscoveryRequest {
    #[n(1)]
    pub agent: AgentKind,
    #[n(2)]
    pub cli_source: CliSource,
    /// `None` uses the credentials on the worker's machine.
    #[n(3)]
    pub login: Option<AgentLogin>,
    /// Execution budget for the job, measured from admission on the worker's clock.
    #[n(4)]
    pub timeout_ms: u64,
}

#[must_use]
#[rrpc::message]
pub enum ModelDiscoverySubmission {
    #[n(1)]
    Started(#[n(1)] Job<ModelDiscovery>),
    #[n(2)]
    Existing(#[n(1)] Job<ModelDiscovery>),
    #[n(3)]
    IdInUse,
    /// This worker build does not discover models for the requested agent or CLI source.
    #[n(4)]
    Unsupported,
    #[n(5)]
    Stopping,
}

#[rrpc::service]
pub trait Preflight {
    /// Admit a model-discovery job into the worker's ledger. Observe progress and result via `Jobs.status`.
    #[rpc(timeout = crate::worker::v7::RPC_TIMEOUT)]
    fn start_models(job: Job<ModelDiscovery>, request: ModelDiscoveryRequest) -> Command<ModelDiscoverySubmission>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::LoginToken;

    #[test]
    fn model_discovery_request_keeps_its_login_off_debug_and_round_trips() {
        let secret = "made-up-secret";
        let request = ModelDiscoveryRequest {
            agent: AgentKind::Codex,
            cli_source: CliSource::Managed,
            login: Some(AgentLogin { token: LoginToken::new(secret) }),
            timeout_ms: 45_000,
        };

        let wire = rrpc::encode(request.clone()).unwrap();
        assert!(wire.windows(secret.len()).any(|window| window == secret.as_bytes()));
        assert!(!format!("{request:?}").contains(secret));
        assert_eq!(rrpc::decode::<ModelDiscoveryRequest>(&wire), Ok(request));
    }

    #[test]
    fn a_newer_progress_step_or_cli_source_decodes_as_unknown() {
        #[rrpc::message]
        enum FutureVariant {
            #[n(9)]
            New,
        }

        let wire = rrpc::encode(FutureVariant::New).unwrap();
        assert_eq!(rrpc::decode::<ModelDiscoveryProgress>(&wire), Ok(ModelDiscoveryProgress::Unknown));
        assert_eq!(rrpc::decode::<CliSource>(&wire), Ok(CliSource::Unknown));
    }

    #[test]
    fn model_discovery_outcome_carries_ambient_account_and_reads_older_found_replies() {
        #[rrpc::message]
        enum PreviousOutcome {
            #[n(1)]
            Found {
                #[n(1)]
                catalog: ModelCatalog,
                #[n(2)]
                cli_version: Option<CliVersion>,
            },
        }

        let older = rrpc::encode(PreviousOutcome::Found {
            catalog: ModelCatalog::default(),
            cli_version: Some(CliVersion::new("1.0.0")),
        })
        .unwrap();
        assert_eq!(
            rrpc::decode::<ModelDiscoveryOutcome>(&older),
            Ok(ModelDiscoveryOutcome::Found {
                catalog: ModelCatalog::default(),
                cli_version: Some(CliVersion::new("1.0.0")),
                account: None,
            })
        );

        let with_account = ModelDiscoveryOutcome::Found {
            catalog: ModelCatalog::default(),
            cli_version: Some(CliVersion::new("1.0.0")),
            account: Some(AgentAccount {
                id: Some("codex:dev@example.com".into()),
                logged_in: true,
                model_provider: Some("OpenAI".into()),
                plan: Some("plus".into()),
                login: Some("chatgpt".into()),
                email: Some("dev@example.com".into()),
            }),
        };
        let wire = rrpc::encode(with_account.clone()).unwrap();
        assert_eq!(rrpc::decode::<ModelDiscoveryOutcome>(&wire), Ok(with_account));

        let signed_out = ModelDiscoveryOutcome::NotLoggedIn { cli_version: Some(CliVersion::new("1.0.0")) };
        let wire = rrpc::encode(signed_out.clone()).unwrap();
        assert_eq!(rrpc::decode::<ModelDiscoveryOutcome>(&wire), Ok(signed_out));
    }
}
