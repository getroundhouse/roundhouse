//! A hidden command of the worker's own binary, rather than `gh auth git-credential`, so pushing doesn't need `gh`
//! installed.

use std::collections::HashMap;
use std::ffi::OsString;
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};

use protocol::worker::GithubCredential;

use super::files::ANSWER;

const UNREADABLE: &str =
    "Roundhouse couldn't read which GitHub account agents on this machine push as, so they push as nobody.";

/// The program and arguments, after which the helper is given the worker's directory of files, and then git's action.
/// The worker's own binary, whose hidden command runs [`answer_credential_request`].
#[derive(Clone, Debug)]
pub struct CredentialHelper {
    pub(super) program: PathBuf,
    pub(super) args: Vec<OsString>,
}

impl CredentialHelper {
    pub fn new(program: impl Into<PathBuf>, args: impl IntoIterator<Item = impl Into<OsString>>) -> Self {
        Self { program: program.into(), args: args.into_iter().map(Into::into).collect() }
    }

    pub(super) fn words(&self) -> Vec<OsString> {
        std::iter::once(self.program.clone().into_os_string()).chain(self.args.iter().cloned()).collect()
    }
}

/// For `get` of `https://github.com`, answers with the account the worker was given, whatever username the remote
/// names. For a block, says why on `said` and tells git to stop, so git asks no other helper and prompts for nothing.
/// Anything else is only acknowledged, since what's given is the worker's to change. *Unconfirmed:* telling git to
/// stop, with `quit=1`.
pub fn answer_credential_request(
    dir: &Path,
    action: &str,
    asked: impl BufRead,
    mut answer: impl Write,
    mut said: impl Write,
) -> io::Result<()> {
    if action != "get" {
        return Ok(());
    }
    let asked = request(asked)?;
    if asked.get("protocol").map(String::as_str) != Some("https")
        || asked.get("host").map(String::as_str) != Some("github.com")
    {
        return Ok(());
    }
    let reason = match given(dir) {
        Ok(None | Some(GithubCredential::MachineOwn)) => return Ok(()),
        Ok(Some(GithubCredential::Account(credential))) => {
            let (username, password) = (credential.username.as_str(), credential.token.as_str());
            // Git reads a line at a time, so a value with a line in it would answer what the hub never sent.
            if [username, password].iter().all(|value| !value.contains(['\n', '\0'])) {
                return write!(answer, "username={username}\npassword={password}\n");
            }
            UNREADABLE.to_string()
        }
        Ok(Some(GithubCredential::Blocked { reason })) => reason,
        Ok(Some(GithubCredential::Unknown)) | Err(_) => UNREADABLE.to_string(),
    };
    writeln!(said, "{reason}")?;
    writeln!(answer, "quit=1")
}

fn request(asked: impl BufRead) -> io::Result<HashMap<String, String>> {
    let mut fields = HashMap::new();
    for line in asked.lines() {
        let line = line?;
        if line.is_empty() {
            break;
        }
        if let Some((key, value)) = line.split_once('=') {
            fields.insert(key.to_string(), value.to_string());
        }
    }
    Ok(fields)
}

/// `None` once the worker's files have gone.
fn given(dir: &Path) -> io::Result<Option<GithubCredential>> {
    let bytes = match std::fs::read(dir.join(ANSWER)) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        read => read?,
    };
    serde_json::from_slice(&bytes).map(Some).map_err(io::Error::other)
}
