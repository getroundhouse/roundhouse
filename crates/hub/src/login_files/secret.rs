use std::io;

/// All it takes to use the login, so a type that's one keeps it out of logs.
pub(crate) trait LoginSecret: Sized {
    /// No other kind's, so tidying one kind's files never removes another's.
    const DIR: &'static str;

    /// Never empty, since an empty file holds none.
    fn to_bytes(&self) -> io::Result<Vec<u8>>;

    /// Fails for a file that says it's of a form this build knows, and that it can't read all the same, which is kept.
    fn from_bytes(bytes: Vec<u8>) -> io::Result<Stored<Self>>;
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Stored<S> {
    Secret(S),
    /// Only a newer build reads it, so it's kept for that build.
    Newer,
    /// Gone, empty, as a hub stopped part way through writing can leave it, or not a secret of the kind, so it's let go
    /// of as the hub starts.
    Nothing,
}

impl<S> Stored<S> {
    pub(crate) fn secret(self) -> Option<S> {
        match self {
            Stored::Secret(secret) => Some(secret),
            Stored::Newer | Stored::Nothing => None,
        }
    }
}
