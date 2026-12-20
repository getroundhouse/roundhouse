use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Read as _};
use std::path::{Component, Path};

use flate2::read::GzDecoder;
use process::is_executable;
use protocol::checksum::Sha256;
use protocol::model::AgentKind;
use ring::digest::{Context, SHA256};

use super::release::{Package, executable};

pub(super) fn unpack(agent: AgentKind, download: &Path, stage: &Path) -> io::Result<()> {
    private_files::create_dir_all(stage)?;
    let program = stage.join(executable(agent));
    let mut input = File::open(download)?;
    match agent {
        AgentKind::Codex => extract(input, stage),
        AgentKind::Antigravity if !cfg!(windows) => {
            extract(input, stage)?;
            fs::rename(stage.join("antigravity"), program)
        }
        AgentKind::Claude | AgentKind::Antigravity => {
            let mut output = private_files::program_options().create_new(true).write(true).open(program)?;
            io::copy(&mut input, &mut output)?;
            Ok(())
        }
        AgentKind::Unknown => Err(io::Error::other("unknown agent")),
    }
}

/// Keep the package's layout, including helpers and their libraries. The publishers ship only files and directories.
fn extract(input: File, stage: &Path) -> io::Result<()> {
    let mut archive = tar::Archive::new(GzDecoder::new(input));
    for entry in archive.entries()? {
        let mut entry = entry?;
        let path = entry.path()?;
        if !path.components().all(|part| matches!(part, Component::Normal(_))) {
            return Err(io::Error::other("invalid path in the CLI package"));
        }
        let to = stage.join(path);
        let kind = entry.header().entry_type();
        if kind.is_dir() {
            private_files::create_dir_all(&to)?;
        } else if kind.is_file() {
            if let Some(parent) = to.parent() {
                private_files::create_dir_all(parent)?;
            }
            let mut options = if entry.header().mode()? & 0o111 == 0 {
                private_files::file_options()
            } else {
                private_files::program_options()
            };
            let mut file = options.write(true).create_new(true).open(to)?;
            io::copy(&mut entry, &mut file)?;
        } else {
            return Err(io::Error::other("unexpected entry in the CLI package"));
        }
    }
    Ok(())
}

pub(super) fn matches(agent: AgentKind, package: &Package, dir: &Path) -> io::Result<bool> {
    let program = dir.join(executable(agent));
    if !is_executable(&program) || dir.is_symlink() || program.is_symlink() {
        return Ok(false);
    }
    let actual = if agent == AgentKind::Codex {
        let host = format!("bin/codex-code-mode-host{}", std::env::consts::EXE_SUFFIX);
        if !is_executable(&dir.join(host)) {
            return Ok(false);
        }
        tree_digest(dir)?
    } else {
        digest(&program)?
    };
    Ok(actual == package.installed.unwrap_or(package.sha256))
}

/// The release tool checks the publisher's digest before unpacking into an empty temporary directory.
/// It can prepare a pin for another platform without executing any of its programs.
pub fn unpacked_digest(agent: AgentKind, archive: &Path, scratch: &Path) -> io::Result<Sha256> {
    extract(File::open(archive)?, scratch)?;
    match agent {
        AgentKind::Codex => tree_digest(scratch),
        AgentKind::Antigravity => digest(&scratch.join("antigravity")),
        AgentKind::Claude | AgentKind::Unknown => Err(io::Error::other("expected a CLI distributed as an archive")),
    }
}

/// Sorting the relative names makes this independent of the filesystem's order.
fn tree_digest(root: &Path) -> io::Result<Sha256> {
    let mut files = BTreeMap::new();
    let mut pending = vec![(root.to_owned(), String::new())];
    while let Some((dir, prefix)) = pending.pop() {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let name = format!("{prefix}{}", entry.file_name().to_string_lossy());
            let kind = entry.file_type()?;
            if kind.is_dir() {
                pending.push((entry.path(), format!("{name}/")));
            } else if kind.is_file() {
                files.insert(name, digest(&entry.path())?);
            } else {
                return Err(io::Error::other("unexpected entry in the installed CLI package"));
            }
        }
    }
    let mut hash = Context::new(&SHA256);
    for (path, sha256) in files {
        hash.update(path.as_bytes());
        hash.update(&[0]);
        hash.update(&sha256.bytes());
    }
    Ok(finish(hash))
}

fn digest(path: &Path) -> io::Result<Sha256> {
    let mut file = File::open(path)?;
    let mut hash = Context::new(&SHA256);
    let mut buffer = vec![0; 128 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            return Ok(finish(hash));
        }
        hash.update(&buffer[..read]);
    }
}

fn finish(hash: Context) -> Sha256 {
    let mut bytes = [0; 32];
    bytes.copy_from_slice(hash.finish().as_ref());
    bytes.into()
}
