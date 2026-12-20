//! Only standalone observations travel as diagnostic events. Other facts are projected
//! from an existing session event and cannot be submitted separately.

use serde::{Deserialize, Serialize};

use crate::capability::setup::ServerState;
use crate::capability::{Capability, account};
use crate::model::Seq;

macro_rules! choices {
    ($($name:ident { $($item:ident => $key:literal),+ })+) => {$(
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
        pub enum $name {
            $(#[serde(rename = $key)] $item,)+
            #[default]
            #[serde(other, rename = "unknown")]
            Unknown,
        }

        impl $name {
            pub fn key(self) -> &'static str {
                match self {
                    $(Self::$item => $key,)+
                    Self::Unknown => "unknown",
                }
            }
        }
    )+}
}

choices! {
    LoginSource { Machine => "machine", HubToken => "hub_token", HubChatgpt => "hub_chatgpt" }
    Route { LaunchCache => "launch_cache", Hub => "hub" }
    Renewal { Reused => "reused", Shared => "shared", Renewed => "renewed" }
    Stage { Launch => "launch", Request => "request", Renew => "renew", Reply => "reply", Write => "write" }
    LoginError {
        Account => "account",
        Renewal => "renewal",
        Unreachable => "unreachable",
        Timeout => "timeout",
        InvalidResponse => "invalid_response"
    }
    Completion { Sent => "sent", Failed => "failed", TimedOut => "timed_out" }
    Initiator { Person => "person", Hub => "hub", Worker => "worker", Agent => "agent" }
    Stop {
        Restart => "restart",
        UpdateWhenIdle => "update_when_idle",
        WorkerLost => "worker_lost",
        Shutdown => "shutdown",
        Exit => "exit"
    }
    QueueChange {
        Queued => "queued",
        Held => "held",
        Released => "released",
        Steered => "steered",
        Removed => "removed"
    }
    ResourceFault { OutOfMemory => "out_of_memory", DiskFull => "disk_full", QuotaDenied => "quota_denied" }
    Scope { Worker => "worker", Agent => "agent", Workspace => "workspace" }
}

/// Recorded alongside the run's claims. Reconnecting to an existing run never replaces this login.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SuppliedLogin {
    pub source: LoginSource,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_at_ms: Option<i64>,
}

/// Only these reports can be sent or stored independently of a regular event.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Report {
    LaunchRequested {
        initiator: Initiator,
        source: LoginSource,
    },
    RestartRequested {
        initiator: Initiator,
    },
    WorkerDisconnected {
        reason: Stop,
    },
    WorkerReconnected {
        outage_ms: u64,
        replayed: Option<u64>,
    },
    WorkerUpdateWaiting {},
    WorkerReplaced {
        reason: Stop,
    },
    RunRecovered {},
    QueueChanged {
        change: QueueChange,
        depth: usize,
    },
    PromptDispatched {
        prompt_seq: Seq,
    },
    HelperGap {},
    RecordingGap {},
    CredentialRequested {
        attempt: u32,
        route: Route,
        can_reuse: Option<bool>,
    },
    CredentialSupplied {
        attempt: u32,
        supply: u64,
        expires_at_ms: Option<i64>,
        resolution: Renewal,
        changed: bool,
        elapsed_ms: u64,
    },
    CredentialFailed {
        attempt: u32,
        stage: Stage,
        code: LoginError,
        elapsed_ms: u64,
    },
    HelperCompleted {
        attempt: u32,
        supply: Option<u64>,
        stage: Stage,
        result: Completion,
        elapsed_ms: u64,
    },
    RequestCompleted {
        duration_ms: u64,
        first_response_ms: Option<u64>,
    },
    RetryFinished {
        attempts: u32,
        elapsed_ms: u64,
        http_status: Option<u16>,
        recovered: bool,
    },
    ServerStateChanged {
        server: u32,
        state: ServerState,
        tools: Option<u32>,
    },
    ServerReloadRequested {},
    ServerReloadFinished {
        success: bool,
        elapsed_ms: u64,
    },
    ResourceFault {
        fault: ResourceFault,
        scope: Scope,
        bytes: Option<u64>,
        limit_bytes: Option<u64>,
    },
    #[serde(other)]
    Unknown,
}

impl Report {
    /// The hub and capability laws use the same allowlist for adapter reports.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "only credential requests, gaps and acknowledgements are accepted from adapters"
    )]
    pub fn adapter_claim(&self) -> Option<Capability> {
        match self {
            Self::CredentialRequested { .. } | Self::HelperGap {} => {
                Some(account::Capability::CredentialRequests.into())
            }
            Self::HelperCompleted { .. } => Some(account::Capability::CredentialDelivery.into()),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::EventBody;

    #[test]
    fn a_new_observation_from_a_newer_worker_never_breaks_an_old_transcript() {
        let fact: Report = serde_json::from_str(r#"{"kind":"future","secret":"private"}"#).unwrap();
        assert_eq!(fact, Report::Unknown);
        assert!(!serde_json::to_string(&fact).unwrap().contains("private"));
    }

    #[test]
    fn fields_from_an_unknown_version_are_dropped_and_the_rest_stays_readable() {
        let sent = serde_json::json!({"kind":"credential_requested","attempt":1,"route":"future","private":"secret"});
        let row: Report = serde_json::from_value(sent).unwrap();
        assert_eq!(row, Report::CredentialRequested { attempt: 1, route: Route::Unknown, can_reuse: None });
        assert!(!serde_json::to_string(&row).unwrap().contains("secret"));
    }

    #[test]
    fn a_future_clock_keeps_the_event_readable_without_claiming_a_source() {
        let time = serde_json::json!({"clock":"future","occurred_at_ms":123});
        let read: crate::event::EventTiming = serde_json::from_value(time).unwrap();
        assert_eq!(serde_json::to_value(read).unwrap(), serde_json::json!({"clock":"unknown","occurred_at_ms":123}));
    }

    #[test]
    fn a_future_observation_is_readable_but_cannot_introduce_unreviewed_fields() {
        let body: EventBody =
            serde_json::from_str(r#"{"type":"diagnostic","fact":{"kind":"future","data":"private"}}"#).unwrap();
        assert_eq!(body, EventBody::Diagnostic { fact: Box::new(Report::Unknown) });
    }

    #[test]
    fn a_standalone_report_keeps_its_stored_shape() {
        let stored = serde_json::json!({
            "type":"diagnostic",
            "fact":{"kind":"credential_requested","attempt":3,"route":"launch_cache","can_reuse":false},
        });
        let body: EventBody = serde_json::from_value(stored.clone()).unwrap();
        assert_eq!(serde_json::to_value(&body).unwrap(), stored);
        assert_eq!(
            body,
            EventBody::Diagnostic {
                fact: Box::new(Report::CredentialRequested {
                    attempt: 3,
                    route: Route::LaunchCache,
                    can_reuse: Some(false)
                }),
            }
        );
    }

    #[test]
    fn both_kinds_of_gap_survive_storage_without_a_worker_clock() {
        for fact in [Report::HelperGap {}, Report::RecordingGap {}] {
            let body = EventBody::Diagnostic { fact: Box::new(fact) };
            let stored = serde_json::to_value(&body).unwrap();
            assert!(stored.get("occurred_at_ms").is_none());
            assert_eq!(serde_json::from_value::<EventBody>(stored).unwrap(), body);
        }
    }
}
