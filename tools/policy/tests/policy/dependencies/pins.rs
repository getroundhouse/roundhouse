use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

use ring::digest::{SHA256, digest};
use serde_json::Value;
use third_party_sync::{Git, Pin};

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
