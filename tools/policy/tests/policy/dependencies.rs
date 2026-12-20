//! What each crate may depend on, from `docs/principles/layers.md`, and the pins that have to agree.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::Path;

use ring::digest::{SHA256, digest};
use serde_json::{Value, json};
use third_party_sync::{Git, Pin};

use super::workspace::{Graph, built_by, built_by_any, metadata};

impl Graph<'_> {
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
        "hub-telemetry",
        "github",
        "tool-sign-in",
        "tool-server-http",
        "worker",
        "agents",
        "providers",
        "client-core",
        "client-telemetry",
        "local-hub",
        "daemon",
        "worker-app",
        "cli",
    ];
    for package in non_ui {
        let gpui: Vec<_> =
            graph.runtime_closure(package).into_iter().filter(|n| n.starts_with("gpui") || *n == "zed").collect();
        if !gpui.is_empty() {
            violations.push(format!("{package} depends on {gpui:?}"));
        }
    }
    for package in ["client-core", "client-telemetry", "local-hub", "cli", "mobile-ios"] {
        let closure = graph.runtime_closure(package);
        for banned in
            ["hub", "hub-telemetry", "github", "tool-sign-in", "tool-server-http", "worker", "agents", "providers"]
        {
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
    // Clients using only the core need neither voice support nor the telemetry queue.
    let client_core = graph.runtime_closure("client-core");
    for banned in ["speaking", "phonon", "sound", "dictation", "model-asr-nemotron", "client-telemetry", "rusqlite"] {
        if client_core.contains(banned) {
            violations.push(format!("client-core depends on {banned}"));
        }
    }
    check_hub_and_worker(graph, violations);
}

fn check_hub_and_worker(graph: &Graph<'_>, violations: &mut Vec<String>) {
    let hub = graph.runtime_closure("hub");
    for banned in ["worker", "agents"] {
        if hub.contains(banned) {
            violations.push(format!("hub depends on {banned}"));
        }
    }
    for (package, banned) in [
        ("daemon", &["worker", "worker-app"][..]),
        ("worker-app", &["hub", "hub-telemetry", "daemon", "cli", "duckdb", "libduckdb-sys"]),
        ("worker", &["hub", "hub-telemetry"]),
    ] {
        let closure = graph.runtime_closure(package);
        for name in banned {
            if closure.contains(name) {
                violations.push(format!("{package} depends on {name}"));
            }
        }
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
                "rrpc-jobs",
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
        ("telemetry-sdk", &[]),
        ("models", &["fetching"]),
        ("fetching", &[]),
        ("now-playing", &[]),
        ("video", &[]),
    ];
    for &(package, but) in STANDALONE {
        graph.check_standalone(package, but, violations);
    }
}

/// Only Mac design tools draw the real apps on a test hub. A client pulling in a design tool must still fail.
fn check_no_production_crate_depends_on_test_hub(graph: &Graph<'_>, violations: &mut Vec<String>) {
    let harness = ["test-hub", "test-worker"];
    assert!(harness.iter().all(|name| graph.ours.contains(name)));
    for &package in &graph.ours {
        let design = matches!(package, "scenes" | "board" | "boards");
        let closure = graph.follow(package, |from, to, kind| {
            !(design && from == "scenes" && to == "test-hub" && kind["target"] == r#"cfg(target_os = "macos")"#)
        });
        for name in harness {
            if closure.contains(name) && (package, name) != ("test-hub", "test-worker") {
                violations.push(format!("{package} has a runtime dependency on {name}"));
            }
        }
    }
}

#[test]
fn only_the_mac_scene_renderer_can_bring_the_test_hub_into_a_board() {
    let packages = ["protocol", "desktop", "boards", "board", "scenes", "test-hub", "test-worker"];
    let node = |name, dependencies: &[&str]| {
        let deps: Vec<_> = dependencies.iter().map(|id| json!({"pkg": id, "dep_kinds": [{"kind": null}]})).collect();
        json!({"id": name, "deps": deps})
    };
    let mut data = json!({
        "packages": packages.map(|name| json!({"name": name, "id": name, "targets": [{"kind": ["lib"]}]})),
        "resolve": {"nodes": [
            node("scenes", &["test-hub"]),
            node("desktop", &["boards"]),
            node("boards", &["board"]),
            node("board", &["scenes"]),
            node("test-hub", &["test-worker"]),
            node("test-worker", &[]),
            node("protocol", &[])
        ]}
    });
    let violations = |data: &Value| {
        let mut found = Vec::new();
        check_no_production_crate_depends_on_test_hub(&Graph::new(data), &mut found);
        found
    };
    assert!(violations(&data).contains(&"scenes has a runtime dependency on test-hub".to_owned()));

    data["resolve"]["nodes"][0]["deps"][0]["dep_kinds"][0]["target"] = json!(r#"cfg(target_os = "macos")"#);
    assert_eq!(
        violations(&data),
        ["desktop has a runtime dependency on test-hub", "desktop has a runtime dependency on test-worker"]
    );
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
        ["client-core", "terminal-view", "client-transcript", "client-ui", "local-hub", "cli", "desktop", "mobile-ios"];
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
