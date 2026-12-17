use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use fetching::serving::{Reply, Server, serve};
use flate2::write::GzEncoder;
use process::Environment;
use protocol::checksum::Sha256;
use protocol::model::AgentKind;
use ring::digest::{SHA256, digest};

use crate::AgentClis;
use crate::cache::{self, Installed};
use crate::release::{Package, Release, executable, target};

#[test]
fn every_adapter_pins_the_publishers_package_for_each_platform() {
    for agent in AgentKind::ALL {
        let release = Release::pinned(agent).unwrap();
        for os in ["macos", "windows", "linux", "linux-musl"] {
            for arch in ["aarch64", "x86_64"] {
                let platform = match os {
                    "linux-musl" if agent == AgentKind::Codex => continue,
                    "linux-musl" => format!("linux-{arch}-musl"),
                    _ => format!("{os}-{arch}"),
                };
                let package = &release.platforms[&platform];
                let url = &package.url;
                assert!(url.starts_with("https://") && package.size > 0, "{url}");
                assert!(
                    url.contains(&format!("/{}/", release.version))
                        || url.contains(&format!("/rust-v{}/", release.version))
                        || url.contains(&format!("/{}-", release.version)),
                    "{url}"
                );
                assert_eq!(package.installed.is_some(), url.ends_with(".tar.gz"));
            }
        }
    }
}

fn sha256(data: &[u8]) -> Sha256 {
    let hash: [u8; 32] = digest(&SHA256, data).as_ref().try_into().unwrap();
    hash.into()
}

fn release(agent: AgentKind, data: &[u8], replies: Vec<Reply>, installed: Option<Sha256>) -> (Server, Release) {
    let server = serve(vec![("cli".into(), replies)]).unwrap();
    let package =
        Package { url: format!("{}/cli", server.base), size: data.len() as u64, sha256: sha256(data), installed };
    let release = Release { version: "1.2.3".into(), platforms: [(target(agent), package)].into() };
    (server, release)
}

fn archive(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut tar = tar::Builder::new(GzEncoder::new(Vec::new(), flate2::Compression::fast()));
    for (name, data) in files {
        let mut header = tar::Header::new_gnu();
        header.set_mode(0o755);
        header.set_size(data.len() as u64);
        header.set_cksum();
        tar.append_data(&mut header, name, *data).unwrap();
    }
    tar.into_inner().unwrap().finish().unwrap()
}

fn install(root: &Path, agent: AgentKind, release: &Release) -> std::io::Result<Installed> {
    cache::install(root, agent, release, Instant::now() + Duration::from_secs(10))
}

fn only_release(root: &Path, agent: AgentKind) -> PathBuf {
    let mut releases = fs::read_dir(root.join(agent.as_str())).unwrap();
    let dir = releases.next().unwrap().unwrap().path();
    assert!(releases.next().is_none());
    dir
}

#[test]
fn two_workers_install_once_and_can_both_keep_using_the_package() {
    let cache = tempfile::tempdir().unwrap();
    let agent = AgentKind::Claude;
    let (server, pin) = release(agent, b"cli", vec![Reply::file("cli")], None);
    std::thread::scope(|scope| {
        let start = || install(cache.path(), agent, &pin).unwrap();
        let worker = scope.spawn(start);
        let other = start();
        let first = worker.join().unwrap();
        assert_eq!(first.program, other.program);
        assert!(process::is_executable(&first.program));
        assert_eq!(fs::read(&first.program).unwrap(), b"cli");
    });
    assert_eq!(server.asked().len(), 1);
}

#[test]
fn a_failed_download_publishes_nothing_and_a_later_worker_can_resume() {
    let cache = tempfile::tempdir().unwrap();
    let agent = AgentKind::Claude;
    let replies = vec![Reply::file("bad"), Reply::cut_off("cl", 3), Reply::partial("i")];
    let (server, pin) = release(agent, b"cli", replies, None);
    assert!(install(cache.path(), agent, &pin).is_err());
    let ready = only_release(cache.path(), agent).join("package");
    assert!(!ready.exists(), "a corrupt package was published");
    assert!(install(cache.path(), agent, &pin).is_err());
    assert!(!ready.exists(), "an incomplete package was published");
    let installed = install(cache.path(), agent, &pin).unwrap();
    assert_eq!(fs::read(installed.program).unwrap(), b"cli");
    assert!(server.requests()[2].to_ascii_lowercase().contains("range: bytes=2-"));
}

#[test]
fn installing_an_update_leaves_a_busy_version_until_its_worker_exits() {
    let cache = tempfile::tempdir().unwrap();
    let agent = AgentKind::Claude;
    let (_old, pin) = release(agent, b"old", vec![Reply::file("old")], None);
    let first = install(cache.path(), agent, &pin).unwrap();
    let before = first.program.clone();
    let parent = cache.path().join(agent.as_str());
    let later = SystemTime::now() + Duration::from_hours(25);
    let (_new, mut next) = release(agent, b"new", vec![Reply::file("new")], None);
    next.version = "1.2.4".into();
    let second = install(cache.path(), agent, &next).unwrap();
    let keep = second.program.parent().unwrap().parent().unwrap();
    cache::prune(&parent, keep, later);
    assert_eq!(fs::read(&before).unwrap(), b"old");
    assert_eq!(fs::read(&second.program).unwrap(), b"new");
    drop(first);
    cache::prune(&parent, keep, later);
    assert!(!before.exists());
    assert!(second.program.exists());
}

#[test]
fn codex_keeps_its_helpers_and_repairs_a_changed_resource_on_next_use() {
    let cache = tempfile::tempdir().unwrap();
    let agent = AgentKind::Codex;
    let host = format!("bin/codex-code-mode-host{}", std::env::consts::EXE_SUFFIX);
    let cli = executable(agent);
    let bytes = archive(&[(cli.to_str().unwrap(), b"cli"), (&host, b"host"), ("codex-resources/data", b"data")]);
    let scratch = tempfile::tempdir().unwrap();
    let download = scratch.path().join("package.tar.gz");
    fs::write(&download, &bytes).unwrap();
    let hash = crate::unpacked_digest(agent, &download, &scratch.path().join("tree")).unwrap();
    let replies = vec![Reply::file(bytes.clone()), Reply::file(bytes.clone())];
    let (server, pin) = release(agent, &bytes, replies, Some(hash));
    let installed = install(cache.path(), agent, &pin).unwrap();
    let root = installed.program.parent().unwrap().parent().unwrap();
    assert!(process::is_executable(&root.join(host)));
    let resource = root.join("codex-resources/data");
    fs::write(&resource, "oops").unwrap();
    assert!(install(cache.path(), agent, &pin).is_err());
    drop(installed);
    let _repaired = install(cache.path(), agent, &pin).unwrap();
    assert_eq!(fs::read(resource).unwrap(), b"data");
    assert_eq!(server.asked().len(), 2);
}

#[cfg(unix)]
#[test]
fn antigravity_runs_under_the_name_its_installer_gives_it() {
    let cache = tempfile::tempdir().unwrap();
    let agent = AgentKind::Antigravity;
    let bytes = archive(&[("antigravity", b"cli")]);
    let (_server, pin) = release(agent, &bytes, vec![Reply::file(bytes.clone())], Some(sha256(b"cli")));
    let installed = install(cache.path(), agent, &pin).unwrap();
    assert!(installed.program.ends_with("agy"));
    assert!(process::is_executable(&installed.program));
}

#[tokio::test]
async fn a_system_installation_is_resolved_again_on_every_launch() {
    use protocol::model::CliSource;

    let dir = tempfile::tempdir().unwrap();
    let managed = dir.path().join("managed");
    let program = dir.path().join(format!("agy{}", std::env::consts::EXE_SUFFIX));
    fs::write(&program, []).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();
    }
    let path = std::env::join_paths([Path::new("."), dir.path()]).unwrap();
    let env = Environment::NONE.with("PATH", path);
    let clis = AgentClis::new(None, None, None, Some(managed.clone()));
    let agent = AgentKind::Antigravity;
    assert!(clis.prepare_selected(agent, CliSource::Unknown, &env).await.is_err());
    let system = clis.prepare_selected(agent, CliSource::System, &env).await.unwrap();
    assert_eq!(system.options(None, env.clone()).binary.explicit.as_ref(), Some(&program));
    fs::remove_file(program).unwrap();
    assert!(clis.prepare_selected(agent, CliSource::System, &env).await.is_err());
    let pinned = clis.prepare_selected(agent, CliSource::Managed, &env).await.unwrap();
    assert_eq!(pinned.options(None, env).binary.explicit, Some(managed));
}

#[tokio::test]
async fn a_given_program_needs_no_cache_and_a_missing_cache_never_selects_a_system_cli() {
    let home = tempfile::tempdir().unwrap();
    let program = home.path().join("stand-in");
    let clis = AgentClis::new(None, Some(program.clone()), None, None);
    let cli = clis.prepare(AgentKind::Claude).await.unwrap();
    let options = cli.options(Some(home.path()), Environment::NONE);
    assert_eq!(options.binary.explicit, Some(program));
    assert_eq!(options.binary.home.as_deref(), Some(home.path()));
    assert!(options.binary.path.is_none());
    assert!(clis.prepare(AgentKind::Codex).await.is_err());
    assert!(clis.prepare(AgentKind::Unknown).await.is_err());
}

/// Keep the lock or response held until the installer gives up. Release it even on a regression, so the test ends.
fn fails_while_held(root: &Path, pin: &Release, within: Duration, release: impl FnOnce()) -> std::io::Error {
    std::thread::scope(|scope| {
        let (tx, rx) = std::sync::mpsc::channel();
        scope.spawn(move || {
            let result = cache::install(root, AgentKind::Claude, pin, Instant::now() + within);
            let _ = tx.send(result.err());
        });
        let answer = rx.recv_timeout(Duration::from_secs(5));
        release();
        answer.expect("the installer didn't respect its deadline").expect("the installer succeeded while blocked")
    })
}

#[test]
fn a_lock_holder_cannot_block_another_worker_indefinitely() {
    let root = tempfile::tempdir().unwrap();
    let agent = AgentKind::Claude;
    let (server, pin) = release(agent, b"cli", vec![Reply::file("cli")], None);
    let _installed = install(root.path(), agent, &pin).unwrap();
    let lock = fetching::FolderLock::take(&only_release(root.path(), agent)).unwrap();
    let blocked = fails_while_held(root.path(), &pin, Duration::from_millis(20), || drop(lock));
    assert_eq!(blocked.kind(), std::io::ErrorKind::TimedOut);
    assert!(install(root.path(), agent, &pin).is_ok());
    assert_eq!(server.asked().len(), 1);
}

#[test]
fn the_whole_download_has_a_deadline_and_a_retry_can_take_the_lock() {
    let root = tempfile::tempdir().unwrap();
    let agent = AgentKind::Claude;
    let (held, finish) = Reply::file("cli").held_after(1);
    let (server, pin) = release(agent, b"cli", vec![held, Reply::file("cli")], None);
    fails_while_held(root.path(), &pin, Duration::from_secs(1), || finish.now());
    assert_eq!(server.asked().len(), 1);
    assert!(!only_release(root.path(), agent).join("package").exists());
    assert!(install(root.path(), agent, &pin).is_ok());
}

#[test]
fn pruning_leaves_recent_and_active_downloads_but_removes_abandoned_files() {
    let root = tempfile::tempdir().unwrap();
    let agent = AgentKind::Codex;
    let (_server, pin) = release(agent, b"cli", vec![Reply::cut_off("cl", 3)], None);
    assert!(install(root.path(), agent, &pin).is_err());
    let dir = only_release(root.path(), agent);
    let parent = dir.parent().unwrap();
    let keep = parent.join("new");
    let part = dir.join("download.part");
    let stage = dir.join("incoming");
    fs::create_dir(&stage).unwrap();
    fs::write(dir.join("download"), "cli").unwrap();
    cache::prune(parent, &keep, SystemTime::now());
    assert!(part.exists());
    let later = SystemTime::now() + Duration::from_hours(25);
    let lock = fetching::FolderLock::take(&dir).unwrap();
    cache::prune(parent, &keep, later);
    assert!(part.exists());
    drop(lock);
    cache::prune(parent, &keep, later);
    assert!(!part.exists() && !stage.exists() && !dir.join("download").exists());
    assert!(dir.join(".lock").exists());
}
