use std::path::PathBuf;

#[derive(thiserror::Error, Debug)]
pub enum DialError {
    #[error(transparent)]
    Dial(#[from] client_endpoint::DialError),
    #[error("reading or writing {path}: {source}")]
    KeyFile { path: PathBuf, source: std::io::Error },
    #[error("{path} doesn't hold an endpoint's key")]
    NotAKey { path: PathBuf },
    #[error("the hub refused the worker: {0}")]
    Refused(String),
    #[error("the list of clients at {path}: {why}")]
    ClientList { path: PathBuf, why: String },
    #[error("the address file names the endpoint {named}, which isn't the hub the ticket names")]
    OtherHub { named: String },
}
