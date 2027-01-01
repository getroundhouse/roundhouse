use std::fs::File;
use std::io;
use std::path::{Component, Path, PathBuf};

use protocol::paths::{DaemonFiles, cli_file, daemon_file, worker_file};

#[derive(Debug, thiserror::Error)]
pub(super) enum UnpackError {
    #[error("couldn't unpack the archive: {0}")]
    Io(#[from] io::Error),
    #[error("the archive doesn't hold {0}")]
    Missing(String),
    #[error("the archive holds {name} as something other than a file")]
    NotAFile { name: String },
    #[error("the archive holds {path}, which isn't in the folder it's unpacked into")]
    Outside { path: String },
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Unpacked {
    pub(super) daemon: DaemonFiles,
    pub(super) cli: PathBuf,
}

/// `into` is made afresh, and holds only the release's programs and the bundle a daemon ships in, whatever else
/// the archive has. The daemon is the one that ships beside the command line there, as placing the build takes it.
pub(super) fn unpack(archive: &Path, into: &Path) -> Result<Unpacked, UnpackError> {
    let _ = std::fs::remove_dir_all(into);
    private_files::create_dir_all(into)?;
    let mut entries = tar::Archive::new(flate2::read::GzDecoder::new(File::open(archive)?));
    for entry in entries.entries()? {
        let mut entry = entry?;
        let path = entry.path()?.into_owned();
        let kind = entry.header().entry_type();
        match Held::at(&path)? {
            None => {}
            Some(Held::Program(name)) if kind.is_file() => write(&mut entry, &into.join(name), true)?,
            Some(Held::InBundle(below)) if kind.is_dir() => private_files::create_dir_all(&into.join(below))?,
            Some(Held::InBundle(below)) if kind.is_file() => {
                let to = into.join(below);
                // An archive needn't hold an entry for each folder.
                private_files::create_dir_all(to.parent().unwrap_or(into))?;
                let runs = entry.header().mode()? & 0o111 != 0;
                write(&mut entry, &to, runs)?;
            }
            // A link could name anything on this machine, and a bundle with one isn't copied when it's placed.
            Some(Held::Program(_) | Held::InBundle(_)) => {
                return Err(UnpackError::NotAFile { name: path.display().to_string() });
            }
        }
    }
    let cli = into.join(cli_file());
    let daemon = DaemonFiles::beside(&cli, Path::is_file);
    for (program, name) in [(daemon.program(), DaemonFiles::shipped_name()), (cli.clone(), cli_file())] {
        if !program.is_file() {
            return Err(UnpackError::Missing(name));
        }
    }
    let worker = daemon.worker();
    if !worker.is_file() {
        return Err(UnpackError::Missing(worker.strip_prefix(into).unwrap_or(&worker).display().to_string()));
    }
    Ok(Unpacked { daemon, cli })
}

/// What the hub takes from the archive, by where an entry is in it.
enum Held {
    /// One of the programs, at the top.
    Program(String),
    /// The daemon's bundle or anything in it, by its path from the top.
    InBundle(PathBuf),
}

impl Held {
    /// Fails for a path that names the bundle and then leaves it, such as through `..`.
    fn at(path: &Path) -> Result<Option<Self>, UnpackError> {
        // As `tar` from inside the folder writes it, with or without a `./` first.
        let mut parts = path.components().filter(|part| *part != Component::CurDir);
        let Some(Component::Normal(top)) = parts.next() else { return Ok(None) };
        let below: Vec<_> = parts.collect();
        if top == DaemonFiles::bundle_in(Path::new("")).whole() {
            if below.iter().any(|part| !matches!(part, Component::Normal(_))) {
                return Err(UnpackError::Outside { path: path.display().to_string() });
            }
            return Ok(Some(Self::InBundle(Path::new(top).join(below.iter().collect::<PathBuf>()))));
        }
        let program = [daemon_file(), worker_file(), cli_file()].into_iter().find(|program| top == program.as_str());
        Ok(program.filter(|_| below.is_empty()).map(Self::Program))
    }
}

/// Only the hub's user can open it, as everything else in its data directory.
fn write(holds: &mut impl io::Read, to: &Path, runs: bool) -> io::Result<()> {
    let mut options = if runs { private_files::program_options() } else { private_files::file_options() };
    io::copy(holds, &mut options.write(true).create_new(true).open(to)?).map(drop)
}

#[cfg(test)]
mod tests {
    use local_hub::Shipped;
    use process::testing::files_under;

    use super::super::release_archive::ReleaseArchive;
    use super::*;

    /// What unpacking `archive` gives, in a folder `into` of a directory that holds only the archive.
    fn unpacked(archive: ReleaseArchive) -> (tempfile::TempDir, Result<Unpacked, UnpackError>) {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("archive");
        std::fs::write(&file, archive.bytes()).unwrap();
        let unpacked = unpack(&file, &dir.path().join("into"));
        (dir, unpacked)
    }

    fn programs() -> ReleaseArchive {
        ReleaseArchive::new()
            .program(&daemon_file(), b"the daemon")
            .program(&worker_file(), b"the worker")
            .program(&cli_file(), b"the command line")
    }

    /// A bundle whose program holds `program`, and where it was made.
    fn shipped_bundle(program: &[u8]) -> (tempfile::TempDir, DaemonFiles) {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("program");
        std::fs::write(&source, program).unwrap();
        let bundle = Shipped::Bundle.install(&source, &dir.path().join("release")).unwrap();
        (dir, bundle)
    }

    fn bundle_name() -> String {
        DaemonFiles::bundle_in(Path::new("")).whole().display().to_string()
    }

    fn names_in(dir: &Path) -> Vec<String> {
        let names = std::fs::read_dir(dir).unwrap().map(|entry| entry.unwrap().file_name());
        let mut names: Vec<_> = names.map(|name| name.to_string_lossy().into_owned()).collect();
        names.sort();
        names
    }

    #[test]
    fn a_release_s_programs_and_the_whole_of_its_bundle_are_unpacked_and_nothing_else_an_archive_holds() {
        let (_made_in, shipped) = shipped_bundle(b"the bundle's program");
        let (daemon, cli) = (daemon_file(), cli_file());
        let archive = ReleaseArchive::new()
            .program(&format!("./{daemon}"), b"the daemon")
            .program(&worker_file(), b"the worker")
            .program(&cli, b"the command line")
            .folder(shipped.whole())
            .file("README", b"")
            .program(&format!("workers/{daemon}"), b"")
            .program(&format!("../{daemon}"), b"")
            .program("Another.app/Contents/MacOS/Another", b"");

        let (dir, unpacked) = unpacked(archive);

        let into = dir.path().join("into");
        let plain = DaemonFiles::Program(into.join(&daemon));
        let bundle = DaemonFiles::bundle_in(&into);
        let beside = if cfg!(target_os = "macos") { bundle.clone() } else { plain.clone() };
        assert_eq!(unpacked.unwrap(), Unpacked { daemon: beside, cli: into.join(&cli) });
        let mut held = [bundle_name(), cli.clone(), daemon, worker_file()];
        held.sort();
        assert_eq!(names_in(&into), held);
        assert_eq!(files_under(bundle.whole()), files_under(shipped.whole()));
        assert_eq!(std::fs::read_to_string(bundle.program()).unwrap(), "the bundle's program");
        assert_eq!(std::fs::read_to_string(bundle.worker()).unwrap(), "the bundle's program");
        assert_eq!(std::fs::read_to_string(plain.worker()).unwrap(), "the worker");
        assert_eq!(std::fs::read_to_string(plain.program()).unwrap(), "the daemon");
        assert_eq!(std::fs::read_to_string(into.join(cli)).unwrap(), "the command line");
        assert_eq!(names_in(dir.path()), ["archive", "into"]);
    }

    #[test]
    fn an_archive_with_a_link_or_a_path_out_of_the_bundle_or_without_a_program_is_refused() {
        type Refusal = fn(&UnpackError) -> bool;
        let not_a_file: Refusal = |refused| matches!(refused, UnpackError::NotAFile { .. });
        let outside: Refusal = |refused| matches!(refused, UnpackError::Outside { .. });
        let no_daemon: Refusal = |refused| {
            let shipped = if cfg!(target_os = "macos") { bundle_name() } else { daemon_file() };
            matches!(refused, UnpackError::Missing(program) if *program == shipped)
        };
        let no_cli: Refusal = |refused| matches!(refused, UnpackError::Missing(program) if *program == cli_file());
        let in_bundle = |below: &str| format!("{}/{below}", bundle_name());
        let only_the_cli = || ReleaseArchive::new().program(&cli_file(), b"");
        let mut refused = vec![
            ("a program that's a link", only_the_cli().link(&daemon_file()), not_a_file),
            ("a worker that's a link", only_the_cli().link(&worker_file()), not_a_file),
            (
                "no worker",
                only_the_cli().program(&daemon_file(), b""),
                |e| matches!(e, UnpackError::Missing(name) if *name == worker_file()),
            ),
            ("a link in the bundle", programs().link(&in_bundle("Contents/MacOS/link")), not_a_file),
            ("a link for the bundle", programs().link(&bundle_name()), not_a_file),
            ("a path out of the bundle", programs().program(&in_bundle("../../outside"), b""), outside),
            ("no daemon", only_the_cli(), no_daemon),
            ("no command line", ReleaseArchive::new().program(&daemon_file(), b""), no_cli),
        ];
        // Only a Mac takes its daemon from a bundle.
        if cfg!(target_os = "macos") {
            let bundle = DaemonFiles::bundle_in(Path::new(""));
            let missing = programs().program(bundle.program().to_str().unwrap(), b"hub");
            refused.push(("only a plain worker for a bundled hub", missing, |e| {
                matches!(e, UnpackError::Missing(name) if Path::new(name) == DaemonFiles::bundle_in(Path::new("")).worker())
            }));
        } else {
            let (_made_in, shipped) = shipped_bundle(b"the bundle's program");
            refused.push(("only a bundle for a daemon", only_the_cli().folder(shipped.whole()), no_daemon));
        }

        for (what, archive, is_expected) in refused {
            let (dir, unpacked) = unpacked(archive);

            let refused = unpacked.expect_err(what);
            assert!(is_expected(&refused), "{what}: {refused}");
            assert_eq!(names_in(dir.path()), ["archive", "into"], "{what}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn what_is_unpacked_is_only_its_user_s_and_a_file_in_the_bundle_runs_only_if_the_archive_s_does() {
        use std::os::unix::fs::PermissionsExt as _;
        let (_made_in, shipped) = shipped_bundle(b"the bundle's program");

        let (dir, unpacked) = unpacked(programs().folder(shipped.whole()));

        let Unpacked { cli, .. } = unpacked.unwrap();
        let into = dir.path().join("into");
        let bundle = DaemonFiles::bundle_in(&into);
        let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        for only_its_user_runs in [
            &into,
            &into.join(daemon_file()),
            &into.join(worker_file()),
            &cli,
            &bundle.whole().join("Contents"),
            &bundle.program(),
            &bundle.worker(),
        ] {
            assert_eq!(mode(only_its_user_runs), 0o700, "{}", only_its_user_runs.display());
        }
        assert_eq!(mode(&bundle.whole().join("Contents").join("Info.plist")), 0o600);
    }

    /// A Mac's release packs its archive with the system's `tar`, as `tools/publish/src/package/archive.rs`
    /// runs it here. The bundle's program is a binary, which keeps its part of the seal inside it. The seal is checked
    /// without running it, since a Mac tells whoever is at its screen that a bundle it won't run is damaged.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_bundle_out_of_an_archive_the_system_s_tar_packed_is_whole_and_still_sealed() {
        use std::os::unix::fs::PermissionsExt as _;
        use std::path::Path;
        use std::process::Command;
        let binary = Path::new(env!("CARGO_BIN_FILE_ENVIRONMENT_PRINTER_environment_printer"));
        let dir = tempfile::tempdir().unwrap();
        let release = dir.path().join("release");
        let shipped = Shipped::Bundle.install(binary, &release).unwrap();
        std::fs::write(release.join(cli_file()), "the command line").unwrap();
        let archive = dir.path().join("archive");
        let mut tar = Command::new("tar");
        tar.env("COPYFILE_DISABLE", "1").arg("-czf").arg(&archive).arg("-C").arg(&release);
        let packed = tar.args([bundle_name(), cli_file()]).output().unwrap();
        assert!(packed.status.success(), "{}", String::from_utf8_lossy(&packed.stderr));

        let unpacked = unpack(&archive, &dir.path().join("into")).unwrap();

        let bundle = unpacked.daemon;
        assert_eq!(files_under(bundle.whole()), files_under(shipped.whole()));
        for program in [bundle.program(), bundle.worker()] {
            let mode = std::fs::metadata(&program).unwrap().permissions().mode();
            assert_ne!(mode & 0o100, 0, "{} can't be run: {mode:o}", program.display());
        }
        let verified =
            Command::new("codesign").args(["--verify", "--deep", "--strict"]).arg(bundle.whole()).output().unwrap();
        assert!(verified.status.success(), "{}", String::from_utf8_lossy(&verified.stderr));
    }
}
