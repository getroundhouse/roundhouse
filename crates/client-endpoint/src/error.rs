use std::path::PathBuf;

#[derive(thiserror::Error, Debug)]
pub enum DialError {
    #[error("binding the endpoint: {0}")]
    Bind(String),
    #[error("that isn't a client's secret key")]
    NotAClientKey,
    #[error("the ticket names no hub iroh can read: {0}")]
    Ticket(String),
    #[error("dialing the hub: {0}")]
    Dial(String),
    #[error("the hub doesn't list this client's key, or has revoked it")]
    NotListed,
    #[error("reading or writing what's said before the client or worker protocol: {0}")]
    Said(String),
    #[error("the hub refused to pair this client: {0}")]
    Refused(String),
    #[error("reading or writing {path}: {why}")]
    AddressFile { path: PathBuf, why: String },
}
