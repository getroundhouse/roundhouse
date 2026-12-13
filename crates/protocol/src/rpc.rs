//! Every call names its reply once. The reader uses that type directly on a dedicated stream. A shared stream
//! has to identify the reply before the caller sees it, so it carries a tagged response.
//!
//! Each direction has a `#[protocol]` trait. Its methods give both the Rust type a caller receives
//! and the only type the handler's `reply` function accepts. The method name is the name on the wire.
//!
//! Add a method to the [client](crate::client::ClientRequest), [worker](crate::worker::WorkerRequest),
//! [worker asks](crate::worker::WorkerAsk) or [provider](crate::provider::ProviderRequest) declaration.
//! Each `#[call(stream = independent)]` names a stream.
//! Use `control` for the shared stream, `independent` for a stream per call and `transfer` for large bodies.
//! Add `unit` for a fieldless input until the last JSON protocol goes.
//! `#[subscription(stream = control, ack = Subscribed)]` gives the reply to the change. The return type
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
//! use protocol::client::comments::Comments;
//! use protocol::client::{ClientRequest, Incoming};
//! use protocol::rpc::StreamReply;
//!
//! let request: ClientRequest =
//!     protocol::frame::decode(br#"{"method":"comment_list","workspace_id":"w"}"#)?;
//! let Incoming::CommentList(asked, reply) = request.dispatch::<StreamReply>() else {
//!     unreachable!()
//! };
//! assert_eq!(asked.workspace_id.as_str(), "w");
//! let answer = reply(Comments { comments: Vec::new() });
//! assert_eq!(StreamReply::encode(Ok(answer))?, b"{\"response\":{\"comments\":[]}}\n");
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
//!     if let Incoming::CommentList(_, reply) = request.dispatch::<StreamReply>() {
//!         reply(());
//!     }
//! }
//! ```

use serde::Serialize;

use crate::client::{ApiError, Outcome};
use crate::frame;
/// Which requests can overtake one another. On a shared byte stream all three use the same framing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    /// Must be read in order, or works before hello.
    Ordered,
    /// Eligible for a bidirectional stream. A caller queueing requests in order can still use control.
    Call,
    /// As for a call, with lower priority for large bodies.
    Transfer,
}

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
/// conversions from the wire enum itself. Brackets leave a conversion such as the worker's three delivery outcomes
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
    use crate::client::comments::CommentList;
    use crate::client::subscriptions::{Subscribe, Subscribed};
    use crate::client::{HubFrame, Request};
    use crate::rpc::{Route, Subscription};
    use crate::worker::{FileReadRange, Request as _};

    #[test]
    fn a_subscription_orders_its_acknowledgement_and_names_the_feed_item_separately() {
        fn check<R: Request<Reply = Subscribed> + Subscription<Item = HubFrame>>(request: R) {
            assert_eq!(request.into_request().route(), Route::Ordered);
        }
        check(Subscribe::default());
    }

    #[test]
    fn independent_calls_and_transfers_keep_their_priorities() {
        let list = CommentList { workspace_id: "w".into() };
        let range = FileReadRange { path: "repo".into(), file: "file".into(), start: 0, length: 1 };
        assert_eq!(list.into_request().route(), Route::Call);
        assert_eq!(range.into_request().route(), Route::Transfer);
    }

    #[test]
    fn a_lost_child_worktree_reply_must_also_close_the_link() {
        use crate::worker::{AddChildWorktree, ChildBranch, RepoSource};

        let add = AddChildWorktree {
            source: RepoSource::Checkout { path: "repo".into() },
            own: "parent".into(),
            path: ".children/parent/topic".into(),
            on: ChildBranch::Existing { branch: "topic".into() },
        };
        assert_eq!(add.into_request().route(), Route::Ordered);
    }
}
