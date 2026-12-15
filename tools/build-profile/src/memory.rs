//! Cargo reports the largest process in the compilation. Linux samples tell us which process was large and how
//! much anonymous memory the entire build used at once.

use std::collections::HashMap;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

#[derive(Default)]
pub(crate) struct Samples {
    pub(crate) anonymous_bytes: u64,
    pub(crate) processes: HashMap<Crate, Peaks>,
}

#[derive(Debug, Default, Clone, Copy, Serialize, Deserialize)]
pub(crate) struct Peaks {
    #[serde(rename = "rustc")]
    pub(crate) rustc_bytes: Option<u64>,
    #[serde(rename = "mold")]
    pub(crate) mold_bytes: Option<u64>,
}

#[derive(Debug, Hash, PartialEq, Eq)]
pub(crate) struct Crate {
    pub(crate) package: String,
    pub(crate) name: String,
    pub(crate) test: bool,
}

impl Samples {
    pub(crate) fn record(&mut self, group: &Path, proc: &Path) -> Result<()> {
        let counters = fs::read_to_string(group.join("memory.stat")).context("reading cgroup memory.stat")?;
        let anon = field(&counters, "anon").context("no anonymous memory counter for the build cgroup")?;
        self.anonymous_bytes = self.anonymous_bytes.max(anon);

        let pids = fs::read_to_string(group.join("cgroup.procs")).context("listing processes in build cgroup")?;
        for pid in pids.lines() {
            let process = proc.join(pid);
            // Processes can exit or become zombies between any two reads. A missing sample leaves the column blank.
            let Ok(name) = fs::read_to_string(process.join("comm")) else { continue };
            let rustc = match name.trim() {
                "rustc" => true,
                "mold" | "ld.mold" => false,
                _ => continue,
            };
            let Ok(status) = fs::read_to_string(process.join("status")) else { continue };
            let Some(kib) = field(&status, "VmHWM:") else { continue };
            let Some(key) = compiler(proc, pid) else { continue };
            let peaks = self.processes.entry(key).or_default();
            let peak = if rustc { &mut peaks.rustc_bytes } else { &mut peaks.mold_bytes };
            *peak = (*peak).max(Some(kib * 1024));
        }
        Ok(())
    }

    pub(crate) fn validate(&self) -> Result<()> {
        ensure!(self.anonymous_bytes > 0, "no anonymous memory samples");
        ensure!(self.processes.values().any(|p| p.rustc_bytes.is_some()), "no compiler samples in build cgroup");
        Ok(())
    }
}

// Clang can pass mold a response file with no output name on the command line. Follow the parents to rustc.
fn compiler(proc: &Path, pid: &str) -> Option<Crate> {
    let mut process = proc.join(pid);
    loop {
        if fs::read_to_string(process.join("comm")).ok()?.trim() == "rustc" {
            let args = fs::read_to_string(process.join("cmdline")).ok()?;
            let mut names = args.split('\0').skip_while(|&arg| arg != "--crate-name");
            let name = names.nth(1)?.to_owned();
            let env = fs::read(process.join("environ")).ok()?;
            let package = env.split(|&b| b == 0).find_map(|entry| entry.strip_prefix(b"CARGO_PKG_NAME="))?;
            return Some(Crate {
                package: std::str::from_utf8(package).ok()?.to_owned(),
                name,
                test: args.split('\0').any(|arg| arg == "--test"),
            });
        }
        let status = fs::read_to_string(process.join("status")).ok()?;
        let parent = field(&status, "PPid:")?;
        if parent == 0 {
            return None;
        }
        process = proc.join(parent.to_string());
    }
}

fn field(text: &str, key: &str) -> Option<u64> {
    let line = text.lines().find(|line| line.split_whitespace().next() == Some(key))?;
    line.split_whitespace().nth(1)?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_linker_with_a_response_file_belongs_to_its_rustc_ancestor() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let root = folder.path();
        for (id, name) in [(1, "rustc"), (2, "clang"), (3, "ld.mold")] {
            let process = root.join(id.to_string());
            fs::create_dir(&process)?;
            fs::write(process.join("comm"), name)?;
            fs::write(process.join("status"), format!("PPid:\t{}\nVmHWM:\t{id}00 kB\n", id - 1))?;
        }
        fs::write(root.join("1/cmdline"), "rustc\0--crate-name\0ui\0--test\0")?;
        fs::write(root.join("1/environ"), "CARGO_PKG_NAME=app\0")?;
        fs::write(root.join("3/cmdline"), "ld.mold\0@linker-arguments\0")?;
        fs::write(root.join("memory.stat"), "file 4000\nanon 1234\n")?;
        fs::write(root.join("cgroup.procs"), "1\n2\n3\n4\n")?;

        let mut samples = Samples::default();
        samples.record(root, root)?;
        fs::write(root.join("memory.stat"), "anon 100\n")?;
        fs::write(root.join("3/status"), "VmHWM:\t1 kB\n")?;
        samples.record(root, root)?;

        samples.validate()?;
        assert_eq!(samples.anonymous_bytes, 1234);
        let peaks = samples.processes[&Crate { package: "app".into(), name: "ui".into(), test: true }];
        assert_eq!(peaks.rustc_bytes, Some(100 * 1024));
        assert_eq!(peaks.mold_bytes, Some(300 * 1024));
        Ok(())
    }
}
