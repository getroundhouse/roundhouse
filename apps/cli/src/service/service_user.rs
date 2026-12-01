use std::path::PathBuf;
use std::process::Command;

pub(crate) struct ServiceUser {
    pub(crate) name: String,
    ids: Ids,
    pub(crate) home: PathBuf,
    pub(crate) shell: Option<String>,
}

#[cfg(unix)]
struct Ids {
    uid: u32,
    gid: u32,
}

#[cfg(windows)]
enum Ids {}

#[cfg(unix)]
impl ServiceUser {
    pub(crate) fn named(name: &str) -> anyhow::Result<Self> {
        let found = process::OsUser::named(name)?;
        let user = found.ok_or_else(|| anyhow::anyhow!("this machine has no user called {name}"))?;
        let home = user.home.ok_or_else(|| anyhow::anyhow!("{name} has no home directory"))?;
        let ids = Ids { uid: user.uid, gid: user.gid };
        Ok(Self { name: name.to_owned(), ids, home, shell: user.shell })
    }

    pub(crate) fn runs(&self, command: &mut Command) {
        use std::os::unix::process::CommandExt as _;

        command.uid(self.ids.uid).gid(self.ids.gid);
    }
}

#[cfg(windows)]
impl ServiceUser {
    pub(crate) fn named(_name: &str) -> anyhow::Result<Self> {
        anyhow::bail!("installing a hub as a service isn't built on Windows yet")
    }

    pub(crate) fn runs(&self, _command: &mut Command) {
        match self.ids {}
    }
}

#[cfg(unix)]
pub(crate) fn is_administrator() -> bool {
    // SAFETY: geteuid takes nothing and can't fail.
    unsafe { libc::geteuid() == 0 }
}

#[cfg(windows)]
pub(crate) fn is_administrator() -> bool {
    false
}
