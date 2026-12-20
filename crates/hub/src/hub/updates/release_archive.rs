//! The archive of a release's hub, as a test makes one.

use std::path::Path;

use flate2::write::GzEncoder;
use process::testing::Shipped;
use protocol::paths::{cli_file, daemon_file, worker_file};
use tar::EntryType;

pub(super) struct ReleaseArchive {
    tar: tar::Builder<GzEncoder<Vec<u8>>>,
}

impl ReleaseArchive {
    pub(super) fn new() -> Self {
        Self { tar: tar::Builder::new(GzEncoder::new(Vec::new(), flate2::Compression::fast())) }
    }

    pub(super) fn program(self, path: &str, holds: &[u8]) -> Self {
        self.entry(path, EntryType::Regular, 0o755, holds)
    }

    pub(super) fn file(self, path: &str, holds: &[u8]) -> Self {
        self.entry(path, EntryType::Regular, 0o644, holds)
    }

    pub(super) fn link(self, path: &str) -> Self {
        self.entry(path, EntryType::Symlink, 0o755, b"")
    }

    /// Everything in the folder at `from`, under the name it has there.
    pub(super) fn folder(mut self, from: &Path) -> Self {
        self.tar.append_dir_all(from.file_name().unwrap(), from).unwrap();
        self
    }

    pub(super) fn bytes(self) -> Vec<u8> {
        self.tar.into_inner().unwrap().finish().unwrap()
    }

    /// The path goes in as it's spelled, since the builder's own way of setting one refuses the `..` a test puts there.
    fn entry(mut self, path: &str, kind: EntryType, mode: u32, holds: &[u8]) -> Self {
        let mut header = tar::Header::new_gnu();
        header.as_old_mut().name[..path.len()].copy_from_slice(path.as_bytes());
        header.set_entry_type(kind);
        if kind == EntryType::Symlink {
            header.set_link_name(cli_file()).unwrap();
        }
        header.set_mode(mode);
        header.set_size(holds.len() as u64);
        header.set_cksum();
        self.tar.append(&header, holds).unwrap();
        self
    }
}

/// Only a Mac takes its daemon from a bundle.
pub(super) const TAKEN_HERE: &[Shipped] =
    if cfg!(target_os = "macos") { &[Shipped::Program, Shipped::Bundle] } else { &[Shipped::Program] };

/// The command line writes `placed` when asked to place its build.
pub(super) fn archive(shipped: Shipped, hub: &str, worker: &str, placed: &Path) -> Vec<u8> {
    let daemon = format!("#!/bin/sh\necho 'roundhoused {hub}'\n");
    let worker = format!("#!/bin/sh\necho 'roundhouse-worker {worker}'\n");
    let cli = format!("#!/bin/sh\n[ \"$1 $2\" = 'hub place' ] && echo placed > '{}'\n", placed.display());
    let archive = ReleaseArchive::new().program(&cli_file(), cli.as_bytes());
    match shipped {
        Shipped::Program => {
            archive.program(&daemon_file(), daemon.as_bytes()).program(&worker_file(), worker.as_bytes()).bytes()
        }
        Shipped::Bundle => {
            let dir = tempfile::tempdir().unwrap();
            let hub_script = dir.path().join("daemon");
            let worker_script = dir.path().join("worker");
            std::fs::write(&hub_script, daemon).unwrap();
            std::fs::write(&worker_script, worker).unwrap();
            let bundle = shipped.install_pair(&hub_script, &worker_script, &dir.path().join("release")).unwrap();
            archive.folder(bundle.whole()).bytes()
        }
    }
}
