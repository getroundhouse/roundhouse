use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// A login shell that reads `.profile` in its `HOME` but not `/etc/profile`, where macOS's `path_helper` puts
/// `/usr/local/bin` and Homebrew's folder ahead of a test's stand-ins.
const LOGIN_SHELL: &str = r#"#!/bin/sh
[ -r "$HOME/.profile" ] && . "$HOME/.profile"
for arg do
  shift
  case "$arg" in -l|--login) ;; *) set -- "$@" "$arg" ;; esac
done
exec /bin/sh "$@"
"#;

pub fn login_shell() -> &'static Path {
    static SHELL: OnceLock<PathBuf> = OnceLock::new();
    SHELL.get_or_init(|| {
        let dir = super::kept("login-shell", make)
            .unwrap_or_else(|| panic!("couldn't keep a stand-in for a login shell beside the test binary"));
        dir.join("sh")
    })
}

fn make(dir: &Path) -> io::Result<()> {
    fs::create_dir(dir)?;
    super::write_program(&dir.join("sh"), LOGIN_SHELL)
}

// The stand-in is a shell script, which Windows can't run.
#[cfg(all(test, unix))]
mod tests {
    use std::process::Command;

    use super::*;

    #[test]
    fn it_reads_only_the_profile_in_its_home_and_runs_what_its_asked() {
        let home = tempfile::tempdir().unwrap();
        fs::write(home.path().join(".profile"), "export FROM_PROFILE=read\n").unwrap();

        let said = Command::new(login_shell())
            .args(["-i", "-l", "-c", "echo \"$FROM_PROFILE $PATH\""])
            .env_clear()
            .env("HOME", home.path())
            .env("PATH", "/usr/bin:/bin")
            .output()
            .unwrap();

        assert_eq!(String::from_utf8_lossy(&said.stdout), "read /usr/bin:/bin\n");
    }
}
