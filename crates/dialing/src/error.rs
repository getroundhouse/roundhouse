use std::path::PathBuf;

#[derive(thiserror::Error, Debug)]
pub enum DialError {
    #[error("reading or writing {path}: {source}")]
    KeyFile { path: PathBuf, source: std::io::Error },
    #[error("{path} doesn't hold an endpoint's key")]
    NotAKey { path: PathBuf },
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
    #[error("reading or writing what's said before the worker protocol: {0}")]
    Said(String),
    #[error("the hub refused the worker: {0}")]
    Refused(String),
    #[error("reading or writing {path}: {why}")]
    AddressFile { path: PathBuf, why: String },
    #[error("the list of clients at {path}: {why}")]
    ClientList { path: PathBuf, why: String },
    #[error("the address file names the endpoint {named}, which isn't the hub the ticket names")]
    OtherHub { named: String },
}
