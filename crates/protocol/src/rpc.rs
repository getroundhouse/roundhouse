//! These declarations and retry policies apply to JSON calls. An rRPC command makes one attempt.
//!
//! Each JSON call names its reply once. The reader uses that type directly on a dedicated stream. A shared stream
//! has to identify the reply before the caller sees it, so it carries a tagged response.
//!
//! Each direction has a `#[protocol]` trait. Its methods give both the Rust type a caller receives
//! and the only type the handler's `reply` function accepts. The method name is the name on the wire.
//!
//! Add a method to the [client](crate::client::ClientRequest) or [provider](crate::provider::ProviderRequest)
//! declaration.
//! Each `#[call(stream = independent, retry = safe)]` names a stream and whether a request can be sent again
//! after a timeout or disconnect.
//! Use `control` for the shared stream, `independent` for a stream per call and `transfer` for large bodies.
//! The retry policy is independent of the stream. Use `safe` when a request can run again. With `durable`
//! the sender keeps one operation ID across attempts. The receiver must commit its receipt with the change
//! and be able to read the result again. Both peers agree to this in hello, for seven days from the commit.
//! `durable(field)` reuses an existing key, optionally scoped to a chat by a second field. Drop selectors
//! used solely for compatibility once neither side needs the old JSON fields. Keep IDs that name records,
//! such as a message a later request can edit. `keyed(field)` leaves recovery to a multi-step handler.
//! Use `never` when another attempt could do more. An unknown
//! request or a missing key on an older call forbids automatic replay.
//! Add `unit` for a fieldless input until the last JSON protocol goes.
//! `#[subscription(stream = control, retry = never, ack = Subscribed)]` gives the reply to the change. The return type
//! of the declaration is the item a feed carries. Without an explicit acknowledgement the reply is `()`.
//!
//! Where one call has to start before the next, the receiver must also start it in read order.
//! Sharing a stream alone doesn't order spawned tasks.
//!
//! Reuse an existing reply type when it fits. A new reply type needs one entry in `shared_responses!` for
//! that direction, even when several methods return it. The entry names the result on numbered calls.
//! Keep its name stable across builds. On the client, also say which records the reply carries so callers
//! update their copies whichever way it arrived. A handler never chooses the encoding.
//!
//! ```
//! use protocol::client::workspaces::SetupLog;
//! use protocol::client::{ClientRequest, Incoming};
//! use protocol::rpc::StreamReply;
//!
//! let request: ClientRequest =
//!     protocol::frame::decode(br#"{"method":"workspace_setup_log","id":"w"}"#)?;
//! let Incoming::WorkspaceSetupLog(asked, reply) = request.dispatch::<StreamReply>() else {
//!     unreachable!()
//! };
//! assert_eq!(asked.id.as_str(), "w");
//! let answer = reply(SetupLog { text: "ready".into() });
//! assert_eq!(StreamReply::encode(Ok(answer))?, b"{\"response\":{\"text\":\"ready\"}}\n");
//! # Ok::<(), serde_json::Error>(())
//! ```
//!
//! Even another valid success type fails to compile in this arm.
//!
//! ```compile_fail,E0308
//! use protocol::client::{ClientRequest, Incoming};
//! use protocol::rpc::StreamReply;
//!
//! fn handle(request: ClientRequest) {
//!     if let Incoming::WorkspaceSetupLog(_, reply) = request.dispatch::<StreamReply>() {
//!         reply(());
//!     }
//! }
//! ```

use serde::Serialize;

use crate::client::{ApiError, Outcome};
use crate::frame;
use crate::model::{ClientMessageId, ClientRequestId};

/// The caller stops retrying this long after preparing the request. The hub counts from the commit.
pub const RETRY_WINDOW: std::time::Duration = std::time::Duration::from_hours(7 * 24);

/// Which requests can overtake one another. On a shared byte stream all three use the same framing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    /// Must be read in order on the control stream.
    Ordered,
    /// Eligible for a bidirectional stream. A caller queueing requests in order can still use control.
    Call,
    /// As for a call, with lower priority for large bodies.
    Transfer,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Retry<'a> {
    /// Another attempt may repeat a side effect. The caller has to report an uncertain outcome.
    Never,
    /// Another attempt needs no key. A read may return a newer value.
    Safe,
    /// Keep this key across attempts, even on a different connection. The receiver supplies the caller's
    /// identity. A message can also be scoped to a chat named in the request.
    Keyed { method: &'static str, key: &'a str, scope: Option<&'a str> },
}

impl<'a> Retry<'a> {
    pub(crate) fn keyed(method: &'static str, field: &'a impl OperationId, scope: Option<&'a str>) -> Self {
        match field.key() {
            Some(key) => Self::Keyed { method, key, scope },
            None => Self::Never,
        }
    }
}

/// A missing ID on an older request gives the receiver no way to recognize the next attempt.
pub(crate) trait OperationId {
    fn key(&self) -> Option<&str>;
    fn prepare(&mut self, _fresh: impl FnOnce() -> String) {}
}

impl<K: OperationId + From<String>> OperationId for Option<K> {
    fn key(&self) -> Option<&str> {
        self.as_ref().and_then(OperationId::key)
    }

    fn prepare(&mut self, fresh: impl FnOnce() -> String) {
        self.get_or_insert_with(|| K::from(fresh()));
    }
}

macro_rules! operation_ids {
    ($($id:ty),*) => {$(
        impl OperationId for $id {
            fn key(&self) -> Option<&str> {
                Some(self.as_str())
            }
        }
    )*};
}

operation_ids!(ClientRequestId, ClientMessageId);

/// A subscription's acknowledgement travels on control. Its updates can arrive before that reply.
pub trait Subscription {
    type Item;
}

/// The handler supplies a typed success. Delay encoding so a large transfer can run on a blocking thread.
pub struct StreamReply(Box<dyn FnOnce() -> serde_json::Result<Vec<u8>> + Send>);

impl StreamReply {
    pub(crate) fn response<T: Serialize + Send + 'static>(reply: T) -> Self {
        Self(Box::new(move || frame::encode(&Outcome::Response(reply))))
    }

    pub fn encode(answer: Result<Self, ApiError>) -> serde_json::Result<Vec<u8>> {
        match answer {
            Ok(Self(encode)) => encode(),
            Err(error) => frame::encode(&Outcome::<()>::Error(error)),
        }
    }
}

/// On a shared stream the reader has to recognize every response before it can hand it to the caller. Generate
/// conversions from the wire enum itself. Brackets leave a conversion
/// to the type that owns it.
macro_rules! shared_responses {
    ($wire:ident, $reply:ident;
        $($(#[$attr:meta])* $name:ident $([$other:ty])? $(($output:ty) $(=> |$value:ident| $records:expr)?)?,)*
    ) => {
        #[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
        #[serde(tag = "result", rename_all = "snake_case")]
        pub enum $wire {
            $($(#[$attr])* $name $(($output))? $(($other))?,)*
        }

        $($(
            impl $reply for $output {
                fn tagged(self) -> $wire {
                    $wire::$name(self)
                }

                fn read(response: $wire) -> Result<Self, $wire> {
                    let $wire::$name(value) = response else { return Err(response) };
                    Ok(value)
                }

                $(fn records(&self) -> Vec<$crate::model::Record> {
                    let $value = self;
                    $records
                })?
            }
        )?)*
    };
}

pub(crate) use shared_responses;

#[cfg(test)]
mod tests {
    use crate::client::agent::SessionCompact;
    use crate::client::comments::CommentAdd;
    use crate::client::subscriptions::{Subscribe, Subscribed};
    use crate::client::{ClientRequest, HubFrame, Request};
    use crate::model::DiffSide;
    use crate::rpc::{Retry, Route, Subscription};
    use crate::terminal::Typed;

    #[test]
    fn a_subscription_orders_its_acknowledgement_and_names_the_feed_item_separately() {
        fn check<R: Request<Reply = Subscribed> + Subscription<Item = HubFrame>>(request: R) {
            assert_eq!(request.into_request().route(), Route::Ordered);
        }
        check(Subscribe::default());
    }

    #[test]
    fn only_a_comment_with_a_request_id_can_be_replayed() {
        let mut request = CommentAdd {
            workspace_id: "w".into(),
            path: "example.rs".to_string(),
            side: DiffSide::New,
            line: 1,
            range: None,
            text: "review".to_string(),
            client_request_id: None,
        };
        let mut prepared = request.clone().into_request();
        assert_eq!(prepared.retry(), Retry::Never);
        prepared.prepare_retry(|| "once".to_string());
        prepared.prepare_retry(|| panic!("a retry replaced its ID"));
        request.client_request_id = Some("once".into());
        assert_eq!(prepared, request.clone().into_request());
        assert_eq!(request.into_request().retry(), Retry::Keyed { method: "comment_add", key: "once", scope: None });
        assert_eq!(ClientRequest::Unknown.retry(), Retry::Never);
    }

    #[test]
    fn the_same_message_id_in_another_chat_is_a_different_operation() {
        let compact = |id: &str| {
            SessionCompact { id: id.into(), client_msg_id: Some("msg".into()), keeping: None }.into_request()
        };
        assert_eq!(compact("a").retry(), Retry::Keyed { method: "session_compact", key: "msg", scope: Some("a") });
        assert_ne!(compact("a").retry(), compact("b").retry());
    }

    #[test]
    fn terminal_input_is_never_replayed() {
        let typed = Typed::Paste { text: "go".into() };
        let request = crate::client::terminals::TerminalTyped { id: "t".into(), typed };
        assert_eq!(request.into_request().retry(), Retry::Never);
    }
}
