use std::path::Path;

use crate::error::Error;
use crate::git::Git;
use crate::patch::{Patched, drop_patch, patch};
use crate::patches::PatchName;
use crate::pin::Pin;
use crate::sync::{Synced, sync};
use crate::versions::Versions;

const USAGE: &str = "usage: third-party-sync [<copy> [patch <name> | drop <name>]]

    third-party-sync                     Brings each copy and our patches to the release its pin names, and moves
                                         the versions in Cargo.toml that a copy's pin moves.
    third-party-sync <copy>              Does the same for one copy, such as gpui-kit, in third_party/<copy>.
    third-party-sync <copy> patch <name> Records our changes to the copy in third_party/<copy>/patches/<name>.patch,
                                         putting the change's notice in each file it changes.
    third-party-sync <copy> drop <name>  Takes <name>.patch out of the copy and deletes its file.";

/// Returns whether the command finished cleanly. An error is said with the copy it was in.
pub fn run(git: &Git, root: &Path, pins: &[Pin], args: &[String]) -> bool {
    let Some((name, rest)) = args.split_first() else {
        return pins.iter().all(|pin| in_copy(pin, || synced(git, root, pin)));
    };
    let Some(pin) = pins.iter().find(|pin| pin.name == *name) else {
        let names: Vec<&str> = pins.iter().map(|pin| pin.name.as_str()).collect();
        eprintln!("There's no copy named {name}. The copies are {}.\n\n{USAGE}", names.join(", "));
        return false;
    };
    match rest {
        [] => in_copy(pin, || synced(git, root, pin)),
        [command, patch_name] if command == "patch" => in_copy(pin, || {
            let patch_name = PatchName::parse(patch_name)?;
            let patched = patch(git, root, pin, &patch_name)?;
            say_patched(pin, &patch_name, &patched);
            Ok(true)
        }),
        [command, patch_name] if command == "drop" => in_copy(pin, || {
            let patch_name = PatchName::parse(patch_name)?;
            drop_patch(git, root, pin, &patch_name)?;
            println!("Dropped {}/{}.", pin.patches(), patch_name.file_name());
            Ok(true)
        }),
        _ => {
            eprintln!("{USAGE}");
            false
        }
    }
}

/// Whether `run` finished cleanly, saying an error with the copy it was in.
fn in_copy(pin: &Pin, run: impl FnOnce() -> Result<bool, Error>) -> bool {
    run().unwrap_or_else(|error| {
        eprintln!("{}: {error}", pin.folder());
        false
    })
}

fn synced(git: &Git, root: &Path, pin: &Pin) -> Result<bool, Error> {
    sync(git, root, pin).map(|synced| say_synced(pin, synced))
}

fn say_synced(pin: &Pin, synced: Synced) -> bool {
    let say_moved = |moved: Option<Versions>| {
        if let Some(Versions { kit, gpui }) = moved {
            println!("gpui-kit and gpui_platform_apple are on {kit} and {gpui} now.");
        }
    };
    let (copy, patches) = (pin.copy(), pin.patches());
    match synced {
        Synced::Brought { moved, dropped } => {
            println!("{copy} is on {} now.", pin.release);
            for name in dropped {
                println!("Dropped {patches}/{} (now upstream).", name.file_name());
            }
            say_moved(moved);
            true
        }
        Synced::Already { moved } => {
            println!("{copy} is on {} already.", pin.release);
            say_moved(moved);
            true
        }
        Synced::Unsettled { patch, files } => {
            eprintln!("Bringing {patches}/{} onto {} stopped with conflicts in:", patch.file_name(), pin.release);
            for path in files {
                eprintln!("    {copy}/{path}");
            }
            eprintln!(
                "Where both changed the same lines, git marked them in the file. Where one side deleted a file the \
                 other\nchanged, or the file isn't text, it's as one side left it, with nothing marked. Settle each \
                 in {copy},\nthen run `cargo run -p third-party-sync -- {}` again to write {} and apply any patches \
                 after it.",
                pin.name,
                patch.file_name()
            );
            false
        }
    }
}

fn say_patched(pin: &Pin, name: &PatchName, patched: &Patched) {
    let file = format!("{}/{}", pin.patches(), name.file_name());
    match patched {
        Patched::Added => println!("Wrote {file}."),
        Patched::Updated => println!("Updated {file}."),
        Patched::Already => println!("{file} has those changes already."),
    }
}
