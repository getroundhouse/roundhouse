use crate::icon::add_icon;
use crate::res::{Kind, Unwritable, add};
use crate::version_info::version_info;

pub(crate) const PRODUCT: &str = "Roundhouse";
/// The version resource's number, which is the one Windows reads.
const VERSION: u16 = 1;

/// One of the programs Windows releases ship, which `BINARIES` in `tools/build.sh` lists.
#[derive(Clone, Copy, Debug)]
pub struct Program {
    /// As Cargo names the binary, which is its file's name without `.exe`.
    pub(crate) name: &'static str,
    /// What Windows calls it, rather than its file's name.
    pub(crate) description: &'static str,
}

pub const DESKTOP: Program = Program { name: "roundhouse-desktop", description: PRODUCT };
/// Named as the hub's program is on a Mac, `Roundhouse Hub.app`.
pub const HUB: Program = Program { name: "roundhoused", description: "Roundhouse Hub" };
pub const WORKER: Program = Program { name: "roundhouse-worker", description: "Roundhouse Worker" };
pub const COMMAND_LINE: Program = Program { name: "roundhouse", description: "Roundhouse command line" };

/// The `.res` that `rc.exe` compiles from `LANGUAGE 0, 0`, then `1 ICON` for `icon` if there's one, then
/// `1 VERSIONINFO` with the program's names.
pub(crate) fn compile(program: &Program, icon: Option<&[u8]>) -> Result<Vec<u8>, Unwritable> {
    let mut res = Vec::new();
    add(&mut res, Kind::Empty, 0, &[])?;
    if let Some(icon) = icon {
        add_icon(&mut res, icon)?;
    }
    add(&mut res, Kind::Version, VERSION, &version_info(program)?)?;
    Ok(res)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each `.rc` in `fixtures/`, compiled by the Windows SDK's `rc.exe` as `rc /fo hub.res hub.rc`. The desktop
    /// app's has a 1-pixel icon in place of the app's, which the icon's own tests cover.
    #[test]
    fn each_program_compiles_as_rc_exe_compiles_its_rc() {
        let icon = include_bytes!("../fixtures/one-pixel.ico");
        for (program, icon, res) in [
            (DESKTOP, Some(&icon[..]), &include_bytes!("../fixtures/desktop.res")[..]),
            (HUB, None, include_bytes!("../fixtures/hub.res")),
            (COMMAND_LINE, None, include_bytes!("../fixtures/command-line.res")),
        ] {
            assert_eq!(compile(&program, icon).unwrap(), res, "{}", program.name);
        }
    }
}
