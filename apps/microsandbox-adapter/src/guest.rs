use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;

use protocol::dialing::WorkerTicket;
use protocol::provider::PublishedWorker;

/// The image every sandbox starts from. It isn't one a person picks, since the setup script, the user and these paths
/// assume it.
pub(crate) const IMAGE: &str = "ubuntu:24.04";

pub(crate) const SETUP: &str = include_str!("setup.sh");

/// Written once the setup script has finished, so a sandbox whose setup was cut short is set up again.
pub(crate) const SET_UP: &str = "/opt/roundhouse/set-up";

pub(crate) const WORKER: &str = "/opt/roundhouse/roundhoused";

pub(crate) const USER: &str = "roundhouse";

/// The adapter's name, which a sandbox's worker is told as the kind of provider it's on, so a repository's settings for
/// that kind apply there.
pub(crate) const PROVIDER: &str = "microsandbox";

const WORKER_LOG: &str = "/home/roundhouse/.roundhouse/worker.log";

const STATE_DIR: &str = "/home/roundhouse/.roundhouse/instance";

/// A port on the hub's machine is forwarded to it, so the hub opens a direct path to the worker, which UDP from the
/// sandbox out to its host never forms.
pub(crate) const WORKER_PORT: u16 = 7900;

pub(crate) fn worker_args(ticket: &WorkerTicket, forwarded: u16) -> Vec<String> {
    let advertise = SocketAddr::from((Ipv4Addr::LOCALHOST, forwarded)).to_string();
    let args = [
        "worker",
        "--ticket",
        ticket.as_str(),
        "--port",
        &WORKER_PORT.to_string(),
        "--advertise",
        &advertise,
        "--log",
        WORKER_LOG,
        "--detach",
        "--workspaces-root",
        "/home/roundhouse/workspaces",
        "--state-dir",
        STATE_DIR,
        "--clones-dir",
        "/home/roundhouse/.roundhouse/clones",
        "--provider",
        PROVIDER,
    ];
    args.into_iter().map(str::to_owned).collect()
}

pub(crate) fn worker_env() -> Vec<(String, String)> {
    let env = [
        ("HOME", "/home/roundhouse"),
        ("USER", USER),
        ("LOGNAME", USER),
        ("SHELL", "/bin/bash"),
        ("LANG", "C.UTF-8"),
        ("PATH", "/home/roundhouse/.local/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin"),
    ];
    env.into_iter().map(|(key, value)| (key.to_owned(), value.to_owned())).collect()
}

/// A sandbox the hub gave no worker yet has none to end, which isn't a failure, since the hub clears an instance before
/// it starts the first worker there.
pub(crate) fn end_worker_script(now: bool) -> String {
    let now = if now { " --now" } else { "" };
    format!("test -e {WORKER} || exit 0; exec {WORKER} end-worker --state-dir {STATE_DIR}{now}")
}

/// Ends the worker and removes its records and its log, so a sandbox made from this one's disk starts as one no worker
/// has run in. The clones and the worktree stay, which are what a base image is for.
pub(crate) fn forget_worker_script() -> String {
    format!(
        "if test -e {WORKER}; then {WORKER} end-worker --state-dir {STATE_DIR} --now; fi && rm -rf {STATE_DIR} \
         {WORKER_LOG} && sync"
    )
}

pub(crate) const WORKER_SHA256: &str = "sha256sum /opt/roundhouse/roundhoused 2> /dev/null | cut -d ' ' -f 1";

/// Prints nothing where there's no worker to run.
pub(crate) const WORKER_BUILD: &str =
    "test -x /opt/roundhouse/roundhoused || exit 0; exec /opt/roundhouse/roundhoused --version";

/// Run as root, with [`fetch_worker_env`].
pub(crate) const FETCH_WORKER: &str = include_str!("fetch-worker.sh");

/// What [`FETCH_WORKER`] reads: where the worker goes, where the hub's archive is, what the archive must hash to, as
/// `sha256sum` prints it, and how many seconds the fetch has.
pub(crate) fn fetch_worker_env(worker: &PublishedWorker, within: Duration) -> Vec<(String, String)> {
    let env = [
        ("WORKER", WORKER.to_owned()),
        ("WORKER_URL", worker.url.clone()),
        ("WORKER_SHA256", worker.sha256.to_string()),
        ("WORKER_FETCHED_WITHIN", within.as_secs().to_string()),
    ];
    env.into_iter().map(|(key, value)| (key.to_owned(), value)).collect()
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt as _;
    use std::path::Path;
    use std::process::Output;

    use fetching::serving::{Reply, serve};
    use process::testing::WholeEnvironment;
    use protocol::checksum::Sha256;

    use super::*;

    fn ran(environment: &WholeEnvironment, program: &str, args: &[&str]) -> Output {
        environment.command(program).args(args).output().unwrap()
    }

    /// A hub's archive as a release packs one, with `worker` as its `roundhoused`, and its SHA-256 as a release's
    /// record writes one, in capitals.
    fn hub_archive(environment: &WholeEnvironment, dir: &Path, worker: &str) -> (Vec<u8>, String) {
        for (name, holds) in [("roundhoused", worker), ("roundhouse", "the command line")] {
            std::fs::write(dir.join(name), holds).unwrap();
        }
        let (archive, dir) = (dir.join("hub.tar.gz"), dir.to_str().unwrap());
        let packed =
            ran(environment, "tar", &["-czf", archive.to_str().unwrap(), "-C", dir, "roundhoused", "roundhouse"]);
        assert!(packed.status.success(), "{packed:?}");
        let summed = ran(environment, "sha256sum", &[archive.to_str().unwrap()]);
        let sha256 = String::from_utf8(summed.stdout).unwrap().split(' ').next().unwrap().to_uppercase();
        (std::fs::read(archive).unwrap(), sha256)
    }

    /// Runs here what a sandbox runs, with the worker's place in a folder of the test's.
    fn fetch(environment: &WholeEnvironment, worker: &Path, url: &str, sha256: &str) -> Output {
        let published = PublishedWorker { target: "any".into(), url: url.to_owned(), sha256: sha256.parse().unwrap() };
        let mut environment = environment.clone();
        for (name, value) in fetch_worker_env(&published, Duration::from_secs(30)) {
            environment.set(name, value);
        }
        environment.set("WORKER", worker);
        ran(&environment, "/bin/sh", &["-c", FETCH_WORKER])
    }

    #[test]
    fn a_fetched_worker_takes_its_place_only_once_its_archive_is_the_one_the_hub_named() {
        let dir = tempfile::tempdir().unwrap();
        let environment = WholeEnvironment::for_a_test(dir.path());
        let (packed, place) = (dir.path().join("packed"), dir.path().join("place"));
        for made in [&packed, &place] {
            std::fs::create_dir(made).unwrap();
        }
        let (archive, sha256) = hub_archive(&environment, &packed, "the hub's worker");
        let server = serve(vec![("hub.tar.gz".to_owned(), vec![Reply::file(archive)])]).unwrap();
        let url = format!("{}/hub.tar.gz", server.base);
        let (worker, run_by_a_shell) = (place.join("roundhoused"), place.join("run"));
        let another = Sha256::from([7; 32]).to_string();
        let left = || {
            let mut names: Vec<_> =
                std::fs::read_dir(&place).unwrap().map(|entry| entry.unwrap().file_name()).collect();
            names.sort();
            names
        };

        let refused = fetch(&environment, &worker, &url, &another);

        assert!(!refused.status.success(), "{refused:?}");
        assert!(String::from_utf8_lossy(&refused.stderr).contains(&sha256.to_lowercase()), "{refused:?}");
        assert!(left().is_empty(), "nothing of what came is left: {:?}", left());

        let not_fetched = fetch(&environment, &worker, &format!("file://{}/hub.tar.gz", packed.display()), &sha256);

        assert!(!not_fetched.status.success(), "{not_fetched:?}");
        assert!(left().is_empty(), "only http and https are fetched: {:?}", left());

        // What the hub says is data, so a shell runs none of it.
        let touch = format!("touch${{IFS}}{}", run_by_a_shell.display());
        let hostile = format!("{url}?a=$({touch})&b=`{touch}`;{touch}");
        let fetched = fetch(&environment, &worker, &hostile, &sha256);

        assert!(fetched.status.success(), "{fetched:?}");
        assert_eq!(std::fs::read_to_string(&worker).unwrap(), "the hub's worker");
        assert_eq!(std::fs::metadata(&worker).unwrap().permissions().mode() & 0o777, 0o755);
        assert_eq!(left(), ["roundhoused"], "only the worker, and nothing a shell made of the address");

        let refused = fetch(&environment, &worker, &url, &another);

        assert!(!refused.status.success(), "{refused:?}");
        assert_eq!(std::fs::read_to_string(&worker).unwrap(), "the hub's worker", "the one there stays");
        assert_eq!(left(), ["roundhoused"]);
    }

    #[test]
    fn the_worker_dials_from_the_forwarded_port_and_advertises_the_hosts_end_of_it() {
        let ticket = WorkerTicket::from("the-ticket".to_string());

        let args = worker_args(&ticket, 51234);

        let after = |flag: &str| args.iter().position(|arg| arg == flag).map(|at| args[at + 1].as_str());
        assert_eq!(after("--ticket"), Some("the-ticket"));
        assert_eq!(after("--port"), Some("7900"));
        assert_eq!(after("--advertise"), Some("127.0.0.1:51234"));
        assert_eq!(after("--log"), Some(WORKER_LOG));
        assert_eq!(after("--provider"), Some("microsandbox"));
        assert!(args.iter().any(|arg| arg == "--detach"), "{args:?}");
    }

    /// No machine that runs this test has the sandbox's worker, so it's that case.
    #[test]
    fn ending_the_worker_where_there_is_none_yet_succeeds() {
        assert!(!std::path::Path::new(WORKER).exists(), "this test needs a machine without {WORKER}");

        for now in [false, true] {
            let ended = std::process::Command::new("/bin/sh").args(["-c", &end_worker_script(now)]).status().unwrap();
            assert!(ended.success(), "{ended:?}");
        }
        assert!(end_worker_script(true).ends_with(&format!("end-worker --state-dir {STATE_DIR} --now")));
    }
}
