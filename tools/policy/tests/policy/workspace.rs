use std::collections::{HashMap, HashSet};
use std::process::Command;
use std::sync::OnceLock;

use serde_json::{Value, json};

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
    id_to_name: HashMap<&'a str, &'a str>,
    name_to_id: HashMap<&'a str, &'a str>,
    nodes: HashMap<&'a str, &'a Value>,
    proc_macros: HashSet<&'a str>,
    pub(super) ours: Vec<&'a str>,
}

impl<'a> Graph<'a> {
    pub(super) fn new(metadata: &'a Value) -> Self {
        let packages = metadata["packages"].as_array().unwrap();
        let id_to_name: HashMap<_, _> =
            packages.iter().map(|p| (p["id"].as_str().unwrap(), p["name"].as_str().unwrap())).collect();
        let name_to_id: HashMap<_, _> = id_to_name.iter().map(|(&id, &name)| (name, id)).collect();
        let nodes: HashMap<_, _> =
            metadata["resolve"]["nodes"].as_array().unwrap().iter().map(|n| (n["id"].as_str().unwrap(), n)).collect();
        let proc_macros = packages.iter().filter(|p| is_proc_macro(p)).map(|p| p["id"].as_str().unwrap()).collect();
        let ours: Vec<&str> =
            packages.iter().filter(|p| p["source"].is_null()).filter_map(|p| p["name"].as_str()).collect();
        assert!(ours.contains(&"protocol"), "ours are the packages with no source, which come from paths");
        Self { metadata, id_to_name, name_to_id, nodes, proc_macros, ours }
    }

    /// Follows normal dependencies, stopping before procedural macros and their build-time dependencies.
    pub(super) fn runtime_closure(&self, package: &str) -> HashSet<&'a str> {
        self.follow(package, |_, _, _| true)
    }

    pub(super) fn follow(&self, package: &str, include: impl Fn(&str, &str, &Value) -> bool) -> HashSet<&'a str> {
        let start = self.name_to_id[package];
        let mut seen = HashSet::new();
        let mut stack = vec![start];
        while let Some(id) = stack.pop() {
            for dep in self.nodes[id]["deps"].as_array().unwrap() {
                let dep_id = dep["pkg"].as_str().unwrap();
                let kinds = dep["dep_kinds"].as_array().unwrap();
                let runtime = kinds
                    .iter()
                    .any(|k| k["kind"].is_null() && include(self.id_to_name[id], self.id_to_name[dep_id], k));
                if runtime && !self.proc_macros.contains(dep_id) && seen.insert(self.id_to_name[dep_id]) {
                    stack.push(dep_id);
                }
            }
        }
        seen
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
