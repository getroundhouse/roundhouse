//! A removed dependency changes a manifest on the path to it, so the graph at HEAD is enough.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::Context as _;
use serde::Deserialize;

use crate::{build, program};

pub(crate) fn changed(package: &str, since: &str) -> anyhow::Result<bool> {
    let workspace: Workspace = build::metadata()?;
    let inputs = workspace.inputs(package)?;
    // A move out of an input directory must count as a deletion there.
    let files =
        program::output(Command::new("git").args(["diff", "--name-only", "--no-renames", "-z", since, "HEAD", "--"]))?;
    Ok(String::from_utf8_lossy(&files).split_terminator('\0').any(|file| inputs.includes(Path::new(file))))
}

const SHARED: &[&str] = &[
    "Cargo.toml",
    "Cargo.lock",
    ".cargo",
    "rust-toolchain.toml",
    "tools/package",
    "tools/ci/pinned-mold.sh",
    ".github/actions/zig",
    ".github/actions/release-cache",
    ".github/actions/release-publisher",
    ".github/actions/mac-signing-keys",
    ".github/workflows/release.yml",
    ".github/workflows/release-linux.yml",
    ".github/workflows/release-providers.yml",
    ".github/workflows/release-providers-macos.yml",
    ".github/workflows/release-publisher.yml",
];

struct Inputs<'a>(BTreeSet<&'a Path>);

impl Inputs<'_> {
    fn includes(&self, file: &Path) -> bool {
        file.extension().is_none_or(|ext| ext != "md") && file.ancestors().any(|path| self.0.contains(path))
    }
}

// Cargo reports every target's dependencies with --no-deps, even on the Linux runner planning Mac builds.
#[derive(Deserialize)]
struct Workspace {
    workspace_root: PathBuf,
    packages: Vec<Package>,
}

#[derive(Deserialize)]
struct Package {
    name: String,
    manifest_path: PathBuf,
    dependencies: Vec<Dependency>,
}

#[derive(Deserialize)]
struct Dependency {
    kind: Option<String>,
    path: Option<PathBuf>,
}

impl Workspace {
    fn inputs(&self, provider: &str) -> anyhow::Result<Inputs<'_>> {
        let mut paths = BTreeSet::new();
        let mut pending = vec![self.package(provider)?, self.package(env!("CARGO_PKG_NAME"))?];
        while let Some(package) = pending.pop() {
            let dir = package.manifest_path.parent().context("manifest has no parent directory")?;
            if !paths.insert(dir.strip_prefix(&self.workspace_root)?) {
                continue;
            }
            for dep in &package.dependencies {
                if let Some(path) = &dep.path
                    && dep.kind.as_deref() != Some("dev")
                {
                    let local = self
                        .packages
                        .iter()
                        .find(|p| p.manifest_path.parent() == Some(path))
                        .with_context(|| format!("no workspace package at {}", path.display()))?;
                    pending.push(local);
                }
            }
        }
        paths.extend(SHARED.iter().map(Path::new));
        Ok(Inputs(paths))
    }

    fn package(&self, name: &str) -> anyhow::Result<&Package> {
        self.packages.iter().find(|p| p.name == name).with_context(|| format!("no workspace package {name}"))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn workspace() -> Workspace {
        serde_json::from_value(json!({
            "workspace_root": "repo",
            "packages": [
                {"name": "sandbox", "manifest_path": "repo/apps/provider/Cargo.toml", "dependencies": [
                    {"path": "repo/crates/shared", "kind": null, "target": "cfg(target_os = \"macos\")"},
                    {"path": "repo/crates/testing", "kind": "dev"},
                    {"name": "serde", "kind": null}
                ]},
                {"name": "shared", "manifest_path": "repo/crates/shared/Cargo.toml", "dependencies": [
                    {"path": "repo/crates/generator", "kind": "build"}
                ]},
                {"name": "generator", "manifest_path": "repo/crates/generator/Cargo.toml", "dependencies": []},
                {"name": "publish", "manifest_path": "repo/tools/publish/Cargo.toml", "dependencies": [
                    {"path": "repo/tools/distributions", "kind": null}
                ]},
                {"name": "distributions", "manifest_path": "repo/tools/distributions/Cargo.toml", "dependencies": []}
            ]
        }))
        .unwrap()
    }

    #[test]
    fn a_provider_tracks_its_dependencies_and_what_builds_and_packages_it() {
        let workspace = workspace();
        let inputs = workspace.inputs("sandbox").unwrap();

        for path in [
            "apps/provider/src/setup.sh",
            "crates/shared/Cargo.toml",
            "crates/generator/src/lib.rs",
            "Cargo.toml",
            "Cargo.lock",
            ".cargo/config.toml",
            "rust-toolchain.toml",
            "tools/package/minicbor.txt",
            "tools/publish/src/build.rs",
            "tools/distributions/src/contents.rs",
            ".github/actions/release-publisher/action.yml",
            ".github/workflows/release-providers.yml",
            ".github/workflows/release-providers-macos.yml",
        ] {
            assert!(inputs.includes(Path::new(path)), "{path}");
        }
        for path in [
            "apps/desktop/src/main.rs",
            "apps/provider-two/src/main.rs",
            "crates/testing/src/lib.rs",
            "tools/publish/README.md",
            "docs/guide/index.md",
        ] {
            assert!(!inputs.includes(Path::new(path)), "{path}");
        }
    }

    #[test]
    fn an_unknown_provider_or_local_dependency_cannot_skip_a_build() {
        let mut workspace = workspace();
        assert!(workspace.inputs("unknown").is_err());

        workspace.packages.retain(|p| p.name != "generator");
        assert!(workspace.inputs("sandbox").is_err());
    }
}
