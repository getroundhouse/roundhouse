use std::fs;
use std::io;
use std::path::Path;

use protocol::paths::{DaemonFiles, daemon_file};

use super::{install_bundle, install_program};

/// How a build ships its daemon. Nothing in a bundle's files needs a Mac, so a test of what's done with one runs
/// wherever the plain program's does, where a bundle is only a folder.
#[derive(Clone, Copy, Debug)]
pub enum Shipped {
    Program,
    Bundle,
}

impl Shipped {
    pub const EACH: [Self; 2] = [Self::Program, Self::Bundle];

    /// Makes the daemon in `dir`, shipped this way, with a copy of the program at `source` as its program. A bundle is
    /// sealed, as [`install_bundle`] says.
    pub fn install(self, source: &Path, dir: &Path) -> io::Result<DaemonFiles> {
        match self {
            Self::Program => {
                let daemon = DaemonFiles::Program(dir.join(daemon_file()));
                fs::create_dir_all(dir)?;
                install_program(source, daemon.whole())?;
                Ok(daemon)
            }
            Self::Bundle => {
                let daemon = DaemonFiles::bundle_in(dir);
                install_bundle(source, daemon.whole(), &daemon.program())?;
                Ok(daemon)
            }
        }
    }
}
