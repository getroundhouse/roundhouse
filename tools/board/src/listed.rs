use std::path::PathBuf;

use crate::outline::Board;

/// One of the repo's boards, as the `boards` program's build finds it in `design/boards`.
#[derive(Clone, Copy, Debug)]
pub struct Listed {
    /// Its folder and file without `.rs`, such as `chats/something-went-wrong`, which it's drawn by.
    pub name: &'static str,
    /// Its file's text as the program was compiled from it, which the source check reads, so what's checked is what
    /// draws.
    pub source: &'static str,
    pub made: fn() -> Board,
}

impl Listed {
    /// Its file from the repository's root, which a refusal names.
    pub fn file(&self) -> PathBuf {
        PathBuf::from(format!("design/boards/{}.rs", self.name))
    }
}
