//! The programs in `tools/stand-ins/` that tests run in place of others.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use super::workspace_build::{keep, once_per_run, workspace_build};

/// A program in `tools/stand-ins/` that a test runs in place of another.
pub struct Example {
    name: &'static str,
    folder: OnceLock<PathBuf>,
}

impl Example {
    pub const fn new(name: &'static str) -> Self {
        Self { name, folder: OnceLock::new() }
    }

    /// Under nextest it's built with every other stand-in, as [`stand_ins`] says. Under `cargo test` a test binary's
    /// tests share a process, which builds only this one, so a run of a few packages' tests, as Windows CI's is, doesn't
    /// build the hub for a stand-in that's only a few lines.
    pub fn path(&self) -> PathBuf {
        let folder = if std::env::var_os("NEXTEST_RUN_ID").is_some() {
            stand_ins()
        } else {
            self.folder.get_or_init(|| build(self.name, &[self.name.to_string()]))
        };
        let path = folder.join(format!("{}{}", self.name, std::env::consts::EXE_SUFFIX));
        assert!(path.is_file(), "{} isn't an example in tools/stand-ins", self.name);
        path
    }
}

/// The folder Cargo built every program in `tools/stand-ins/` in. nextest runs each test in a separate process, and
/// each stand-in built alone would take a cargo call, which checks the whole workspace and holds Cargo's build folder
/// as it does. That takes seconds under a run's load, and a test waits out every call ahead of the one for its
/// stand-in, so a run builds them all in one.
pub fn stand_ins() -> &'static Path {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let tools = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/stand-ins");
        let names = names(&tools).unwrap_or_else(|e| panic!("couldn't list the examples in {}: {e}", tools.display()));
        build("stand-ins", &names)
    })
}

/// Builds `names` once per run, and answers the folder Cargo says it built them in, kept in the workspace's
/// `target/tmp`, since Cargo sets `CARGO_TARGET_TMPDIR` only for a package's tests in `tests/`.
fn build(run: &str, names: &[String]) -> PathBuf {
    let failed = |doing: &str, e: &dyn std::fmt::Display| -> ! { panic!("couldn't {doing} for {run}: {e}") };
    let release = built_for_release();
    let run = if release { format!("{run}-release") } else { run.to_string() };
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp");
    let said = dir.join(format!("{run}.dir"));
    once_per_run(&dir, &run, || {
        let mut build = workspace_build();
        build.args(["--locked", "--message-format=json-render-diagnostics"]);
        if release {
            build.arg("--release");
        }
        for name in names {
            build.args(["--example", name.as_str()]);
        }
        let output = build.output().unwrap_or_else(|e| failed("run cargo", &e));
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        let folder = (output.stdout.split(|&byte| byte == b'\n'))
            .filter_map(|line| serde_json::from_slice::<serde_json::Value>(line).ok())
            .filter(|message| message["reason"] == "compiler-artifact")
            .filter(|message| names.iter().any(|name| message["target"]["name"] == name.as_str()))
            .find_map(|message| Some(PathBuf::from(message["executable"].as_str()?).parent()?.to_path_buf()))
            .unwrap_or_else(|| failed("find where Cargo built them", &"it didn't say"));
        keep(&said, folder.as_os_str().as_encoded_bytes()).unwrap_or_else(|e| failed("keep where", &e));
    });
    PathBuf::from(fs::read_to_string(&said).unwrap_or_else(|e| failed("read where", &e)))
}

/// Each package's examples, as Cargo finds them: `examples/<name>.rs`, or `examples/<name>/main.rs`.
fn names(stand_ins: &Path) -> std::io::Result<Vec<String>> {
    let mut names = Vec::new();
    for package in fs::read_dir(stand_ins)? {
        let Ok(examples) = fs::read_dir(package?.path().join("examples")) else { continue };
        for example in examples {
            let path = example?.path();
            let name = if path.join("main.rs").is_file() {
                path.file_name()
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                path.file_stem()
            } else {
                None
            };
            names.extend(name.and_then(|name| name.to_str()).map(str::to_string));
        }
    }
    names.sort();
    Ok(names)
}

/// Whether the test running is in Cargo's `release` folder, as `target/release/deps/<test>` is, so the programs it
/// runs are built as it was.
fn built_for_release() -> bool {
    let exe = std::env::current_exe().unwrap_or_else(|e| panic!("couldn't find the running test's program: {e}"));
    exe.parent().and_then(Path::parent).and_then(Path::file_name).is_some_and(|profile| profile == "release")
}
