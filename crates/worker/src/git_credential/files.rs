use std::ffi::OsString;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

use process::Environment;
use protocol::model::GithubToken;
use protocol::worker::{GitCredential, GitIdentity, GithubCredential};

const DIR: &str = "git-credential";
const CONFIG: &str = "config";
/// The git config names it by this alone, which git reads as a file beside the config.
const IDENTITY: &str = "identity";
/// A file of its own, so the token isn't in git's config, where `git config --list` would print it. *Unconfirmed.*
pub(super) const ANSWER: &str = "credential.json";
const GH: &str = "gh";
const HOSTS: &str = "hosts.yml";

/// A block logs `gh` in with a token GitHub refuses, since `gh` goes on to the keychain's token when `hosts.yml` holds
/// none, as `gh` 2.103.3 does.
const BLOCKED_USER: &str = "blocked-by-roundhouse";
const BLOCKED_TOKEN: &str = "blocked-by-roundhouse";

/// `gh` takes any of these over its config directory.
const GH_TOKENS: [&str; 4] = ["GH_TOKEN", "GITHUB_TOKEN", "GH_ENTERPRISE_TOKEN", "GITHUB_ENTERPRISE_TOKEN"];

const SENT_TO: &str = "https://github.com/";

/// Sent over HTTPS, so a remote over SSH goes through the helper rather than push with the machine's key. Not
/// `ssh://github.com/` or one with a port, which git takes for others.
const GITHUB_OVER_SSH: [&str; 2] = ["git@github.com:", "ssh://git@github.com/"];

/// With a user and without, since git asks the helper for `https://github.com` whatever user an address names.
const GITHUB_OVER_HTTPS: [&str; 2] = ["https://github.com/", "https://*@github.com/"];

pub(super) enum Handed {
    Account(GitCredential),
    Blocked(String),
}

pub(super) struct Files {
    dir: PathBuf,
    helper: Vec<OsString>,
}

impl Files {
    pub(super) fn new(state_dir: &Path, helper: Vec<OsString>) -> Self {
        Self { dir: state_dir.join(DIR), helper }
    }

    /// Replaces any `GIT_CONFIG_*` the worker inherited. *Unconfirmed.*
    pub(super) fn environment(&self, machine: &Environment) -> Environment {
        GH_TOKENS
            .into_iter()
            .fold(machine.clone(), Environment::without)
            .with("GIT_CONFIG_COUNT", "1")
            .with("GIT_CONFIG_KEY_0", "include.path")
            .with("GIT_CONFIG_VALUE_0", self.dir.join(CONFIG))
            .with("GH_CONFIG_DIR", self.dir.join(GH))
    }

    /// The git config goes last, after the files it sends git to, and each is renamed over the last, so a process
    /// never reads part of one. Git passes over an include of a file that isn't there. None is synced, since the worker
    /// removes them all as it starts. *Unconfirmed:* not syncing.
    pub(super) fn write(&self, handed: &Handed) -> io::Result<()> {
        let gh = self.dir.join(GH);
        private_files::create_dir_all(&gh)?;
        let answer = match handed {
            Handed::Account(credential) => GithubCredential::Account(credential.clone()),
            Handed::Blocked(reason) => GithubCredential::Blocked { reason: reason.clone() },
        };
        replace(&self.dir.join(ANSWER), &serde_json::to_vec(&answer).map_err(io::Error::other)?)?;
        let identity = match handed {
            Handed::Account(credential) => {
                replace(&gh.join(HOSTS), hosts(credential).as_bytes())?;
                credential.identity.as_ref()
            }
            Handed::Blocked(_) => {
                let refused = GitCredential {
                    username: BLOCKED_USER.into(),
                    token: GithubToken::new(BLOCKED_TOKEN),
                    identity: None,
                };
                replace(&gh.join(HOSTS), hosts(&refused).as_bytes())?;
                None
            }
        };
        match identity {
            Some(identity) => replace(&self.dir.join(IDENTITY), &identity_config(identity))?,
            None => remove_file(&self.dir.join(IDENTITY))?,
        }
        replace(&self.dir.join(CONFIG), &self.config())
    }

    /// The git config first, so a process that reads it meanwhile goes on with the machine's own.
    pub(super) fn remove(&self) -> io::Result<()> {
        remove_file(&self.dir.join(CONFIG))?;
        match std::fs::remove_dir_all(&self.dir) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            removed => removed,
        }
    }

    /// Who commits are by is included only in a repository with a remote on github.com, since the helper is only for
    /// github.com. A git before 2.36 takes `hasconfig:remote.*.url` as false, so includes it nowhere.
    /// `docs/reference/git.md` has what git does with the condition. *Unconfirmed:* any remote counting, not only
    /// `origin`, and what a git before 2.36 does.
    fn config(&self) -> Vec<u8> {
        let words =
            self.helper.iter().map(|word| word.as_encoded_bytes()).chain([self.dir.as_os_str().as_encoded_bytes()]);
        let mut helper = b"!".to_vec();
        for (i, word) in words.enumerate() {
            if i > 0 {
                helper.push(b' ');
            }
            helper.extend(shell_quoted(word));
        }
        let mut config = b"# Rewritten by the Roundhouse worker whenever its hub sets the git credential.\n".to_vec();
        config.extend(b"[credential \"https://github.com\"]\n\thelper =\n\thelper = ");
        config.extend(config_quoted(&helper));
        config.extend(format!("\n[url \"{SENT_TO}\"]\n").as_bytes());
        for start in GITHUB_OVER_SSH {
            config.extend(format!("\tinsteadOf = {start}\n").as_bytes());
        }
        // git matches the address of each remote as its config has it, before any `insteadOf`, so each of GitHub's is
        // named. After how it starts, `*` takes the owner, since it takes no `/`, and `**` the rest, so
        // `git@github.com:**` alone would take only an address with no `/` in it.
        for start in GITHUB_OVER_HTTPS.into_iter().chain(GITHUB_OVER_SSH) {
            let include = format!("[includeIf \"hasconfig:remote.*.url:{start}*/**\"]\n\tpath = {IDENTITY}\n");
            config.extend(include.as_bytes());
        }
        config
    }
}

/// Included as the command's own config, so git takes it over the repository's and the person's own. Nothing else,
/// since git fails on a remote's address in a file it includes for `hasconfig:remote.*.url`, as git 2.54 does.
fn identity_config(identity: &GitIdentity) -> Vec<u8> {
    let mut config = b"# Rewritten by the Roundhouse worker whenever its hub sets the git credential.\n".to_vec();
    config.extend(b"[user]\n\tname = ");
    config.extend(config_quoted(identity.name.as_bytes()));
    config.extend(b"\n\temail = ");
    config.extend(config_quoted(identity.email.as_bytes()));
    config.push(b'\n');
    config
}

/// Each value is quoted as JSON is, which YAML reads the same. Its user is the username git gives GitHub, so for an
/// app's installation `gh` is logged in as `x-access-token`, and not as the app's bot. *Unconfirmed.*
fn hosts(credential: &GitCredential) -> String {
    let quoted = |text: &str| serde_json::Value::from(text).to_string();
    let (user, token) = (quoted(credential.username.as_str()), quoted(credential.token.as_str()));
    format!(
        "github.com:\n    users:\n        {user}:\n            oauth_token: {token}\n    git_protocol: https\n    \
         oauth_token: {token}\n    user: {user}\n"
    )
}

fn shell_quoted(word: &[u8]) -> Vec<u8> {
    let mut quoted = b"'".to_vec();
    for &byte in word {
        if byte == b'\'' {
            quoted.extend(b"'\\''");
        } else {
            quoted.push(byte);
        }
    }
    quoted.push(b'\'');
    quoted
}

fn config_quoted(value: &[u8]) -> Vec<u8> {
    let mut quoted = b"\"".to_vec();
    for &byte in value {
        match byte {
            b'"' | b'\\' => quoted.extend([b'\\', byte]),
            b'\n' => quoted.extend(b"\\n"),
            b'\t' => quoted.extend(b"\\t"),
            _ => quoted.push(byte),
        }
    }
    quoted.push(b'"');
    quoted
}

fn replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut partial = path.as_os_str().to_owned();
    partial.push(".partial");
    let partial = PathBuf::from(partial);
    private_files::file_options().write(true).create(true).truncate(true).open(&partial)?.write_all(bytes)?;
    std::fs::rename(&partial, path)
}

fn remove_file(path: &Path) -> io::Result<()> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        removed => removed,
    }
}
