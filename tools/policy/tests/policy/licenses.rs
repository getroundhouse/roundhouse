//! Checks that every license that ships, in the crates and in the files kept from elsewhere, is one we can ship.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;

use cargo_platform::{Cfg, Platform};
use serde_json::Value;

use super::workspace::{is_proc_macro, metadata, workspace};

/// Fine in anything that ships, App Store apps included, as `docs/decisions/no-strong-copyleft.md` says.
const ALLOWED: &[&str] = &[
    "0BSD",
    "Apache-2.0",
    "Apache-2.0 WITH LLVM-exception",
    "BSD-2-Clause",
    "BSD-3-Clause",
    "BSL-1.0",
    "BlueOak-1.0.0",
    "CC0-1.0",
    // A license for data, which only `webpki-roots` uses here. Its one condition is shipping its text with the data.
    "CDLA-Permissive-2.0",
    "ISC",
    "MIT",
    "MIT-0",
    "Unicode-3.0",
    "Unlicense",
    "Zlib",
];

/// File-level copyleft. A changed copy would have to be published, so these are only allowed straight from
/// crates.io, where a patched or vendored copy shows up as a different source.
const ALLOWED_UNCHANGED: &[&str] = &["MPL-2.0"];

const CRATES_IO: &str = "registry+https://github.com/rust-lang/crates.io-index";

/// Someone else's files kept in this repo, as (the folder, its license's file, its SPDX license expression, words that
/// file has to hold). Not all of them are crates, so the check of what ships can't see them all.
const VENDORED: &[(&str, &str, &str, &[&str])] = &[
    ("crates/look/file-icons", "LICENSE", "MIT", &["Permission is hereby granted, free of charge"]),
    ("crates/look/integration-icons", "LICENSE-CC0", "CC0-1.0", &["CC0 1.0 Universal"]),
    ("crates/look/integration-icons", "LICENSE-MIT", "MIT", &["Permission is hereby granted, free of charge"]),
    ("crates/look/queries", "LICENSE", "Apache-2.0", APACHE),
    // `crates/component-macros` links to the copy's `LICENSE-APACHE`, and the search for licenses skips links.
    ("third_party/gpui-kit/vendor", "LICENSE-APACHE", "Apache-2.0", APACHE),
    ("third_party/gpui-kit/vendor/crates/base", "LICENSE-APACHE", "Apache-2.0", APACHE),
    ("third_party/gpui-kit/vendor/crates/component", "LICENSE-APACHE", "Apache-2.0", APACHE),
    ("third_party/cua/vendor", "LICENSE.md", "MIT", &["Permission is hereby granted, free of charge"]),
    (
        "third_party/cua/vendor/libs/cua-driver/rust/crates/cua-cursor-motion",
        "LICENSE",
        "MIT",
        &["Permission is hereby granted, free of charge"],
    ),
    ("third_party/gpui", "LICENSE-APACHE", "Apache-2.0", APACHE),
    ("third_party/gpui_platform_apple", "LICENSE-APACHE", "Apache-2.0", APACHE),
    ("third_party/gpui_platform_ios", "LICENSE-APACHE", "Apache-2.0", APACHE),
    ("third_party/zed-font-kit", "LICENSE-APACHE", "MIT OR Apache-2.0", APACHE),
    ("third_party/zed-font-kit", "LICENSE-MIT", "MIT OR Apache-2.0", &["Permission is hereby granted, free of charge"]),
    (
        "third_party/libvpx",
        "LICENSE",
        "BSD-3-Clause",
        &["Redistribution and use in source and binary forms, with or without"],
    ),
    (
        "third_party/libvpx",
        "LICENSE-X86INC",
        "ISC",
        &["Permission to use, copy, modify, and/or distribute this software for any"],
    ),
    // Lucide's icons, but for those Lucide took from Feather, which are under MIT.
    ("third_party/gpui-kit/vendor/crates/assets", "LICENSE-LUCIDE", "ISC AND MIT", &["ISC License", "The MIT License"]),
];

const APACHE: &[&str] =
    &["Licensed under the Apache License, Version 2.0", "TERMS AND CONDITIONS FOR USE, REPRODUCTION, AND DISTRIBUTION"];

/// `source` is `None` for a package kept in this repo.
fn may_ship(expression: &str, source: Option<&str>) -> bool {
    let unchanged = source == Some(CRATES_IO);
    // `/` is the old way of writing OR, and some manifests write lowercase `or`.
    let normalized = expression.replace('/', " OR ").replace(" or ", " OR ").replace(['(', ')'], " ");
    normalized.split(" OR ").any(|choice| {
        choice.split(" AND ").all(|license| {
            let license = license.split_whitespace().collect::<Vec<_>>().join(" ");
            ALLOWED.contains(&license.as_str()) || (unchanged && ALLOWED_UNCHANGED.contains(&license.as_str()))
        })
    })
}

#[test]
fn the_license_check_itself_works() {
    let git = Some("git+https://github.com/example/fork");
    assert!(may_ship("MIT", Some(CRATES_IO)));
    assert!(may_ship("MIT OR Apache-2.0", Some(CRATES_IO)));
    assert!(may_ship("MIT or Apache-2.0", Some(CRATES_IO)));
    assert!(may_ship("MIT/Apache-2.0", Some(CRATES_IO)));
    assert!(may_ship("(MIT OR Apache-2.0) AND Unicode-3.0", Some(CRATES_IO)));
    assert!(may_ship("GPL-3.0-or-later OR Apache-2.0", Some(CRATES_IO)));
    assert!(may_ship("MIT", git));
    assert!(may_ship("MIT", None));
    assert!(!may_ship("GPL-3.0", Some(CRATES_IO)));
    assert!(!may_ship("MIT AND GPL-3.0", Some(CRATES_IO)));
    assert!(!may_ship("LGPL-2.1-only OR GPL-3.0", Some(CRATES_IO)));
    assert!(!may_ship("AGPL-3.0-only", Some(CRATES_IO)));

    // MPL-2.0 only straight from crates.io.
    assert!(may_ship("MPL-2.0", Some(CRATES_IO)));
    assert!(may_ship("MIT AND MPL-2.0", Some(CRATES_IO)));
    assert!(!may_ship("MPL-2.0", git));
    assert!(!may_ship("MPL-2.0", None));
    assert!(!may_ship("MIT AND MPL-2.0", git));
    assert!(!may_ship("MPL-2.0 AND GPL-3.0", Some(CRATES_IO)));
}

/// Leaves out build tools and proc macros, which only run while compiling. Each maps to its license expression and its
/// source.
fn shipped_packages(metadata: &Value, root: &str, target: &Target) -> BTreeMap<String, (String, Option<String>)> {
    let packages: HashMap<&str, &Value> =
        metadata["packages"].as_array().unwrap().iter().map(|p| (p["id"].as_str().unwrap(), p)).collect();
    let nodes: HashMap<&str, &Value> =
        metadata["resolve"]["nodes"].as_array().unwrap().iter().map(|n| (n["id"].as_str().unwrap(), n)).collect();
    let start = packages.iter().find(|(_, p)| p["name"] == root).map(|(id, _)| *id).expect("the root package");
    let mut shipped = BTreeMap::new();
    let mut seen = HashSet::from([start]);
    let mut stack = vec![start];
    while let Some(id) = stack.pop() {
        // The project's own crates declare its license like any other, so one that declares none can't ship.
        let package = packages[id];
        let license = package["license"].as_str().unwrap_or("none declared").to_string();
        let source = package["source"].as_str().map(str::to_string);
        let version = package["version"].as_str().unwrap();
        shipped.insert(format!("{} {version}", package["name"].as_str().unwrap()), (license, source));
        for dep in nodes[id]["deps"].as_array().unwrap() {
            let dep_id = dep["pkg"].as_str().unwrap();
            let linked =
                dep["dep_kinds"].as_array().unwrap().iter().any(|kind| kind["kind"].is_null() && target.uses(kind));
            if linked && !is_proc_macro(packages[dep_id]) && seen.insert(dep_id) {
                stack.push(dep_id);
            }
        }
    }
    shipped
}

struct Target {
    name: &'static str,
    cfgs: Vec<Cfg>,
}

impl Target {
    fn new(name: &'static str) -> Self {
        let output = Command::new("rustc").args(["--print", "cfg", "--target", name]).output().expect("running rustc");
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        let cfgs = String::from_utf8(output.stdout).unwrap().lines().map(|cfg| cfg.parse().unwrap()).collect();
        Self { name, cfgs }
    }

    /// Whether a build for it uses a dependency declared as `kind` says.
    fn uses(&self, kind: &Value) -> bool {
        let Some(platform) = kind["target"].as_str() else { return true };
        platform.parse::<Platform>().unwrap().matches(self.name, &self.cfgs)
    }
}

/// Add each platform here as it starts shipping.
///
/// It can't see what ships without being a crate in the graph:
/// - Velopack's prebuilt programs, which are MIT. `docs/decisions/linux-appimage.md` has the `AppImage` runtime's
///   libfuse.
/// - Ghostty's terminal core, which the build script of `libghostty-vt-sys` builds, with the libraries Ghostty's
///   `deps/libghostty-vt-third-party.json` lists, which are under MIT, Apache-2.0, BSD-3-Clause and Unicode-3.0.
/// - ONNX Runtime's library, which the Windows and Linux packages carry, from Microsoft's `Microsoft.ML.OnnxRuntime`
///   package, which `tools/onnxruntime-fetch.sh` pins. It's under MIT, with Eigen inside it under MPL-2.0, as
///   `docs/decisions/onnxruntime-with-eigen.md` says.
#[test]
fn only_allowed_licenses_ship() {
    const DESKTOP: &[&str] = &[
        "aarch64-apple-darwin",
        "x86_64-apple-darwin",
        "x86_64-unknown-linux-gnu",
        "aarch64-unknown-linux-gnu",
        "x86_64-pc-windows-msvc",
        "aarch64-pc-windows-msvc",
    ];
    for (roots, targets) in
        [(&["desktop", "worker-app", "daemon", "cli"][..], DESKTOP), (&["mobile-ios"], &["aarch64-apple-ios"])]
    {
        for target in targets.iter().map(|name| Target::new(name)) {
            for root in roots {
                let shipped = shipped_packages(metadata(), root, &target);
                assert!(shipped.len() > 1, "{root} on {} should have dependencies", target.name);
                let bad: BTreeMap<_, _> = shipped
                    .into_iter()
                    .filter(|(_, (license, source))| !may_ship(license, source.as_deref()))
                    .collect();
                assert!(bad.is_empty(), "{root} on {} would ship licenses we can't: {bad:#?}", target.name);
            }
        }
    }
}

/// Folders `.gitignore` leaves out, which can hold what's installed or built, licenses and all.
const NOT_IN_THE_REPO: &[&str] = &["target", "node_modules", "dist"];

fn is_license(name: &str) -> bool {
    let name = name.to_lowercase();
    let (stem, extension) = name.split_once('.').unwrap_or((&name, ""));
    let kinds = ["license", "licence", "copying", "notice", "unlicense"];
    let named = kinds
        .iter()
        .any(|kind| stem.strip_prefix(kind).is_some_and(|rest| rest.is_empty() || rest.starts_with(['-', '_'])));
    named && ["", "md", "txt", "rst", "lesser", "lib"].contains(&extension)
}

fn license_folders(root: &Path, dir: &Path, found: &mut Vec<PathBuf>) {
    // A folder that's gone by the time it's read, such as one `tools/file-icons/update.py` works in, holds nothing.
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Ok(kind) = entry.file_type() else { continue };
        if kind.is_dir() && !name.starts_with('.') && !NOT_IN_THE_REPO.contains(&name.as_str()) {
            license_folders(root, &entry.path(), found);
        } else if kind.is_file() && is_license(&name) {
            found.push(dir.strip_prefix(root).unwrap().to_path_buf());
        }
    }
}

#[test]
fn a_license_is_known_by_its_name() {
    for name in ["LICENSE", "LICENSE-MIT", "LICENSE_APACHE.txt", "LICENSE.md", "COPYING.LESSER", "NOTICE", "UNLICENSE"]
    {
        assert!(is_license(name), "{name}");
    }
    for name in ["license.svg", "licenses.md", "notices.rs", "README.md"] {
        assert!(!is_license(name), "{name}");
    }
}

#[test]
fn files_kept_from_elsewhere_ship_with_an_allowed_license() {
    let metadata = workspace();
    let root = Path::new(metadata["workspace_root"].as_str().unwrap());
    for (dir, file, license, words) in VENDORED {
        assert!(may_ship(license, None), "{dir} is under {license}, which can't ship");
        let text = std::fs::read_to_string(root.join(dir).join(file)).unwrap_or_default();
        let missing: Vec<_> = words.iter().filter(|words| !text.contains(*words)).collect();
        assert!(missing.is_empty(), "{dir}/{file} isn't the {license} license it's listed as: no {missing:?}");
    }
    let mut found = Vec::new();
    license_folders(root, root, &mut found);
    let listed = |dir: &PathBuf| VENDORED.iter().any(|(listed, ..)| Path::new(listed) == dir);
    let missed: Vec<_> = VENDORED.iter().filter(|(dir, ..)| !found.iter().any(|f| Path::new(dir) == f)).collect();
    assert!(missed.is_empty(), "the search for licenses didn't find these, so it isn't looking properly: {missed:?}");
    // The repo's own license, at its root, is the only one that isn't someone else's.
    let unlisted: Vec<_> = found.iter().filter(|dir| !dir.as_os_str().is_empty() && !listed(dir)).collect();
    assert!(unlisted.is_empty(), "someone else's files, so add them to `VENDORED`: {unlisted:?}");
}
