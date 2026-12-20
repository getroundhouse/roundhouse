use std::path::PathBuf;

#[derive(thiserror::Error, Debug)]
pub enum EndpointError {
    #[error(transparent)]
    Transport(#[from] connection_iroh::TransportError),
    #[error("reading or writing {path}: {source}")]
    KeyFile { path: PathBuf, source: std::io::Error },
    #[error("{path} doesn't hold an endpoint's key")]
    NotAKey { path: PathBuf },
    #[error("the list of clients at {path}: {why}")]
    ClientList { path: PathBuf, why: String },
    #[error("the hub's endpoint is unavailable: {0}")]
    Unavailable(String),
}
