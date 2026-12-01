use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

const PACKAGES_OWN_PREFIXES: [&str; 3] = ["CARGO_PKG_", "CARGO_MANIFEST_", "CARGO_BIN_"];

const PACKAGES_OWN: [&str; 4] = ["CARGO_CRATE_NAME", "CARGO_PRIMARY_PACKAGE", "CARGO_TARGET_TMPDIR", "OUT_DIR"];

/// A `cargo build --workspace`, without what Cargo set for the test's own package, such as `CARGO_MANIFEST_DIR`, which
/// the build that made the test didn't have. A build script that watches one, as ring's does, would otherwise rebuild
/// its crate in every run.
pub fn workspace_build() -> Command {
    let mut build = Command::new(env!("CARGO"));
    build.args(["build", "--workspace"]);
    for (name, _) in std::env::vars_os() {
        if name.to_str().is_some_and(is_set_for_the_package) {
            build.env_remove(name);
        }
    }
    build
}

/// nextest starts a process for each test, so a `OnceLock` alone would run cargo for every test. Under `cargo test`,
/// the caller's `OnceLock` builds once per process.
pub fn once_per_run(dir: &Path, name: &str, build: impl FnOnce()) {
    let failed = |doing: &str, e: std::io::Error| -> ! { panic!("couldn't {doing} in {}: {e}", dir.display()) };
    std::fs::create_dir_all(dir).unwrap_or_else(|e| failed("make it", e));
    let Ok(run) = std::env::var("NEXTEST_RUN_ID") else { return build() };
    let lock = File::create(dir.join(format!("{name}.lock"))).unwrap_or_else(|e| failed("make the lock", e));
    lock.lock().unwrap_or_else(|e| failed("take the lock", e));
    let last_run = dir.join(format!("{name}.run"));
    if std::fs::read_to_string(&last_run).is_ok_and(|last| last == run) {
        return;
    }
    build();
    std::fs::write(last_run, run).unwrap_or_else(|e| failed("say which run built it", e));
}

/// The folder Cargo says it built `examples` in, since where Cargo puts a build isn't something it promises.
pub fn the_examples(dir: &Path, name: &str, examples: &[&str]) -> PathBuf {
    let failed = |doing: &str, e: &dyn std::fmt::Display| -> ! { panic!("couldn't {doing}: {e}") };
    let said = dir.join(format!("{name}.dir"));
    once_per_run(dir, name, || {
        let mut build = workspace_build();
        build.arg("--message-format=json-render-diagnostics");
        for example in examples {
            build.args(["--example", example]);
        }
        let output = build.output().unwrap_or_else(|e| failed("run cargo", &e));
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        let folder = (output.stdout.split(|&byte| byte == b'\n'))
            .filter_map(|line| serde_json::from_slice::<serde_json::Value>(line).ok())
            .filter(|message| message["reason"] == "compiler-artifact")
            .filter(|message| examples.iter().any(|example| message["target"]["name"] == *example))
            .find_map(|message| Some(PathBuf::from(message["executable"].as_str()?).parent()?.to_path_buf()))
            .unwrap_or_else(|| failed("find where Cargo built the examples", &"it didn't say"));
        keep(&said, folder.as_os_str().as_encoded_bytes()).unwrap_or_else(|e| failed("keep the folder", &e));
    });
    PathBuf::from(std::fs::read_to_string(&said).unwrap_or_else(|e| failed("read the folder", &e)))
}

/// Written beside `said` and renamed over it, since under `cargo test` another test can read it as this one writes it.
pub(super) fn keep(said: &Path, contents: &[u8]) -> std::io::Result<()> {
    // The tests of a binary keep the same file at once.
    static CALLS: AtomicU64 = AtomicU64::new(0);
    let call = CALLS.fetch_add(1, Ordering::Relaxed);
    let beside = said.with_extension(format!("{}-{call}.writing", std::process::id()));
    std::fs::write(&beside, contents)?;
    std::fs::rename(&beside, said).inspect_err(|_| {
        let _ = std::fs::remove_file(&beside);
    })
}

fn is_set_for_the_package(name: &str) -> bool {
    PACKAGES_OWN_PREFIXES.iter().any(|prefix| name.starts_with(prefix)) || PACKAGES_OWN.contains(&name)
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;

    use super::*;

    #[test]
    fn a_workspace_build_leaves_out_what_cargo_set_for_the_tests_package_and_keeps_the_rest() {
        assert!(std::env::var_os("CARGO_MANIFEST_DIR").is_some(), "Cargo sets it for a test");
        assert!(std::env::var_os("CARGO").is_some(), "Cargo sets it for a test");

        let build = workspace_build();

        let left_out: Vec<&OsStr> =
            build.get_envs().filter(|(_, value)| value.is_none()).map(|(name, _)| name).collect();
        assert!(left_out.contains(&OsStr::new("CARGO_MANIFEST_DIR")), "{left_out:?}");
        assert!(!left_out.contains(&OsStr::new("CARGO")), "{left_out:?}");
        assert_eq!(build.get_envs().filter(|(_, value)| value.is_some()).count(), 0, "it sets nothing");
        assert_eq!(build.get_args().collect::<Vec<_>>(), ["build", "--workspace"]);
    }
}
