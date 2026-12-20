use minicbor::{Decode, Encode};
use thiserror::Error;

pub type Result<T> = std::result::Result<T, Error>;

/// A missing response never establishes whether the remote operation committed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error, Encode, Decode)]
#[cbor(index_only)]
pub enum Error {
    #[n(1)]
    #[error("the deadline elapsed")]
    Timeout,
    #[n(2)]
    #[error("the peer disconnected")]
    Disconnected,
    #[n(3)]
    #[error("the peer does not support this operation")]
    Unsupported,
    #[n(4)]
    #[error("malformed message")]
    Malformed,
    #[n(5)]
    #[error("the request conflicts with existing state")]
    Conflict,
    #[n(6)]
    #[error("access refused")]
    Unauthorized,
    #[n(7)]
    #[error("the requested item expired")]
    Expired,
    #[n(8)]
    #[error("no capacity available")]
    Overloaded,
    #[n(9)]
    #[error("message exceeds the size limit")]
    TooLarge,
    #[n(10)]
    #[error("the service could not complete the exchange")]
    Internal,
    #[n(11)]
    #[error("the receiver needs a fresh baseline")]
    Lagged,
    #[n(12)]
    #[error("the original generation was lost")]
    GenerationLost,
    #[n(13)]
    #[error("the negotiated protocol changed")]
    Incompatible,
    #[n(14)]
    #[error("the requested resource is unavailable")]
    Unavailable,
}
