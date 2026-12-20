//! What the daemon's role is given after `--`: where the program goes, the program, its `arg0`, and then its
//! arguments. [`asking`] writes it and [`read`] reads it. A worker can find a newer build of the daemon at the path
//! it started from, as a sandbox's is replaced while its worker runs, so one build reads what another wrote. A new
//! place can be added, but what's here can't change.

use std::ffi::{OsStr, OsString};
use std::path::Path;

use crate::STARTS_IN_A_SESSION;

/// Where the role puts the program it runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Place {
    /// On the PTY that's its stdin, which becomes the new session's controlling terminal.
    OnPty,
    /// In a new session with no controlling terminal, detached from whatever started it.
    Detached,
}

impl Place {
    const ALL: [Self; 2] = [Self::OnPty, Self::Detached];

    fn name(self) -> &'static str {
        match self {
            Self::OnPty => "on-pty",
            Self::Detached => "detached",
        }
    }
}

/// The arguments that start the role on `program`, the role's name and `--` first, which go before the program's
/// arguments.
pub(super) fn asking<'a>(place: Place, program: &'a Path, arg0: &'a OsStr) -> [&'a OsStr; 5] {
    [OsStr::new(STARTS_IN_A_SESSION), OsStr::new("--"), OsStr::new(place.name()), program.as_os_str(), arg0]
}

pub(super) struct Asked<'a> {
    pub(super) place: Place,
    pub(super) program: &'a Path,
    pub(super) arg0: &'a OsStr,
    pub(super) args: &'a [OsString],
}

/// What the role was asked, from its arguments after `--`, or `None` if they aren't as [`asking`] writes them.
pub(super) fn read(asked: &[OsString]) -> Option<Asked<'_>> {
    let [place, program, named, rest @ ..] = asked else { return None };
    let place = Place::ALL.into_iter().find(|known| place == known.name())?;
    Some(Asked { place, program: Path::new(program), arg0: named, args: rest })
}
