#[derive(thiserror::Error, Debug)]
pub enum DialError {
    #[error(transparent)]
    Transport(#[from] connection_iroh::TransportError),
    #[error("the hub refused the worker: {0}")]
    Refused(String),
    #[error("the address file names the endpoint {named}, which isn't the hub the ticket names")]
    OtherHub { named: String },
}
