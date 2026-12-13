#[derive(thiserror::Error, Debug)]
pub enum DialError {
    #[error(transparent)]
    Transport(#[from] connection_iroh::TransportError),
    #[error("that isn't a client's secret key")]
    NotAClientKey,
    #[error("the hub doesn't list this client's key, or has revoked it")]
    NotListed,
    #[error("the hub refused to pair this client: {0}")]
    Refused(String),
}
