use std::collections::BTreeSet;
use std::path::Path;

use serde_json::{Value, json};

use super::super::workspace::{Graph, built_by, built_by_any, metadata, target_cfg};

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

    /// Checks `conversation` depends only on `but`, no UI, no other async runtime, and Tokio only via `client-core`.
    fn check_conversation(&self, but: &[&str], violations: &mut Vec<String>) {
        let closure = self.runtime_closure("conversation");
        for banned in self.ours.iter().copied().filter(|name| !but.contains(name)).chain(["async-std", "smol", "gpui"])
        {
            if closure.contains(banned) {
                violations.push(format!("conversation depends on {banned}"));
            }
        }
        let without_core = self.follow("conversation", |from, to, _| !(from == "conversation" && to == "client-core"));
        if without_core.contains("tokio") {
            violations.push("conversation depends on tokio outside client-core".to_owned());
        }
    }
}

/// One test so nextest reads the graph once. Separate metadata calls wait on Cargo's cache lock. Follow each
/// target's paths separately so, for example, js-sys only pulls in Tokio on Emscripten.
#[test]
fn layer_dependencies_follow_the_architecture() {
    let metadata = metadata();
    for target in [
        "aarch64-apple-darwin",
        "aarch64-apple-ios",
        "x86_64-unknown-linux-gnu",
        "x86_64-unknown-linux-musl",
        "aarch64-unknown-linux-gnu",
        "x86_64-pc-windows-msvc",
        "aarch64-pc-windows-msvc",
    ] {
        let graph = Graph::new(metadata).on_target(target, &target_cfg(target));
        let mut violations = Vec::new();
        check_boundary_layers(&graph, &mut violations);
        check_standalone_crates(&graph, &mut violations);
        check_the_app_builds_the_kit_from_its_copy(&graph, &mut violations);
        check_no_production_crate_depends_on_test_hub(&graph, &mut violations);
        super::rrpc::check(&graph, &mut violations);
        assert!(violations.is_empty(), "layer dependency violations on {target}:\n{}", violations.join("\n"));
    }
}

fn check_boundary_layers(graph: &Graph<'_>, violations: &mut Vec<String>) {
    let protocol = graph.runtime_closure("protocol");
    for banned in ["tokio", "rusqlite", "libc"] {
        if protocol.contains(banned) {
            violations.push(format!("protocol depends on {banned}"));
        }
    }
    let non_ui = [
        "process",
        "protocol",
        "hub",
        "hub-public",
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
        "gateway",
        "certificate-function",
    ];
    for package in non_ui {
        let gpui: Vec<_> =
            graph.runtime_closure(package).into_iter().filter(|n| n.starts_with("gpui") || *n == "zed").collect();
        if !gpui.is_empty() {
            violations.push(format!("{package} depends on {gpui:?}"));
        }
    }
    for package in ["client-core", "client-telemetry", "local-hub", "cli", "desktop", "mobile-ios"] {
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
        // It answers strangers, who mustn't learn the key of the endpoint that clients and workers dial.
        ("hub-public", &["hub", "hub-endpoint", "worker", "client-core"]),
        ("gateway", &["hub", "worker", "client-core"]),
        ("certificate-function", &["hub", "worker", "client-core"]),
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
        ("phonon", &["models", "fetching"]),
        ("telemetry-sdk", &[]),
        ("models", &["fetching"]),
        ("fetching", &[]),
        ("now-playing", &[]),
        ("video", &[]),
    ];
    const CONVERSATION: &[&str] = &[
        "transcript",
        "hub-transcript", // Only client-core's test fixtures assemble items.
        "client-core",
        "protocol",
        "hint-words",
        "written-counts",
        "patching",
        "rrpc",
        "rrpc-core",
        "rrpc-jobs",
        "rrpc-runtime",
        "rrpc-views",
        "speaking",
        "phonon",
        "sound",
        "models",
        "fetching",
        "now-playing",
    ];
    for &(package, but) in STANDALONE {
        graph.check_standalone(package, but, violations);
    }
    graph.check_conversation(CONVERSATION, violations);
}

#[test]
fn conversation_may_inherit_tokio_only_from_client_core() {
    let node = |id, deps: &[&str]| {
        let deps: Vec<_> = deps.iter().map(|pkg| json!({"pkg": pkg, "dep_kinds": [{"kind": null}]})).collect();
        json!({"id": id, "deps": deps})
    };
    let check = |mut nodes: Vec<Value>| {
        nodes.push(node("protocol", &[]));
        let packages: Vec<Value> = [
            ("conversation", None),
            ("client-core", None),
            ("speaking", None),
            ("protocol", None),
            ("hub", None),
            ("tokio", Some("registry+https://github.com/rust-lang/crates.io-index")),
            ("gpui", Some("registry+https://github.com/rust-lang/crates.io-index")),
            ("async-std", Some("registry+https://github.com/rust-lang/crates.io-index")),
        ]
        .into_iter()
        .map(|(n, source)| json!({"name": n, "id": n, "source": source, "targets": [{"kind": ["lib"]}]}))
        .collect();
        let data = json!({"packages": packages, "resolve": {"nodes": nodes}});
        let mut found = Vec::new();
        Graph::new(&data).check_conversation(&["client-core", "speaking"], &mut found);
        found
    };
    let ok = vec![
        node("conversation", &["client-core", "speaking"]),
        node("client-core", &["tokio"]),
        node("speaking", &[]),
        node("tokio", &[]),
    ];
    assert!(check(ok).is_empty());
    let direct =
        vec![node("conversation", &["client-core", "tokio"]), node("client-core", &["tokio"]), node("tokio", &[])];
    assert_eq!(check(direct), ["conversation depends on tokio outside client-core"]);
    let audio = vec![
        node("conversation", &["client-core", "speaking"]),
        node("client-core", &[]),
        node("speaking", &["tokio"]),
        node("tokio", &[]),
    ];
    assert_eq!(check(audio), ["conversation depends on tokio outside client-core"]);
    let bad = vec![
        node("conversation", &["client-core"]),
        node("client-core", &["tokio", "async-std", "gpui", "hub"]),
        node("tokio", &[]),
        node("async-std", &[]),
        node("gpui", &[]),
        node("hub", &[]),
    ];
    assert_eq!(
        check(bad),
        ["conversation depends on hub", "conversation depends on async-std", "conversation depends on gpui"]
    );
}

/// Only Mac design tools draw the real apps on a test hub. A client pulling in a design tool must still fail.
fn check_no_production_crate_depends_on_test_hub(graph: &Graph<'_>, violations: &mut Vec<String>) {
    const RENDERERS: [&str; 2] = ["desktop-scenes", "mobile-scenes"];
    let harness = ["test-hub", "test-worker"];
    assert!(harness.iter().all(|name| graph.ours.contains(name)));
    for &package in &graph.ours {
        let design = RENDERERS.contains(&package) || matches!(package, "board" | "boards");
        let closure = graph.follow(package, |from, to, kind| {
            !(design
                && RENDERERS.contains(&from)
                && to == "test-hub"
                && kind["target"] == r#"cfg(target_os = "macos")"#)
        });
        for name in harness {
            if closure.contains(name) && (package, name) != ("test-hub", "test-worker") {
                violations.push(format!("{package} has a runtime dependency on {name}"));
            }
        }
    }
}

#[test]
fn only_the_mac_scene_renderers_can_bring_the_test_hub_into_a_board() {
    let packages =
        ["protocol", "desktop", "boards", "board", "desktop-scenes", "mobile-scenes", "test-hub", "test-worker"];
    let node = |name, dependencies: &[&str]| {
        let deps: Vec<_> = dependencies.iter().map(|id| json!({"pkg": id, "dep_kinds": [{"kind": null}]})).collect();
        json!({"id": name, "deps": deps})
    };
    let mut data = json!({
        "packages": packages.map(|name| json!({"name": name, "id": name, "targets": [{"kind": ["lib"]}]})),
        "resolve": {"nodes": [
            node("desktop-scenes", &["test-hub"]),
            node("mobile-scenes", &["test-hub"]),
            node("desktop", &["boards"]),
            node("boards", &["board"]),
            node("board", &["desktop-scenes", "mobile-scenes"]),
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
    let unconditional = violations(&data);
    for (index, renderer) in ["desktop-scenes", "mobile-scenes"].iter().enumerate() {
        assert!(unconditional.contains(&format!("{renderer} has a runtime dependency on test-hub")));
        data["resolve"]["nodes"][index]["deps"][0]["dep_kinds"][0]["target"] = json!(r#"cfg(target_os = "macos")"#);
    }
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
