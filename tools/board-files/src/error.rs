use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("couldn't read {}", .path.display())]
    Read {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error(
        "{} can't be a board: a board's folder and file are named in lower-case letters, digits and `-`, starting \
         with a letter, such as `chats/something-went-wrong.rs`",
        .path.display()
    )]
    Name { path: PathBuf },
}
