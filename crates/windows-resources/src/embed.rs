use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::program::{Program, compile};
use crate::res::Unwritable;

#[derive(Debug, thiserror::Error)]
pub enum EmbedError {
    #[error("Cargo didn't set {0}")]
    Unset(&'static str),
    #[error("couldn't read {path}")]
    Read { path: PathBuf, source: io::Error },
    #[error("couldn't make {program}'s resources")]
    Unwritable { program: &'static str, source: Unwritable },
    #[error("couldn't write {path}")]
    Write { path: PathBuf, source: io::Error },
}

/// For a program's build script, which passes its environment as `var`: links the program's resources, with `icon`
/// if it has one, into it, when it's built for Windows with MSVC's ABI.
///
/// The build script tells Cargo it reads nothing else, with `cargo::rerun-if-changed=build.rs`. Otherwise Cargo runs
/// it again, and compiles the package's library again, for an edit to any file in the package.
pub fn embed(program: &Program, icon: Option<&Path>, var: impl Fn(&str) -> Option<String>) -> Result<(), EmbedError> {
    let cargo = |name: &'static str| var(name).ok_or(EmbedError::Unset(name));
    // MSVC's linker and LLVM's take a `.res` as it is. A build for `windows-gnu` links with GNU's ld, which isn't one
    // of them, so it goes without, rather than risk a program that doesn't link.
    if cargo("CARGO_CFG_TARGET_OS")? != "windows" || cargo("CARGO_CFG_TARGET_ENV")? != "msvc" {
        return Ok(());
    }
    let icon = icon.map(read).transpose()?;
    let res =
        compile(program, icon.as_deref()).map_err(|source| EmbedError::Unwritable { program: program.name, source })?;
    let path = Path::new(&cargo("OUT_DIR")?).join(format!("{}.res", program.name));
    fs::write(&path, res).map_err(|source| EmbedError::Write { path: path.clone(), source })?;
    println!("cargo::rustc-link-arg-bin={}={}", program.name, path.display());
    Ok(())
}

fn read(path: &Path) -> Result<Vec<u8>, EmbedError> {
    println!("cargo::rerun-if-changed={}", path.display());
    fs::read(path).map_err(|source| EmbedError::Read { path: path.to_owned(), source })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::program::HUB;

    #[test]
    fn only_a_build_for_msvcs_abi_on_windows_carries_resources() {
        let out = tempfile::tempdir().unwrap();
        let res = out.path().join("roundhoused.res");
        let build = |os: &'static str, abi: &'static str| {
            let out = out.path().to_str().unwrap().to_owned();
            move |name: &str| match name {
                "CARGO_CFG_TARGET_OS" => Some(os.to_owned()),
                "CARGO_CFG_TARGET_ENV" => Some(abi.to_owned()),
                "OUT_DIR" => Some(out.clone()),
                _ => None,
            }
        };

        for (os, abi) in [("macos", ""), ("linux", "gnu"), ("windows", "gnu")] {
            embed(&HUB, None, build(os, abi)).unwrap();
            assert!(!res.exists(), "{os} with {abi:?}");
        }
        embed(&HUB, None, build("windows", "msvc")).unwrap();

        assert_eq!(fs::read(&res).unwrap(), compile(&HUB, None).unwrap());
    }
}
