use std::fs::{File, Metadata};
use std::io;
use std::path::Path;

/// Anyone can run the copy, as they can an installed program. It's signed as the original is, since a Mach-O binary
/// carries its signature inside.
pub fn copy_program(original: &Path, copy: &Path) -> io::Result<()> {
    write(original, copy, |_| true)
}

/// Makes `copy`, with every file as runnable as it was. A sealed bundle's copy is sealed, since a Mac's bundle keeps
/// its seal in its own files and in its program. Anything that's neither a file nor a folder, such as a link, fails it,
/// since a copy without one wouldn't be the folder.
pub fn copy_folder(original: &Path, copy: &Path) -> io::Result<()> {
    std::fs::create_dir(copy)?;
    for entry in std::fs::read_dir(original)? {
        let entry = entry?;
        let (from, to) = (entry.path(), copy.join(entry.file_name()));
        let kind = entry.file_type()?;
        if kind.is_dir() {
            copy_folder(&from, &to)?;
        } else if kind.is_file() {
            write(&from, &to, can_run)?;
        } else {
            return Err(io::Error::other(format!("{} is neither a file nor a folder", from.display())));
        }
    }
    Ok(())
}

/// Copies only the contents, so a quarantine mark on the original doesn't follow, which `std::fs::copy` brings on a
/// Mac. Closes the file, which Linux needs before it will run it.
fn write(original: &Path, copy: &Path, runs: impl FnOnce(&Metadata) -> bool) -> io::Result<()> {
    let mut from = File::open(original)?;
    let mut file = File::create(copy)?;
    io::copy(&mut from, &mut file)?;
    if runs(&from.metadata()?) {
        let_run(&file)?;
    }
    // Before it's put in place, so a crash can't leave a partial copy there.
    file.sync_all()
}

#[cfg(unix)]
fn let_run(file: &File) -> io::Result<()> {
    file.set_permissions(std::os::unix::fs::PermissionsExt::from_mode(0o755))
}

/// Windows runs a file by its name's extension.
#[cfg(windows)]
#[expect(clippy::unnecessary_wraps, reason = "it takes the place of Unix's, which can fail")]
fn let_run(_file: &File) -> io::Result<()> {
    Ok(())
}

#[cfg(unix)]
fn can_run(of: &Metadata) -> bool {
    std::os::unix::fs::PermissionsExt::mode(&of.permissions()) & 0o111 != 0
}

/// Windows runs a file by its name's extension, which the copy has.
#[cfg(windows)]
fn can_run(_of: &Metadata) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files_in(dir: &Path) -> Vec<(String, String)> {
        let mut files = Vec::new();
        for entry in std::fs::read_dir(dir).unwrap().map(Result::unwrap) {
            let name = entry.file_name().to_string_lossy().into_owned();
            if entry.file_type().unwrap().is_dir() {
                let below = files_in(&entry.path()).into_iter();
                files.extend(below.map(|(file, holds)| (format!("{name}/{file}"), holds)));
            } else {
                files.push((name, std::fs::read_to_string(entry.path()).unwrap()));
            }
        }
        files.sort();
        files
    }

    fn folder_in(dir: &Path) -> std::path::PathBuf {
        let original = dir.join("original");
        std::fs::create_dir_all(original.join("inner")).unwrap();
        for (file, holds) in [("top", "first"), ("inner/program", "second"), ("inner/notes", "third")] {
            std::fs::write(original.join(file), holds).unwrap();
        }
        original
    }

    #[test]
    fn a_folder_s_copy_has_every_file_in_it_and_one_already_there_is_never_added_to() {
        let dir = tempfile::tempdir().unwrap();
        let original = folder_in(dir.path());
        let copy = dir.path().join("copy");

        copy_folder(&original, &copy).unwrap();
        let again = copy_folder(&original, &copy);

        let expected = [("inner/notes", "third"), ("inner/program", "second"), ("top", "first")];
        assert_eq!(files_in(&copy), expected.map(|(file, holds)| (file.to_owned(), holds.to_owned())));
        assert_eq!(again.unwrap_err().kind(), io::ErrorKind::AlreadyExists);
    }

    #[cfg(unix)]
    #[test]
    fn a_program_s_copy_can_always_be_run_and_a_file_in_a_folder_s_only_if_the_original_can() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let original = folder_in(dir.path());
        std::fs::set_permissions(original.join("inner/program"), PermissionsExt::from_mode(0o700)).unwrap();
        let (copy, alone) = (dir.path().join("copy"), dir.path().join("alone"));

        copy_folder(&original, &copy).unwrap();
        copy_program(&original.join("inner/notes"), &alone).unwrap();

        let mode = |file: &Path| std::fs::metadata(file).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&copy.join("inner/program")), 0o755);
        assert_eq!(mode(&copy.join("inner/notes")) & 0o111, 0, "a file that couldn't be run now can");
        assert_eq!(mode(&alone), 0o755);
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_with_a_link_in_it_is_not_copied() {
        let dir = tempfile::tempdir().unwrap();
        let original = folder_in(dir.path());
        std::os::unix::fs::symlink("program", original.join("inner/link")).unwrap();

        let copied = copy_folder(&original, &dir.path().join("copy"));

        assert!(copied.is_err(), "a copy that leaves the link out, or follows it, isn't the folder");
    }

    /// The bundle's program is this test's binary, since a binary keeps its part of the seal inside it. The seal is
    /// checked without running the copy, since a Mac tells whoever is at its screen that a bundle it won't run is
    /// damaged.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_sealed_bundle_s_copy_is_sealed_and_a_mark_on_a_file_in_it_does_not_follow() {
        use std::process::Command;
        let dir = tempfile::tempdir().unwrap();
        let bundle = dir.path().join("Stand In.app");
        let program = bundle.join("Contents").join("MacOS").join("Stand In");
        crate::testing::install_bundle(&std::env::current_exe().unwrap(), &bundle, &program).unwrap();
        let quarantine = ["-w", "com.apple.quarantine", "0081;00000000;test;"];
        assert!(Command::new("xattr").args(quarantine).arg(&program).status().unwrap().success());
        let copy = dir.path().join("copy").join("Stand In.app");
        std::fs::create_dir(copy.parent().unwrap()).unwrap();

        copy_folder(&bundle, &copy).unwrap();

        let verified = Command::new("codesign").args(["--verify", "--strict"]).arg(&copy).output().unwrap();
        assert!(verified.status.success(), "{}", String::from_utf8_lossy(&verified.stderr));
        let copied_program = copy.join("Contents").join("MacOS").join("Stand In");
        let mark = Command::new("xattr").args(["-p", "com.apple.quarantine"]).arg(copied_program).output().unwrap();
        assert!(!mark.status.success(), "{}", String::from_utf8_lossy(&mark.stdout));
    }
}
