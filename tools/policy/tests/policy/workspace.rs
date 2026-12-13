use std::process::Command;
use std::sync::OnceLock;

use serde_json::Value;

/// Read once per process; only one test calls this so nextest processes never contend on Cargo's lock.
pub(super) fn metadata() -> &'static Value {
    static READ: OnceLock<Value> = OnceLock::new();
    READ.get_or_init(|| serde_json::from_slice(&cargo_metadata(&[])).unwrap())
}

/// Cargo reads these without working out the graph or taking its lock.
pub(super) fn workspace() -> &'static Value {
    static READ: OnceLock<Value> = OnceLock::new();
    READ.get_or_init(|| serde_json::from_slice(&cargo_metadata(&["--no-deps"])).unwrap())
}

pub(super) fn metadata_for(target: &str) -> Value {
    serde_json::from_slice(&cargo_metadata(&["--filter-platform", target])).unwrap()
}

/// Cargo lists procedural macros as normal dependencies even though they run only in the compiler.
pub(super) fn is_proc_macro(package: &Value) -> bool {
    package["targets"]
        .as_array()
        .unwrap()
        .iter()
        .any(|target| target["kind"].as_array().unwrap().iter().any(|kind| kind == "proc-macro"))
}

fn cargo_metadata(and: &[&str]) -> Vec<u8> {
    cargo(&["metadata", "--format-version", "1"], and)
}

/// The packages a build of `package` builds, given the features that build turns on, which [`metadata`] can't say,
/// since it works out every package's features at once, tests and all.
pub(super) fn built_by(package: &str) -> Vec<String> {
    built_by_any(&[package])
}

/// The packages built by the normal-dependency union of `packages` in one `cargo tree` invocation.
pub(super) fn built_by_any(packages: &[&str]) -> Vec<String> {
    let mut args = vec!["tree", "--edges", "normal"];
    for package in packages {
        args.push("--package");
        args.push(package);
    }
    let output = cargo(&args, &["--target", "all", "--prefix", "none", "--format", "{p}"]);
    let tree = String::from_utf8(output).unwrap();
    tree.lines().filter_map(|line| line.split_whitespace().next()).map(str::to_string).collect()
}

fn cargo(command: &[&str], and: &[&str]) -> Vec<u8> {
    let manifest = concat!(env!("CARGO_MANIFEST_DIR"), "/../../Cargo.toml");
    let output = Command::new(env!("CARGO"))
        .args(command)
        .args(["--locked", "--manifest-path", manifest])
        .args(and)
        .output()
        .expect("running cargo");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    output.stdout
}
