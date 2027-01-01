//! Picks the test binaries and modules that run on a Mac.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use cargo_metadata::{Package, TargetKind as CargoKind};

use super::cfg::{self, FileDifference};

/// Desktop UI tests use the Mac's GPUI backend. Agent contract tests run each harness's Mac build.
const WHOLE: &[&str] = &["desktop::ui", "agents-managed::contracts"];

pub(crate) struct Tests(BTreeMap<String, BTreeSet<String>>);

impl Tests {
    pub(crate) fn from_workspace(packages: &[Package]) -> Result<Self> {
        Ok(Self(select(&targets_from(packages))?))
    }

    pub(crate) fn packages(&self) -> BTreeSet<&str> {
        // Nextest names a library by its package and other binaries by package::target.
        let mut packages: BTreeSet<_> =
            self.0.keys().map(|id| id.split_once("::").map_or(id.as_str(), |(p, _)| p)).collect();
        // Both Mac runs share the build, including daemon::e2e for the tests that open apps.
        packages.insert("daemon");
        // Selecting these build dependencies keeps Cargo's debug settings the same as in the workspace build.
        packages.extend(["board-files", "libvpx-build", "windows-resources"]);
        packages
    }

    pub(crate) fn filterset(&self) -> String {
        // The galleries' approved images differ on the Mac VM.
        format!("({}) & not test(/^gallery::/)", super::filter::format(&self.0))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TargetKind {
    Lib,
    Bin,
    Test,
}

struct TargetInfo {
    binary_id: String,
    kind: TargetKind,
    src_path: PathBuf,
    module_folder: PathBuf,
}

impl TargetInfo {
    fn new(package: &str, name: &str, kind: TargetKind, src_path: PathBuf) -> Self {
        let binary_id = match kind {
            TargetKind::Test => format!("{package}::{name}"),
            TargetKind::Bin => format!("{package}::bin/{name}"),
            TargetKind::Lib => package.to_string(),
        };
        let module_folder = module_folder(&src_path);
        Self { binary_id, kind, src_path, module_folder }
    }
}

fn targets_from(packages: &[Package]) -> Vec<TargetInfo> {
    let mut targets = Vec::new();
    for package in packages {
        // A library with `test = false` builds for its callers but has no binary for nextest to select.
        for target in package.targets.iter().filter(|target| target.test) {
            let kind = if target.is_kind(CargoKind::Test) {
                TargetKind::Test
            } else if target.is_kind(CargoKind::Bin) {
                TargetKind::Bin
            } else if target.is_kind(CargoKind::Lib) || target.is_kind(CargoKind::ProcMacro) {
                TargetKind::Lib
            } else {
                continue;
            };
            targets.push(TargetInfo::new(
                &package.name,
                &target.name,
                kind,
                target.src_path.clone().into_std_path_buf(),
            ));
        }
    }
    targets
}

/// For each nextest binary ID, the module paths whose tests run on a Mac, where `""` means every test in the binary.
fn select(targets: &[TargetInfo]) -> Result<BTreeMap<String, BTreeSet<String>>> {
    let roots: HashSet<&Path> = targets.iter().map(|target| target.src_path.as_path()).collect();
    let mut chosen: BTreeMap<String, BTreeSet<String>> =
        WHOLE.iter().map(|binary| ((*binary).to_string(), BTreeSet::from([String::new()]))).collect();

    for target in targets {
        // All the desktop renderer's unit tests are in gallery::, which the filter excludes.
        // Skip linking that library test binary. Integration tests have their own IDs.
        if target.binary_id == "desktop-scenes" {
            continue;
        }
        let mut files = vec![target.src_path.clone()];
        collect_rust_files(&target.module_folder, &mut files)?;

        for file in files {
            if file != target.src_path
                && (roots.contains(file.as_path()) || owner(&file, targets) != Some(target.module_folder.as_path()))
            {
                continue;
            }
            let source = fs::read_to_string(&file).with_context(|| format!("reading {}", file.display()))?;
            let diff = cfg::analyze(&source).with_context(|| format!("analyzing {}", file.display()))?;
            apply_difference(target, &file, diff, &mut chosen);
        }
    }

    Ok(chosen)
}

/// The folder a target's modules live in: beside its root file, or in a folder named for it.
fn module_folder(src_path: &Path) -> PathBuf {
    let parent = src_path.parent().unwrap_or_else(|| Path::new(""));
    let file_name = src_path.file_name().and_then(OsStr::to_str);
    if matches!(file_name, Some("lib.rs" | "main.rs" | "mod.rs")) {
        parent.to_path_buf()
    } else if let Some(stem) = src_path.file_stem() {
        parent.join(stem)
    } else {
        parent.to_path_buf()
    }
}

fn collect_rust_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    if !dir.is_dir() {
        return Ok(());
    }
    for entry in fs::read_dir(dir).with_context(|| format!("reading directory {}", dir.display()))? {
        let entry = entry.with_context(|| format!("reading entry in {}", dir.display()))?;
        let path = entry.path();
        if path.is_dir() {
            collect_rust_files(&path, out)?;
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
    Ok(())
}

/// The module folder that holds `file` most closely, which is the target it belongs to.
fn owner<'a>(file: &Path, targets: &'a [TargetInfo]) -> Option<&'a Path> {
    targets
        .iter()
        .map(|target| target.module_folder.as_path())
        .filter(|folder| file.starts_with(folder))
        .max_by_key(|folder| folder.components().count())
}

fn apply_difference(
    target: &TargetInfo,
    file: &Path,
    diff: FileDifference,
    chosen: &mut BTreeMap<String, BTreeSet<String>>,
) {
    if diff == FileDifference::None {
        return;
    }
    let entry = chosen.entry(target.binary_id.clone()).or_default();
    match target.kind {
        TargetKind::Lib | TargetKind::Bin => {
            let module =
                if file == target.src_path { String::new() } else { folder_module(&target.module_folder, file) };
            entry.insert(module);
        }
        TargetKind::Test => apply_test_difference(target, file, diff, entry),
    }
}

/// For integration test binaries (`tests/<name>/main.rs`), each top-level file is an independent test module, so a
/// `#[cfg(...)] mod foo;` in `main.rs` or a `cfg` in `foo.rs` selects only `foo` unless it's shared `support` code.
fn apply_test_difference(target: &TargetInfo, file: &Path, diff: FileDifference, selected: &mut BTreeSet<String>) {
    if file == target.src_path {
        match diff {
            FileDifference::None => {}
            FileDifference::WholeFile => {
                selected.insert(String::new());
            }
            FileDifference::OnlyModules(modules) => {
                for module in modules {
                    insert_test_module(selected, module);
                }
            }
        }
        return;
    }

    let module = if file.parent() == Some(target.module_folder.as_path()) {
        file.file_stem().and_then(OsStr::to_str).unwrap_or("").to_string()
    } else {
        folder_module(&target.module_folder, file)
    };
    insert_test_module(selected, module);
}

fn insert_test_module(selected: &mut BTreeSet<String>, module: String) {
    if module.is_empty() || module == "support" || module.starts_with("support::") {
        selected.insert(String::new());
    } else {
        selected.insert(module);
    }
}

fn folder_module(module_folder: &Path, file: &Path) -> String {
    let Some(parent) = file.parent() else { return String::new() };
    let Ok(relative) = parent.strip_prefix(module_folder) else { return String::new() };
    relative.components().map(|component| component.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("::")
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::fs;
    use std::path::Path;

    use tempfile::TempDir;

    use super::{TargetInfo, TargetKind, Tests, select};

    const MAC: &str = "#[cfg(target_os = \"macos\")]\nfn mac() {}\n";
    const SAME: &str = "fn everywhere() {}\n";

    fn run(files: &[(&str, &str)], targets: &[(TargetKind, &str, &str)]) -> BTreeMap<String, BTreeSet<String>> {
        let dir = TempDir::new().unwrap();
        for (path, text) in files {
            let full = dir.path().join(path);
            fs::create_dir_all(full.parent().unwrap()).unwrap();
            fs::write(full, text).unwrap();
        }
        let targets: Vec<_> = targets
            .iter()
            .map(|(kind, name, src)| TargetInfo::new("hub", name, *kind, dir.path().join(Path::new(src))))
            .collect();
        let mut chosen = select(&targets).unwrap();
        for binary in super::WHOLE {
            chosen.remove(*binary);
        }
        chosen
    }

    fn set(items: &[&str]) -> BTreeSet<String> {
        items.iter().map(|item| (*item).to_string()).collect()
    }

    #[test]
    fn a_mac_build_selects_each_package_once_across_libraries_binaries_and_integration_tests() {
        let tests = Tests(BTreeMap::from([
            ("browser".to_string(), set(&[""])),
            ("browser::browser".to_string(), set(&["real_chrome"])),
            ("cli::bin/roundhouse".to_string(), set(&["service"])),
            ("desktop::ui".to_string(), set(&[""])),
        ]));
        assert_eq!(
            tests.packages(),
            BTreeSet::from(["board-files", "browser", "cli", "daemon", "desktop", "libvpx-build", "windows-resources"])
        );
    }

    #[test]
    fn a_library_file_that_differs_takes_in_its_folder_and_not_the_rest() {
        let chosen = run(
            &[
                ("src/lib.rs", SAME),
                ("src/watch/mod.rs", SAME),
                ("src/watch/system.rs", MAC),
                ("src/watch/tests.rs", SAME),
                ("src/other.rs", SAME),
            ],
            &[(TargetKind::Lib, "hub", "src/lib.rs")],
        );
        assert_eq!(chosen, BTreeMap::from([("hub".to_string(), set(&["watch"]))]));
    }

    #[test]
    fn a_file_at_a_library_targets_root_takes_in_the_whole_target() {
        for root_file in ["src/lib.rs", "src/dock.rs"] {
            let files = [
                ("src/lib.rs", if root_file == "src/lib.rs" { MAC } else { SAME }),
                ("src/dock.rs", if root_file == "src/dock.rs" { MAC } else { SAME }),
            ];
            let chosen = run(&files, &[(TargetKind::Lib, "hub", "src/lib.rs")]);
            assert_eq!(chosen, BTreeMap::from([("hub".to_string(), set(&[""]))]), "{root_file}");
        }
    }

    #[test]
    fn each_file_counts_for_the_target_it_belongs_to() {
        let chosen = run(
            &[
                ("src/lib.rs", SAME),
                ("src/bin/tool/main.rs", SAME),
                ("src/bin/tool/helper.rs", MAC),
                ("src/bin/other.rs", MAC),
                ("tests/e2e/main.rs", SAME),
                ("tests/e2e/awake/mod.rs", MAC),
            ],
            &[
                (TargetKind::Lib, "hub", "src/lib.rs"),
                (TargetKind::Bin, "tool", "src/bin/tool/main.rs"),
                (TargetKind::Bin, "other", "src/bin/other.rs"),
                (TargetKind::Test, "e2e", "tests/e2e/main.rs"),
            ],
        );
        assert_eq!(
            chosen,
            BTreeMap::from([
                ("hub::bin/other".to_string(), set(&[""])),
                ("hub::bin/tool".to_string(), set(&[""])),
                ("hub::e2e".to_string(), set(&["awake"])),
            ])
        );
    }

    #[test]
    fn integration_test_top_level_modules_and_cfg_mods_stay_narrow() {
        let chosen = run(
            &[
                (
                    "tests/e2e/main.rs",
                    "mod plain;\nmod hub_copies;\n#[cfg(target_os = \"macos\")]\nmod staying_awake;\n",
                ),
                ("tests/e2e/plain.rs", SAME),
                ("tests/e2e/hub_copies.rs", MAC),
                ("tests/e2e/staying_awake.rs", SAME),
            ],
            &[(TargetKind::Test, "e2e", "tests/e2e/main.rs")],
        );
        assert_eq!(chosen, BTreeMap::from([("hub::e2e".to_string(), set(&["hub_copies", "staying_awake"]))]));
    }

    #[test]
    fn integration_test_support_code_takes_in_the_whole_binary() {
        let chosen = run(
            &[
                ("tests/e2e/main.rs", "mod plain;\nmod support;\n"),
                ("tests/e2e/plain.rs", SAME),
                ("tests/e2e/support/mod.rs", MAC),
            ],
            &[(TargetKind::Test, "e2e", "tests/e2e/main.rs")],
        );
        assert_eq!(chosen, BTreeMap::from([("hub::e2e".to_string(), set(&[""]))]));
    }

    #[test]
    fn code_that_is_the_same_on_every_unix_doesnt_count() {
        let chosen = run(
            &[("src/lib.rs", SAME), ("src/process/unix.rs", "#[cfg(unix)]\nfn spawn() {}\n")],
            &[(TargetKind::Lib, "hub", "src/lib.rs")],
        );
        assert_eq!(chosen, BTreeMap::new());
    }
}
