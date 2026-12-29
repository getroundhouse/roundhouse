use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};

use process::Program;
use protocol::model::AwsRegion;

use crate::replacing::replace;

const DIR: &str = "aws";
const CONFIG: &str = "config";
/// Empty, in place of the machine's, whose default profile AWS's tools take over the config's.
const CREDENTIALS: &str = "credentials";
/// Kept beside the config rather than in it, since a program's arguments are for anyone on the machine to read.
const HANDLE: &str = "handle";

pub(crate) const CONFIG_FILE: &str = "AWS_CONFIG_FILE";
pub(crate) const CREDENTIALS_FILE: &str = "AWS_SHARED_CREDENTIALS_FILE";
/// The first version of the SDK for Go and the second for JavaScript read no config without it.
pub(crate) const READS_CONFIG: &str = "AWS_SDK_LOAD_CONFIG";
/// With no valid credentials, an SDK goes on to the role of the EC2 instance it's on.
pub(crate) const NO_MACHINE_ROLE: &str = "AWS_EC2_METADATA_DISABLED";

#[derive(Clone)]
pub(super) struct Files {
    dir: PathBuf,
    helper: Vec<OsString>,
}

impl Files {
    pub(super) fn new(state_dir: &Path, helper: &Program) -> Self {
        Self { dir: state_dir.join(DIR), helper: helper.words() }
    }

    pub(super) fn config(&self) -> PathBuf {
        self.dir.join(CONFIG)
    }

    pub(super) fn credentials(&self) -> PathBuf {
        self.dir.join(CREDENTIALS)
    }

    /// The config goes last, after what it leads to.
    pub(super) fn write(&self, region: &AwsRegion, handle: &str) -> io::Result<()> {
        let command = self.command()?;
        private_files::create_dir_all(&self.dir)?;
        replace(&self.dir.join(HANDLE), handle.as_bytes(), None)?;
        replace(&self.credentials(), b"", None)?;
        let region = region.as_str();
        let config = format!(
            "# Rewritten by the Roundhouse worker whenever its project's AWS role changes.\n\
             [default]\nregion = {region}\ncredential_process = {command}\n"
        );
        replace(&self.config(), config.as_bytes(), None)
    }

    pub(super) fn remove(&self) -> io::Result<()> {
        match std::fs::remove_dir_all(&self.dir) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            removed => removed,
        }
    }

    fn command(&self) -> io::Result<String> {
        let words = self.helper.iter().map(OsString::as_os_str).chain([self.dir.as_os_str()]);
        let quoted = words.map(|word| word.to_str().and_then(quoted)).collect::<Option<Vec<_>>>();
        let unusable = || io::Error::other("AWS's tools can't run a program from a folder with that name");
        quoted.map(|words| words.join(" ")).ok_or_else(unusable)
    }
}

pub(super) fn handle(dir: &Path) -> io::Result<String> {
    std::fs::read_to_string(dir.join(HANDLE))
}

/// Each of AWS's tools takes the command apart in its own way, and they agree only on these characters, with a word
/// that has a space in double quotes. `docs/reference/aws.md` has where AWS says so.
fn quoted(word: &str) -> Option<String> {
    // Windows paths have a drive's colon, and a tilde in the short form of a long name.
    let windows = |b: u8| cfg!(windows) && b":~".contains(&b);
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"-_./\\ ".contains(&b) || windows(b);
    if word.is_empty() || !word.bytes().all(plain) {
        return None;
    }
    Some(if word.contains(' ') { format!("\"{word}\"") } else { word.to_owned() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_is_quoted_only_for_a_space_and_refused_for_what_tools_read_differently() {
        assert_eq!(quoted("/opt/roundhoused").as_deref(), Some("/opt/roundhoused"));
        assert_eq!(quoted("/Users/ada/Application Support/w").as_deref(), Some("\"/Users/ada/Application Support/w\""));
        for unusable in ["", "/a/$HOME", "/a/\"b", "/a/'b'", "/a/`b`", "/a\nb", "/a/é"] {
            assert_eq!(quoted(unusable), None, "{unusable}");
        }
    }
}
