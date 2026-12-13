use std::time::Duration;

use hello::{Hello, HelloReply};
use instances::{
    Create, Destroy, EndWorker, Instances, KillWorker, List, MakeBaseImage, Start, WorkerState, WorkerStateReply,
};
use protocol_macros::protocol;
use serde::{Deserialize, Serialize};

use super::{hello, instances};
use crate::client::Outcome;
use crate::model::InstanceId;

/// Apart from the client and worker protocols', so a break in one doesn't break the other.
pub const PROVIDER_PROTOCOL_VERSION: u32 = 1;

/// How long a provider has to answer the hub's hello, which it can do at once, since it needn't reach where its
/// instances are to.
pub const HELLO_ANSWERED_WITHIN: Duration = Duration::from_secs(10);
/// Far longer than a request should take, even a cloud's VM starting, so a provider that lost one can't keep the hub
/// waiting forever.
pub const ANSWERED_WITHIN: Duration = Duration::from_mins(10);
/// How long a provider has to answer as the hub starts: for `list`, its start and hello included, and for a worker an
/// earlier hub left to dial again. The hub interrupts a slower provider's sessions, so one slow provider doesn't keep
/// every client waiting.
pub const ANSWERED_AS_THE_HUB_STARTS_WITHIN: Duration = Duration::from_secs(5);

pub trait Request {
    type Reply: Reply;

    fn into_request(self) -> ProviderRequest;
}

pub trait Reply: Sized + serde::Serialize + serde::de::DeserializeOwned + Send + 'static {
    fn tagged(self) -> ProviderResponse;

    fn read(response: ProviderResponse) -> Result<Self, ProviderResponse>;
}

impl Reply for () {
    fn tagged(self) -> ProviderResponse {
        ProviderResponse::Ok
    }

    fn read(response: ProviderResponse) -> Result<Self, ProviderResponse> {
        let ProviderResponse::Ok = response else { return Err(response) };
        Ok(())
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ProviderCall {
    pub id: u64,
    pub request: ProviderRequest,
}

#[protocol]
pub trait Provider {
    #[call(stream = control, retry = never)]
    fn hello(request: Hello) -> HelloReply;
    #[call(stream = control, retry = never)]
    fn create(request: Create) -> ();
    #[call(stream = control, retry = never)]
    fn start(request: Start) -> ();
    #[call(stream = control, retry = never)]
    fn end_worker(request: EndWorker) -> ();
    #[call(stream = control, retry = never)]
    fn kill_worker(request: KillWorker) -> ();
    #[call(stream = control, retry = never)]
    fn destroy(request: Destroy) -> ();
    #[call(stream = control, retry = safe, unit)]
    fn list(request: List) -> Instances;
    #[call(stream = control, retry = never)]
    fn open_preflight(request: super::OpenPreflight) -> instances::Command;
    #[call(stream = control, retry = never)]
    fn make_base_image(request: MakeBaseImage) -> instances::BaseImageMade;
    #[call(stream = control, retry = safe)]
    fn worker_state(request: WorkerState) -> WorkerStateReply;
}

crate::rpc::shared_responses! {
    ProviderResponse, Reply;
    Hello(HelloReply),
    Ok,
    Instances(Instances),
    ImageStorage[instances::BaseImageMade],
    Command(instances::Command),
    WorkerState(WorkerStateReply),
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "frame", rename_all = "snake_case")]
pub enum ProviderFrame {
    Reply {
        id: u64,
        #[serde(flatten)]
        outcome: ProviderOutcome,
    },
    /// Sent unasked.
    Event { event: ProviderEvent },
}

/// A provider's answer, in the form every protocol's replies take. A provider refuses with `VersionMismatch` for a
/// hello naming no version it speaks, or a request before hello, `Conflict` for another hub's hello, or a request the
/// instance's state refuses, `NotFound` for an instance that isn't there, `Unavailable` when the provider has no room,
/// such as no spot instances, `Unsupported` for what it doesn't do or can't read, and `Worker` for the rest.
pub type ProviderOutcome = Outcome<ProviderResponse>;

/// What a provider tells its hub without being asked, so the hub needn't find out when a worker's stream breaks.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ProviderEvent {
    /// It's about to end, such as a spot instance the cloud is taking back, at `at_ms` if the provider says when.
    InstanceEnding {
        instance_id: InstanceId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at_ms: Option<i64>,
        reason: String,
    },
    /// It's gone, such as with the host it ran on.
    InstanceLost { instance_id: InstanceId, reason: String },
    #[serde(other)]
    Unknown,
}

#[cfg(test)]
mod tests {
    use super::instances::Command;
    use super::*;

    #[test]
    fn a_request_with_no_fields_is_sent_as_its_own_method() {
        assert_eq!(serde_json::to_string(&List.into_request()).unwrap(), r#"{"method":"list"}"#);
    }

    #[test]
    fn a_reply_with_no_fields_reads_as_what_it_says_and_any_other_is_given_back() {
        let instances = ProviderResponse::Instances(Instances { instances: vec![] });

        assert_eq!(<()>::read(ProviderResponse::Ok), Ok(()));
        assert_eq!(<()>::read(instances.clone()), Err(instances.clone()));
        assert_eq!(Command::read(instances.clone()), Err(instances));
    }
}
