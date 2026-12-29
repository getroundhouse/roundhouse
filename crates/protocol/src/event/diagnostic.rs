//! Only standalone observations travel as diagnostic events. Other facts are projected
//! from an existing session event and cannot be submitted separately.

use serde::{Deserialize, Serialize};

use crate::capability::setup::ServerState;
use crate::capability::{Capability, account};
use crate::model::Seq;

macro_rules! choices {
    ($($name:ident { $($n:literal $item:ident => $key:literal),+ })+) => {$(
        #[rrpc::message(open)]
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
        pub enum $name {
            $(#[n($n)] #[serde(rename = $key)] $item,)+
            #[default]
            #[serde(other, rename = "unknown")]
            #[n(0)] Unknown,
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

pub(super) use choices;

choices! {
    LoginSource { 1 Machine => "machine", 2 HubToken => "hub_token", 3 HubChatgpt => "hub_chatgpt" }
    Route { 1 LaunchCache => "launch_cache", 2 Hub => "hub" }
    Renewal { 1 Reused => "reused", 2 Shared => "shared", 3 Renewed => "renewed" }
    Stage { 1 Launch => "launch", 2 Request => "request", 3 Renew => "renew", 4 Reply => "reply", 5 Write => "write" }
    LoginError {
        1 Account => "account",
        2 Renewal => "renewal",
        3 Unreachable => "unreachable",
        4 Timeout => "timeout",
        5 InvalidResponse => "invalid_response"
    }
    Completion { 1 Sent => "sent", 2 Failed => "failed", 3 TimedOut => "timed_out" }
    Initiator { 1 Person => "person", 2 Hub => "hub", 3 Worker => "worker", 4 Agent => "agent" }
    Stop {
        1 Restart => "restart",
        2 UpdateWhenIdle => "update_when_idle",
        3 WorkerLost => "worker_lost",
        4 Shutdown => "shutdown",
        5 Exit => "exit"
    }
    QueueChange {
        1 Queued => "queued",
        2 Held => "held",
        3 Released => "released",
        4 Steered => "steered",
        5 Removed => "removed"
    }
    ResourceFault { 1 OutOfMemory => "out_of_memory", 2 DiskFull => "disk_full", 3 QuotaDenied => "quota_denied" }
    Scope { 1 Worker => "worker", 2 Agent => "agent", 3 Workspace => "workspace" }
}

/// Recorded alongside the run's claims. Reconnecting to an existing run never replaces this login.
#[rrpc::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SuppliedLogin {
    #[n(1)]
    pub source: LoginSource,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[n(2)]
    pub expires_at_ms: Option<i64>,
}

/// How an agent's login stood when a request failed, by what the hub had given it.
#[rrpc::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LoginExpiry {
    #[n(1)]
    pub last_supply_seq: Seq,
    #[n(2)]
    pub supplied_at_ms: i64,
    #[n(3)]
    pub refresh_interval_ms: Option<u64>,
    #[n(4)]
    pub expires_at_ms: i64,
    #[n(5)]
    pub recorded_minus_expiry_ms: i64,
}

/// Only these reports can be sent or stored independently of a regular event.
#[rrpc::message(open)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Report {
    #[n(1)]
    LaunchRequested {
        #[n(1)]
        initiator: Initiator,
        #[n(2)]
        source: LoginSource,
    },
    #[n(2)]
    RestartRequested {
        #[n(1)]
        initiator: Initiator,
    },
    #[n(3)]
    WorkerDisconnected {
        #[n(1)]
        reason: Stop,
    },
    #[n(4)]
    WorkerReconnected {
        #[n(1)]
        outage_ms: u64,
        #[n(2)]
        replayed: Option<u64>,
    },
    #[n(5)]
    WorkerUpdateWaiting {},
    #[n(6)]
    WorkerReplaced {
        #[n(1)]
        reason: Stop,
    },
    #[n(7)]
    RunRecovered {},
    #[n(8)]
    QueueChanged {
        #[n(1)]
        change: QueueChange,
        #[n(2)]
        depth: usize,
    },
    #[n(9)]
    PromptDispatched {
        #[n(1)]
        prompt_seq: Seq,
    },
    #[n(10)]
    HelperGap {},
    #[n(11)]
    RecordingGap {},
    #[n(12)]
    CredentialRequested {
        #[n(1)]
        attempt: u32,
        #[n(2)]
        route: Route,
        #[n(3)]
        can_reuse: Option<bool>,
    },
    #[n(13)]
    CredentialSupplied {
        #[n(1)]
        attempt: u32,
        #[n(2)]
        supply: u64,
        #[n(3)]
        expires_at_ms: Option<i64>,
        #[n(4)]
        resolution: Renewal,
        #[n(5)]
        changed: bool,
        #[n(6)]
        elapsed_ms: u64,
    },
    #[n(14)]
    CredentialFailed {
        #[n(1)]
        attempt: u32,
        #[n(2)]
        stage: Stage,
        #[n(3)]
        code: LoginError,
        #[n(4)]
        elapsed_ms: u64,
    },
    #[n(15)]
    HelperCompleted {
        #[n(1)]
        attempt: u32,
        #[n(2)]
        supply: Option<u64>,
        #[n(3)]
        stage: Stage,
        #[n(4)]
        result: Completion,
        #[n(5)]
        elapsed_ms: u64,
    },
    #[n(16)]
    RequestCompleted {
        #[n(1)]
        duration_ms: u64,
        #[n(2)]
        first_response_ms: Option<u64>,
    },
    #[n(17)]
    RetryFinished {
        #[n(1)]
        attempts: u32,
        #[n(2)]
        elapsed_ms: u64,
        #[n(3)]
        http_status: Option<u16>,
        #[n(4)]
        recovered: bool,
    },
    #[n(18)]
    ServerStateChanged {
        #[n(1)]
        server: u32,
        #[n(2)]
        state: ServerState,
        #[n(3)]
        tools: Option<u32>,
    },
    #[n(19)]
    ServerReloadRequested {},
    #[n(20)]
    ServerReloadFinished {
        #[n(1)]
        success: bool,
        #[n(2)]
        elapsed_ms: u64,
    },
    #[n(21)]
    ResourceFault {
        #[n(1)]
        fault: ResourceFault,
        #[n(2)]
        scope: Scope,
        #[n(3)]
        bytes: Option<u64>,
        #[n(4)]
        limit_bytes: Option<u64>,
    },
    #[serde(other)]
    #[n(22)]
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
