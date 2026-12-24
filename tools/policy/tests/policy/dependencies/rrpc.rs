use serde_json::json;

use super::super::workspace::Graph;

const TRANSPORT: &[&str] = &["rrpc-iroh", "rrpc-stdio", "connection-iroh", "connection-rpc", "iroh", "iroh-relay"];

fn rrpc(name: &str) -> bool {
    name == "rrpc" || name.starts_with("rrpc-")
}

fn runs_calls(name: &str) -> bool {
    name == "rrpc-runtime" || TRANSPORT.contains(&name)
}

pub(super) fn check(graph: &Graph<'_>, violations: &mut Vec<String>) {
    for &package in &graph.ours {
        if matches!(package, "client-ui" | "client-transcript" | "desktop" | "mobile-ios") {
            // The apps reach the runtime through client-core and the transport through client-dial.
            for dep in graph.follow(package, |from, _, _| from == package) {
                if runs_calls(dep) {
                    violations.push(format!("{package} directly depends on {dep}"));
                }
            }
        } else if package == "protocol" || rrpc(package) {
            for dep in graph.runtime_closure(package) {
                let app = !rrpc(dep) && (graph.ours.contains(&dep) || dep.starts_with("gpui") || dep == "zed");
                let forbidden = match package {
                    "protocol" => runs_calls(dep),
                    "rrpc" | "rrpc-core" => app || runs_calls(dep) || dep == "tokio",
                    _ => app,
                };
                if forbidden {
                    violations.push(format!("{package} depends on {dep}"));
                }
            }
        }
    }
}

#[test]
fn screens_can_reach_the_runtime_through_the_host_and_the_runtime_cannot_reach_the_app() {
    let edges: &[(&str, &[&str])] = &[
        ("protocol", &["rrpc", "helper"]),
        ("helper", &["rrpc-runtime"]),
        ("rrpc", &["rrpc-core"]),
        ("rrpc-core", &[]),
        ("rrpc-runtime", &["hub"]),
        ("hub", &[]),
        ("client-core", &["rrpc-runtime"]),
        ("desktop", &["client-core", "rrpc"]),
        ("client-ui", &["rrpc-iroh"]),
        ("rrpc-iroh", &["rrpc-runtime"]),
    ];
    let packages: Vec<_> = edges.iter().map(|(name, _)| json!({"id": name, "name": name, "targets": []})).collect();
    let nodes: Vec<_> = edges
        .iter()
        .map(|(id, deps)| {
            let deps: Vec<_> = deps.iter().map(|pkg| json!({"pkg": pkg, "dep_kinds": [{"kind": null}]})).collect();
            json!({"id": id, "deps": deps})
        })
        .collect();
    let metadata = json!({"packages": packages, "resolve": {"nodes": nodes}});
    let mut violations = Vec::new();
    check(&Graph::new(&metadata), &mut violations);
    violations.sort();
    assert_eq!(
        violations,
        [
            "client-ui directly depends on rrpc-iroh",
            "protocol depends on rrpc-runtime",
            "rrpc-iroh depends on hub",
            "rrpc-runtime depends on hub",
        ]
    );
}
