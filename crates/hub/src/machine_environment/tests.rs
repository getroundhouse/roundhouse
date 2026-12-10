use std::time::Duration;

use super::MachineEnvironment;
use super::environment::merged;
use super::login_shell::{PATH_MARKER, marked_path, read_until};

fn vars(vars: &[(&str, &str)]) -> Vec<(String, String)> {
    vars.iter().map(|(name, value)| ((*name).to_string(), (*value).to_string())).collect()
}

/// With nothing read, the `PATH` is only the hub's, and with no `PATH` at all there's none.
#[test]
fn the_profiles_path_comes_first_and_keeps_what_the_hub_had() {
    let read = vars(&[("LANG", "en_GB.UTF-8"), ("PATH", "/profile/bin:/usr/bin")]);

    let merged_with_read = merged(read, Some("/hub/bin:/usr/bin"));

    let expected = [("LANG", "en_GB.UTF-8"), ("PATH", "/profile/bin:/usr/bin:/hub/bin")];
    assert_eq!(merged_with_read, vars(&expected));
    assert_eq!(merged(Vec::new(), Some("/hub/bin")), vars(&[("PATH", "/hub/bin")]));
    assert_eq!(merged(vars(&[("LANG", "C")]), None), vars(&[("LANG", "C")]));
}

#[test]
fn a_commands_own_variables_go_over_the_machines() {
    let machine = MachineEnvironment::only(&[("LANG", "C"), ("PATH", "/bin")]);
    let mut command = std::process::Command::new("worker");

    machine.with(&vars(&[("LANG", "en_GB.UTF-8")])).apply(&mut command);

    let os = std::ffi::OsStr::new;
    let mut given: Vec<_> = command.get_envs().collect();
    given.sort();
    assert_eq!(given, [(os("LANG"), Some(os("en_GB.UTF-8"))), (os("PATH"), Some(os("/bin")))]);
}

#[test]
fn the_path_survives_whatever_rc_files_print_around_it() {
    let printed = format!("Welcome!\n{PATH_MARKER}/a:/b\n{PATH_MARKER}\nbye\n");

    assert_eq!(marked_path(printed.as_bytes()).as_deref(), Some("/a:/b"));
    assert_eq!(marked_path(b"no markers"), None);
    assert_eq!(marked_path(format!("{PATH_MARKER}{PATH_MARKER}").as_bytes()), None);
}

#[tokio::test]
async fn reading_does_not_wait_for_a_stream_something_else_is_holding_open() {
    use tokio::io::AsyncWriteExt;

    let (mut writer, reader) = tokio::io::duplex(1024);
    writer.write_all(format!("noise {PATH_MARKER}/a:/b{PATH_MARKER}").as_bytes()).await.unwrap();

    // `writer` stays open, as it would with a background process started by an rc file.
    let said = |seen: &[u8]| marked_path(seen).is_some();
    let printed = tokio::time::timeout(Duration::from_secs(1), read_until(reader, said)).await.unwrap();

    assert_eq!(marked_path(&printed).as_deref(), Some("/a:/b"));
}

#[cfg(unix)]
mod login_shell {
    use std::path::{Path, PathBuf};

    use process::Environment;
    use process::testing::{WholeEnvironment, login_shell};

    use super::super::login_shell::deadline;
    use super::super::{LoginShell, MachineEnvironment};

    const PRINTER: &str = env!("CARGO_BIN_FILE_ENVIRONMENT_PRINTER_environment_printer");

    const PROFILE: &str = "echo noise\nexport PATH=\"$HOME/profile-bin:$PATH\"\nexport BUILT_ON=\"$SET_FOR_THE_HUB, \
                           then the profile\"\nexport STARTED_IN=\"$(pwd)\"\n";

    fn home() -> tempfile::TempDir {
        let home = tempfile::tempdir().unwrap();
        std::fs::write(home.path().join(".profile"), PROFILE).unwrap();
        home
    }

    /// The stand-in, copied into a folder whose name has a space, as the daemon's copy in `Application Support` has.
    fn printer(dir: &Path) -> PathBuf {
        let folder = dir.join("with space");
        std::fs::create_dir_all(&folder).unwrap();
        let printer = folder.join("roundhoused");
        process::testing::install_program(Path::new(PRINTER), &printer).unwrap();
        printer
    }

    fn hubs(home: &Path) -> Environment {
        WholeEnvironment::for_a_test(home).set("SET_FOR_THE_HUB", "the hub's").given()
    }

    /// The profile's `PATH` entry comes before the hub's.
    #[tokio::test]
    async fn the_login_shell_builds_on_the_hubs_environment() {
        let home = home();
        let given = hubs(home.path());
        let shell = login_shell().display().to_string();
        let login = LoginShell { shell: &shell, home: Some(home.path()), given: &given };
        // The test's `PATH`, which `hubs` keeps.
        let hubs_path = std::env::var("PATH").unwrap();

        let machine = MachineEnvironment::read(Some(&login), &printer(home.path()), Some(&hubs_path)).await;

        assert_eq!(machine.get("BUILT_ON"), Some("the hub's, then the profile"));
        let started_in = machine.get("STARTED_IN").map(|dir| std::fs::canonicalize(dir).unwrap());
        assert_eq!(started_in, Some(std::fs::canonicalize(home.path()).unwrap()));
        let entries: Vec<PathBuf> = std::env::split_paths(machine.get("PATH").unwrap()).collect();
        let at = |entry: &Path| entries.iter().position(|its| its == entry);
        let hubs_first = std::env::split_paths(&hubs_path).next().unwrap();
        let (profiles, hubs) = (at(&home.path().join("profile-bin")), at(&hubs_first));
        assert!(profiles.zip(hubs).is_some_and(|(profiles, hubs)| profiles < hubs), "{entries:?}");
        for name in [process::ENVIRONMENT_PRINTER, "PWD", "SHLVL", "_"] {
            assert_eq!(machine.get(name), None, "it has {name}");
        }
    }

    /// A shell that can't start says nothing, so only the hub's `PATH` is given.
    #[tokio::test]
    async fn a_shell_that_cant_run_the_daemon_still_gives_its_path() {
        let home = home();
        let given = hubs(home.path());
        let shell = login_shell().display().to_string();
        let login = LoginShell { shell: &shell, home: Some(home.path()), given: &given };
        let unstarted = LoginShell { shell: "/no/such/shell", ..login };
        let nowhere = home.path().join("no-printer-here");

        let ran = MachineEnvironment::read(Some(&login), &nowhere, Some("/hub/bin")).await;
        let didnt = MachineEnvironment::read(Some(&unstarted), &nowhere, Some("/hub/bin")).await;

        let path = ran.get("PATH").unwrap();
        let profiles = home.path().join("profile-bin");
        assert!(path.starts_with(profiles.to_str().unwrap()) && path.ends_with(":/hub/bin"), "{path}");
        assert_eq!(ran.get("BUILT_ON"), None);
        assert_eq!(didnt.get("PATH"), Some("/hub/bin"));
    }

    /// Fish quotes a path with a space its own way, which the stand-in doesn't cover. It runs in a home the test
    /// makes, so none of the person's setup runs.
    #[tokio::test]
    async fn the_users_login_shell_runs_the_daemon_by_a_path_with_a_space() {
        let home = tempfile::tempdir().unwrap();
        let shell = process::home_and_shell().shell.unwrap_or_else(|| "/bin/sh".to_string());
        let given = hubs(home.path());
        let login = LoginShell { shell: &shell, home: Some(home.path()), given: &given };

        let read = login.environment(&printer(home.path()), deadline()).await.unwrap();

        let has = |name: &str| read.iter().find(|(its, _)| its == name).map(|(_, value)| value.as_str());
        assert_eq!(has("SET_FOR_THE_HUB"), Some("the hub's"), "{shell} said {read:?}");
        assert_eq!(has(process::ENVIRONMENT_PRINTER), None);
    }
}
