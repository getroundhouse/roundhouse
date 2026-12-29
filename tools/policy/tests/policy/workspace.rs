use std::collections::{HashMap, HashSet};
use std::process::Command;
use std::sync::OnceLock;

use cargo_platform::{Cfg, Platform};
use serde_json::{Value, json};

/// Every platform's dependencies, read once per process. Nextest gives each test a process, and their reads wait for
/// each other on Cargo's lock, so few tests should call this.
pub(super) fn metadata() -> &'static Value {
    static READ: OnceLock<Value> = OnceLock::new();
    READ.get_or_init(|| serde_json::from_slice(&cargo_metadata(&[])).unwrap())
}

/// Printing `cfg` honors the workspace's rustflags, including `tokio_unstable` on Windows, without resolving
/// dependencies, compiling code or installing the target.
pub(super) fn target_cfg(target: &str) -> Vec<Cfg> {
    let output = cargo(&["rustc", "-Z", "unstable-options", "--print", "cfg"], &["--target", target], &[]);
    String::from_utf8(output).unwrap().lines().map(|line| line.parse().unwrap()).collect()
}

/// Cargo reads these without working out the graph or taking its lock.
pub(super) fn workspace() -> &'static Value {
    static READ: OnceLock<Value> = OnceLock::new();
    READ.get_or_init(|| serde_json::from_slice(&cargo_metadata(&["--no-deps"])).unwrap())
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
    cargo(&["metadata", "--format-version", "1"], and, &[])
}

/// The packages a build of `package` builds, given the features that build turns on, which [`metadata`] can't say,
/// since it works out every package's features at once, tests and all.
pub(super) fn built_by(package: &str) -> Vec<String> {
    built_by_any(&[package])
}

/// The packages built by the normal-dependency union of `packages` in one `cargo tree` invocation, resolving only the
/// features those packages select rather than the workspace's unified set.
pub(super) fn built_by_any(packages: &[&str]) -> Vec<String> {
    let mut args = vec!["tree", "--edges", "normal"];
    for package in packages {
        args.push("--package");
        args.push(package);
    }
    let output = cargo(
        &args,
        &["--target", "all", "--prefix", "none", "--format", "{p}"],
        &[("CARGO_RESOLVER_FEATURE_UNIFICATION", "selected")],
    );
    let tree = String::from_utf8(output).unwrap();
    tree.lines().filter_map(|line| line.split_whitespace().next()).map(str::to_string).collect()
}

fn cargo(command: &[&str], and: &[&str], env: &[(&str, &str)]) -> Vec<u8> {
    let manifest = concat!(env!("CARGO_MANIFEST_DIR"), "/../../Cargo.toml");
    let output = Command::new(env!("CARGO"))
        .args(command)
        .args(["--locked", "--manifest-path", manifest])
        .args(and)
        .envs(env.iter().copied())
        .output()
        .expect("running cargo");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    output.stdout
}

/// Indexed view of `cargo metadata` for fast runtime-closure lookups across all layer checks.
pub(super) struct Graph<'a> {
    pub(super) metadata: &'a Value,
    names: Vec<&'a str>,
    dependencies: Vec<Vec<(usize, &'a Value)>>,
    pub(super) ours: Vec<&'a str>,
}

impl<'a> Graph<'a> {
    pub(super) fn new(metadata: &'a Value) -> Self {
        let packages = metadata["packages"].as_array().unwrap();
        let names = packages.iter().map(|p| p["name"].as_str().unwrap()).collect();
        let index: HashMap<_, _> = packages.iter().enumerate().map(|(i, p)| (p["id"].as_str().unwrap(), i)).collect();
        let mut dependencies = vec![Vec::new(); packages.len()];
        let proc_macros: Vec<_> = packages.iter().map(is_proc_macro).collect();
        for node in metadata["resolve"]["nodes"].as_array().unwrap() {
            let from = index[node["id"].as_str().unwrap()];
            for dep in node["deps"].as_array().unwrap() {
                let to = index[dep["pkg"].as_str().unwrap()];
                if proc_macros[to] {
                    continue;
                }
                for kind in dep["dep_kinds"].as_array().unwrap() {
                    if kind["kind"].is_null() {
                        dependencies[from].push((to, kind));
                    }
                }
            }
        }
        let ours: Vec<&str> =
            packages.iter().filter(|p| p["source"].is_null()).filter_map(|p| p["name"].as_str()).collect();
        assert!(ours.contains(&"protocol"), "ours are the packages with no source, which come from paths");
        Self { metadata, names, dependencies, ours }
    }

    pub(super) fn on_target(mut self, target: &str, cfg: &[Cfg]) -> Self {
        for deps in &mut self.dependencies {
            deps.retain(|(_, kind)| {
                kind["target"].as_str().is_none_or(|spec| spec.parse::<Platform>().unwrap().matches(target, cfg))
            });
        }
        self
    }

    /// Follows normal dependencies, stopping before procedural macros and their build-time dependencies.
    pub(super) fn runtime_closure(&self, package: &str) -> HashSet<&'a str> {
        self.follow(package, |_, _, _| true)
    }

    pub(super) fn follow(&self, package: &str, include: impl Fn(&str, &str, &Value) -> bool) -> HashSet<&'a str> {
        let start = self.names.iter().position(|&name| name == package).unwrap();
        let mut seen = vec![false; self.names.len()];
        let mut stack = vec![start];
        let mut closure = HashSet::new();
        while let Some(from) = stack.pop() {
            for &(to, kind) in &self.dependencies[from] {
                if !seen[to] && include(self.names[from], self.names[to], kind) {
                    seen[to] = true;
                    closure.insert(self.names[to]);
                    stack.push(to);
                }
            }
        }
        closure
    }
}

#[test]
fn a_dependency_of_a_procedural_macro_only_counts_when_a_library_also_uses_it() {
    let package = |name: &str, kind: &str| json!({"id": name, "name": name, "targets": [{"kind": [kind]}]});
    let node = |name: &str, dependencies: &[&str]| {
        let deps: Vec<_> = dependencies.iter().map(|id| json!({"pkg": id, "dep_kinds": [{"kind": null}]})).collect();
        json!({"id": name, "deps": deps})
    };
    let graph = json!({
        "packages": [
            package("protocol", "lib"),
            package("derive", "proc-macro"),
            package("parser", "lib"),
            package("codec", "lib"),
            package("shared", "lib")
        ],
        "resolve": {"nodes": [
            node("protocol", &["derive", "codec"]),
            node("derive", &["parser", "shared"]),
            node("parser", &[]),
            node("codec", &["shared"]),
            node("shared", &[])
        ]}
    });
    assert_eq!(Graph::new(&graph).runtime_closure("protocol"), HashSet::from(["codec", "shared"]));
}

#[test]
fn a_dependency_path_must_exist_on_one_target() {
    let package = |name| json!({"name": name, "id": name, "targets": [{"kind": ["lib"]}]});
    let data = json!({
        "packages": [package("protocol"), package("helper"), package("tokio")],
        "resolve": {"nodes": [
            {"id": "protocol", "deps": [{"pkg": "helper", "dep_kinds": [
                {"kind": null, "target": "cfg(windows)"},
                {"kind": "dev", "target": null}
            ]}]},
            {"id": "helper", "deps": [{"pkg": "tokio", "dep_kinds": [
                {"kind": null, "target": "aarch64-pc-windows-msvc"}
            ]}]},
            {"id": "tokio", "deps": []}
        ]}
    });
    let windows = ["windows".parse().unwrap()];
    let on = |target, cfg: &[Cfg]| Graph::new(&data).on_target(target, cfg).runtime_closure("protocol");
    assert!(on("aarch64-apple-ios", &[]).is_empty());
    assert_eq!(on("x86_64-pc-windows-msvc", &windows), HashSet::from(["helper"]));
    assert_eq!(on("aarch64-pc-windows-msvc", &windows), HashSet::from(["helper", "tokio"]));
}
