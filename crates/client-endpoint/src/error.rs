use connection_iroh::TransportError;
use iroh::endpoint::ConnectionError;
use protocol::dialing::{NOT_LISTED, REVOKED};

#[derive(thiserror::Error, Debug)]
pub enum DialError {
    #[error(transparent)]
    Transport(#[from] TransportError),
    #[error("that isn't a client's secret key")]
    NotAClientKey,
    #[error("the hub doesn't list this client's key, or has revoked it")]
    NotListed,
    #[error("the hub refused to pair this client: {0}")]
    Refused(String),
}

/// Whether the hub closed the connection because it no longer lists this client's key.
#[must_use]
pub fn not_listed(error: &ConnectionError) -> bool {
    matches!(error, ConnectionError::ApplicationClosed(closed)
        if closed.error_code == NOT_LISTED.into() || closed.error_code == REVOKED.into())
}

/// [`DialError::NotListed`] if the hub closed the connection because it doesn't list the client's key, wherever in the
/// dial `error` has that as its cause.
pub(super) fn dial_error(error: &(dyn std::error::Error + 'static)) -> DialError {
    let mut cause = Some(error);
    while let Some(error) = cause {
        if error.downcast_ref::<ConnectionError>().is_some_and(not_listed) {
            return DialError::NotListed;
        }
        cause = error.source();
    }
    TransportError::Dial(error.to_string()).into()
}
