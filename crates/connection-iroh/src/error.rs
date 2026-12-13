use std::path::PathBuf;

#[derive(thiserror::Error, Debug)]
pub enum TransportError {
    #[error("binding the endpoint: {0}")]
    Bind(String),
    #[error("the ticket names no hub iroh can read: {0}")]
    Ticket(String),
    #[error("dialing the hub: {0}")]
    Dial(String),
    #[error("reading or writing what's said before the client or worker protocol: {0}")]
    Said(String),
    #[error("reading or writing {path}: {why}")]
    AddressFile { path: PathBuf, why: String },
}
