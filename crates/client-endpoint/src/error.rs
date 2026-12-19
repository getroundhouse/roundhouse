use connection_iroh::{ConnectionError, DialError as IrohDialError, TransportError, TransportErrorCode};
use protocol::dialing::{NOT_LISTED, REVOKED};

#[derive(thiserror::Error, Debug)]
pub enum DialError {
    #[error(transparent)]
    Transport(#[from] TransportError),
    #[error("that isn't a client's secret key")]
    NotAClientKey,
    #[error("the hub doesn't list this client's key, or has revoked it")]
    NotListed,
    #[error("the hub and client have no application protocol in common")]
    NoSharedProtocol,
    #[error("the hub refused to pair this client: {0}")]
    Refused(String),
}

/// Whether the hub closed the connection because it no longer lists this client's key.
#[must_use]
pub fn not_listed(error: &ConnectionError) -> bool {
    matches!(error, ConnectionError::ApplicationClosed(closed)
        if closed.error_code == NOT_LISTED.into() || closed.error_code == REVOKED.into())
}

/// Preserve refusals that require different action from a failed dial.
pub(super) fn dial_error(error: &(dyn std::error::Error + 'static)) -> DialError {
    // QUIC carries the TLS no_application_protocol alert as a transport code.
    const NO_APPLICATION_PROTOCOL: u8 = 120;
    let mut cause = Some(error);
    while let Some(error) = cause {
        if let Some(connection) = error.downcast_ref::<ConnectionError>() {
            if not_listed(connection) {
                return DialError::NotListed;
            }
            if matches!(connection, ConnectionError::ConnectionClosed(close)
                if close.error_code == TransportErrorCode::crypto(NO_APPLICATION_PROTOCOL))
            {
                return DialError::NoSharedProtocol;
            }
        }
        cause = error.source();
    }
    TransportError::Dial(error.to_string()).into()
}

pub(super) fn iroh_dial_error(error: IrohDialError) -> DialError {
    match error {
        IrohDialError::Bind(bind) => bind.into(),
        IrohDialError::Closed
        | IrohDialError::Stopped(_)
        | IrohDialError::TimedOut(_)
        | IrohDialError::Transport(_) => TransportError::Dial(error.to_string()).into(),
        IrohDialError::Connect(_) | IrohDialError::Connecting(_) => dial_error(&error),
    }
}
