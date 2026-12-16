//! What each crate may depend on, from `docs/principles/layers.md`, and the pins that have to agree.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;
use std::path::Path;

use ring::digest::{SHA256, digest};
use serde_json::{Value, json};
use third_party_sync::{Git, Pin};

use super::workspace::{built_by, built_by_any, is_proc_macro, metadata};

/// Indexed view of `cargo metadata` for fast runtime-closure lookups across all layer checks.
struct Graph<'a> {
    metadata: &'a Value,
    id_to_name: HashMap<&'a str, &'a str>,
    name_to_id: HashMap<&'a str, &'a str>,
    nodes: HashMap<&'a str, &'a Value>,
    proc_macros: HashSet<&'a str>,
    ours: Vec<&'a str>,
}

impl<'a> Graph<'a> {
    fn new(metadata: &'a Value) -> Self {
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
    fn runtime_closure(&self, package: &str) -> HashSet<&'a str> {
        let start = self.name_to_id[package];
        let mut seen = HashSet::new();
        let mut stack = vec![start];
        while let Some(id) = stack.pop() {
            for dep in self.nodes[id]["deps"].as_array().unwrap() {
                let runtime = dep["dep_kinds"].as_array().unwrap().iter().any(|kind| kind["kind"].is_null());
                let dep_id = dep["pkg"].as_str().unwrap();
                if runtime && !self.proc_macros.contains(dep_id) && seen.insert(self.id_to_name[dep_id]) {
                    stack.push(dep_id);
                }
            }
        }
        seen
    }

    /// Checks `package` needs none of our crates but `but`, no async runtime and no UI.
    fn check_standalone(&self, package: &str, but: &[&str], violations: &mut Vec<String>) {
        let closure = self.runtime_closure(package);
        for banned in
            self.ours.iter().copied().filter(|name| !but.contains(name)).chain(["tokio", "async-std", "smol", "gpui"])
        {
            if closure.contains(banned) {
                violations.push(format!("{package} depends on {banned}"));
            }
        }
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

/// Every layer rule from `docs/principles/layers.md` in one test so nextest runs `cargo metadata` once rather than
/// spawning nineteen processes that contend on Cargo's lock and each parse the full graph.
#[test]
fn layer_dependencies_follow_the_architecture() {
    let graph = Graph::new(metadata());
    let mut violations = Vec::new();
    check_boundary_layers(&graph, &mut violations);
    check_standalone_crates(&graph, &mut violations);
    check_the_app_builds_the_kit_from_its_copy(&graph, &mut violations);
    check_no_production_crate_depends_on_test_hub(&graph, &mut violations);
    assert!(violations.is_empty(), "layer dependency violations:\n{}", violations.join("\n"));
}

fn check_boundary_layers(graph: &Graph<'_>, violations: &mut Vec<String>) {
    let protocol = graph.runtime_closure("protocol");
    for banned in ["tokio", "rusqlite", "gpui", "libc"] {
        if protocol.contains(banned) {
            violations.push(format!("protocol depends on {banned}"));
        }
    }
    let non_ui = [
        "process",
        "protocol",
        "hub",
        "github",
        "tool-sign-in",
        "tool-server-http",
        "worker",
        "agents",
        "providers",
        "client-core",
        "local-hub",
        "daemon",
        "cli",
    ];
    for package in non_ui {
        let gpui: Vec<_> =
            graph.runtime_closure(package).into_iter().filter(|n| n.starts_with("gpui") || *n == "zed").collect();
        if !gpui.is_empty() {
            violations.push(format!("{package} depends on {gpui:?}"));
        }
    }
    for package in ["client-core", "local-hub", "cli", "mobile-ios"] {
        let closure = graph.runtime_closure(package);
        for banned in ["hub", "github", "tool-sign-in", "tool-server-http", "worker", "agents", "providers"] {
            if closure.contains(banned) {
                violations.push(format!("{package} depends on {banned}"));
            }
        }
    }
    // A phone starts no process, and every client builds `client-core`, so starting a hub is only `local-hub`'s.
    for package in ["client-core", "mobile-ios"] {
        let closure = graph.runtime_closure(package);
        for banned in ["local-hub", "process", "private-files"] {
            if closure.contains(banned) {
                violations.push(format!("{package} depends on {banned}"));
            }
        }
    }
    // `client-core` needs none of the crates a voice is made of, so the CLI never builds one.
    let client_core = graph.runtime_closure("client-core");
    for banned in ["speaking", "phonon", "sound", "dictation", "model-asr-nemotron"] {
        if client_core.contains(banned) {
            violations.push(format!("client-core depends on {banned}"));
        }
    }
    let hub = graph.runtime_closure("hub");
    for banned in ["worker", "agents"] {
        if hub.contains(banned) {
            violations.push(format!("hub depends on {banned}"));
        }
    }
    if graph.runtime_closure("worker").contains("hub") {
        violations.push("worker depends on hub".into());
    }
}

fn check_standalone_crates(graph: &Graph<'_>, violations: &mut Vec<String>) {
    const STANDALONE: &[(&str, &[&str])] = &[
        ("dictation", &["model-asr-nemotron", "models", "fetching", "sound", "now-playing"]),
        ("model-asr-nemotron", &["models", "fetching"]),
        ("sound", &["now-playing"]),
        ("speaking", &["phonon", "sound", "models", "fetching", "now-playing"]),
        (
            "conversation",
            &[
                "client-core",
                "protocol",
                "hint-words",
                "written-counts",
                "patching",
                "rrpc",
                "rrpc-core",
                "rrpc-views",
                "speaking",
                "phonon",
                "sound",
                "models",
                "fetching",
                "now-playing",
            ],
        ),
        ("phonon", &["models", "fetching"]),
        ("logging", &[]),
        ("models", &["fetching"]),
        ("fetching", &[]),
        ("now-playing", &[]),
        ("video", &[]),
    ];
    for &(package, but) in STANDALONE {
        graph.check_standalone(package, but, violations);
    }
}

/// `test-hub` is dev-only: no workspace crate takes it as a runtime dependency, so neither clients nor `roundhoused`
/// pull in its in-memory hub harness or Ghostty.
fn check_no_production_crate_depends_on_test_hub(graph: &Graph<'_>, violations: &mut Vec<String>) {
    assert!(graph.ours.contains(&"test-hub"), "workspace contains test-hub");
    assert!(graph.ours.contains(&"test-worker"), "workspace contains test-worker");
    for &package in &graph.ours {
        let closure = graph.runtime_closure(package);
        if closure.contains("test-hub") {
            violations.push(format!("{package} has a runtime dependency on test-hub"));
        }
        if package != "test-hub" && closure.contains("test-worker") {
            violations.push(format!("{package} has a runtime dependency on test-worker"));
        }
    }
}

/// The app builds the kit only from its copy, so a change to the copy is what the app gets, and no dependency brings a
/// kit whose types aren't the copy's.
fn check_the_app_builds_the_kit_from_its_copy(graph: &Graph<'_>, violations: &mut Vec<String>) {
    let copy = Path::new(graph.metadata["workspace_root"].as_str().unwrap()).join("third_party/gpui-kit/vendor");
    let packages = graph.metadata["packages"].as_array().unwrap();
    let in_copy = |package: &Value| {
        Path::new(package["manifest_path"].as_str().unwrap()).starts_with(&copy) && package["source"].is_null()
    };
    let from_copy: BTreeSet<&str> =
        packages.iter().filter(|package| in_copy(package)).map(|package| package["name"].as_str().unwrap()).collect();
    if !from_copy.contains("gpui-kit") {
        violations.push(format!("the app builds the kit from the copy, but only these: {from_copy:?}"));
    }
    let elsewhere: Vec<&str> = (packages.iter())
        .filter(|package| from_copy.contains(package["name"].as_str().unwrap()) && !in_copy(package))
        .map(|package| package["id"].as_str().unwrap())
        .collect();
    if !elsewhere.is_empty() {
        violations.push(format!("these aren't the copy's, so the app builds another kit for them: {elsewhere:?}"));
    }
}

/// The worker keeps the only copy of each terminal. Dev-only test harnesses (`test-hub` and `client-core`'s unit
/// tests) still build Ghostty, and `cargo metadata` resolves features for the whole workspace at once, so this asks
/// `cargo tree`, which resolves only normal features across the clients in one invocation.
#[test]
fn no_client_builds_ghostty() {
    let clients =
        ["client-core", "terminal-view", "transcript", "client-ui", "local-hub", "cli", "desktop", "mobile-ios"];
    let union = built_by_any(&clients);
    assert!(union.iter().any(|name| name == "client-core"), "clients build client-core");
    let banned = ["terminal-state", "libghostty-vt"];
    if banned.iter().any(|name| union.iter().any(|built| built == name)) {
        for package in clients {
            let built = built_by(package);
            for name in banned {
                assert!(!built.iter().any(|crate_name| crate_name == name), "{package} builds {name}");
            }
        }
        panic!("the clients' union built one of {banned:?} though none did alone");
    }
}

/// `vpk` makes the packages and the feed that the app's `velopack` reads, and Velopack releases the two together.
#[test]
fn vpk_is_the_velopack_crate_s_version() {
    let root = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let tools = root.join("tools/package/dotnet-tools.json");
    let tools: Value = serde_json::from_str(&std::fs::read_to_string(tools).unwrap()).unwrap();

    assert_eq!(locked("velopack"), [tools["tools"]["vpk"]["version"].as_str().unwrap()]);
}

fn locked(name: &str) -> Vec<String> {
    let root = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let lock: toml::Table = std::fs::read_to_string(root.join("Cargo.lock")).unwrap().parse().unwrap();
    (lock["package"].as_array().unwrap().iter())
        .filter(|package| package["name"].as_str() == Some(name))
        .map(|package| package["version"].as_str().unwrap().to_string())
        .collect()
}

/// Two GPUIs' types wouldn't mix.
#[test]
fn gpui_platform_apple_is_the_kit_s_gpui() {
    let gpui = locked("gpui");
    assert_eq!(gpui.len(), 1, "the app builds one GPUI: {gpui:?}");
    assert_eq!(
        locked("gpui_platform_apple"),
        gpui,
        "run `cargo run -p third-party-sync`, which moves gpui_platform_apple"
    );
}

/// A copy whose version no longer matches what's asked for only has Cargo warn that the patch went unused, and the
/// build takes the release on crates.io, without our changes. Zed's font-kit can be locked at another version too, for
/// the GPUI Fast engine gpui-kit offers, which the app doesn't build.
#[test]
fn every_copied_crate_is_the_one_the_app_builds() {
    let root = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let lock: toml::Table = std::fs::read_to_string(root.join("Cargo.lock")).unwrap().parse().unwrap();
    let gpui = locked("gpui");
    for (name, folder, on_gpui) in [
        ("gpui", "gpui", true),
        ("gpui_platform_apple", "gpui_platform_apple", true),
        ("gpui_platform_ios", "gpui_platform_ios", true),
        ("zed-font-kit", "zed-font-kit", false),
    ] {
        let manifest: toml::Table =
            std::fs::read_to_string(root.join("third_party").join(folder).join("Cargo.toml")).unwrap().parse().unwrap();
        let copy = manifest["package"]["version"].as_str().unwrap();
        let built: Vec<_> = (lock["package"].as_array().unwrap().iter())
            .filter(|package| package["name"].as_str() == Some(name))
            .map(|package| (package["version"].as_str().unwrap(), package.get("source").is_none()))
            .collect();
        assert!(
            built.contains(&(copy, true)),
            "the app builds {name} from crates.io, not the copy in third_party/{folder}"
        );
        if on_gpui {
            assert_eq!(
                built,
                [(copy, true)],
                "the app builds {name} from crates.io too, besides the copy in third_party/{folder}"
            );
            assert_eq!(gpui, [copy], "third_party/{folder} isn't on the GPUI the app builds: take its release again");
        }
    }
}

/// Each copy has only the patches in its `patches` folder on top, so neither an unfinished sync nor an unrecorded
/// change to a copy can merge.
#[test]
fn each_copy_is_on_the_release_its_tool_pins() {
    let root = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let git = Git::new(std::env::vars_os());

    for pin in Pin::ours() {
        if let Err(error) = third_party_sync::verify(&git, root, &pin) {
            panic!("{}: {error}", pin.folder());
        }
    }
}

/// File for file, so neither a release half taken nor a change the script didn't make can merge.
#[test]
fn libvpx_s_folder_is_what_its_script_wrote_for_the_release_it_pins() {
    let root = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let folder = root.join("third_party/libvpx");
    let script = std::fs::read_to_string(root.join("tools/libvpx-sync.sh")).unwrap();
    let pin = |name: &str| script.lines().find_map(|line| line.strip_prefix(&format!("{name}="))).unwrap().to_string();
    let version = std::fs::read_to_string(folder.join("config/vpx_version.h")).unwrap();
    let commit = std::fs::read_to_string(folder.join("COMMIT")).unwrap();
    let sums = std::fs::read_to_string(folder.join("SHA256SUMS")).unwrap();

    let listed: BTreeMap<String, String> = sums
        .lines()
        .map(|line| line.split_once("  ").unwrap())
        .map(|(sum, path)| (path.to_string(), sum.to_string()))
        .collect();
    let mut found = BTreeMap::new();
    sums_under(&folder, &folder, &mut found);
    found.remove("SHA256SUMS");
    let (release, pinned) = (pin("LIBVPX_VERSION"), pin("LIBVPX_COMMIT"));
    let named = format!("#define VERSION_STRING_NOSP \"{release}\"");
    assert!(version.contains(&named), "third_party/libvpx isn't {release}, which tools/libvpx-sync.sh pins. Run it");
    assert_eq!(commit.trim(), pinned, "third_party/libvpx isn't the commit tools/libvpx-sync.sh pins. Run it");
    assert!(
        found == listed,
        "third_party/libvpx isn't what tools/libvpx-sync.sh wrote. It changes only by running the script, as \
         third_party/README.md says"
    );
}

/// Adds the SHA-256 of each file under `dir` to `found`, by its path from `folder`, as `sha256sum` writes them.
fn sums_under(folder: &Path, dir: &Path, found: &mut BTreeMap<String, String>) {
    for entry in std::fs::read_dir(dir).unwrap().map(Result::unwrap) {
        let path = entry.path();
        if entry.file_type().unwrap().is_dir() {
            sums_under(folder, &path, found);
        } else {
            let sum = digest(&SHA256, &std::fs::read(&path).unwrap());
            let hex = sum.as_ref().iter().fold(String::new(), |mut hex, byte| {
                write!(hex, "{byte:02x}").unwrap();
                hex
            });
            let relative = path.strip_prefix(folder).unwrap().to_string_lossy().replace('\\', "/");
            found.insert(relative, hex);
        }
    }
}
