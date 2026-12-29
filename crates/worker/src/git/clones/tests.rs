use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use process::Environment;
use protocol::client::ErrorCode;
use protocol::worker::RepoSource;
use telemetry_sdk::testing::Logs;

use super::making::WAITING;
use super::place::MAKING;
use super::{Clones, clone_repository};
use crate::git::tests::{new_repo, prepare, run};
use crate::git::worktrees::tests::until_logged;
use crate::testing::given;

/// An address nothing answers at, which git fails to reach at once, since the name is reserved never to be one.
const UNREACHABLE: &str = "https://roundhouse.invalid/ada/rails.git";

struct Remote {
    checkout: PathBuf,
    bare: PathBuf,
}

impl Remote {
    fn new(dir: &Path) -> Self {
        let checkout = new_repo(dir);
        let bare = dir.join("remote.git");
        run(dir, &["clone", "-q", "--bare", checkout.to_str().unwrap(), bare.to_str().unwrap()]);
        Self { checkout, bare }
    }

    fn url(&self) -> String {
        self.bare.to_string_lossy().into_owned()
    }

    fn push_another(&self) -> String {
        run(&self.checkout, &["commit", "-q", "--allow-empty", "-m", "more"]);
        run(&self.checkout, &["push", "-q", self.bare.to_str().unwrap(), "main"]);
        run(&self.checkout, &["rev-parse", "HEAD"])
    }

    fn main(&self) -> String {
        run(&self.bare, &["rev-parse", "main"])
    }
}

fn clone_of(url: &str) -> RepoSource {
    RepoSource::Clone { url: url.into() }
}

fn reaching(url: &str, remote: &Remote) -> Environment {
    given()
        .with("GIT_CONFIG_COUNT", "1")
        .with("GIT_CONFIG_KEY_0", format!("url.{}.insteadOf", remote.url()))
        .with("GIT_CONFIG_VALUE_0", url)
}

fn listed(dir: &Path) -> Vec<String> {
    let names = std::fs::read_dir(dir).unwrap().map(|entry| entry.unwrap().file_name().into_string().unwrap());
    names.filter(|name| name != MAKING).collect()
}

#[tokio::test]
async fn a_clone_without_a_default_branch_logs_the_outcome_without_git_output() {
    let dir = tempfile::tempdir().unwrap();
    run(dir.path(), &["init", "--bare", "empty.git"]);
    let url = dir.path().join("empty.git").to_string_lossy().into_owned();
    let clones = Clones::new(dir.path().join("clones"));
    let logs = Logs::capture();

    clones.made_for(&given(), &clone_of(&url)).await.unwrap();

    let event = logs.events().into_iter().find(|event| event["event"] == "clone.without_head").unwrap();
    assert!(event["fields"].get("stderr").is_none());
}

#[tokio::test]
async fn a_clone_is_made_once_and_fetched_before_each_workspace_made_from_it() {
    let dir = tempfile::tempdir().unwrap();
    let remote = Remote::new(dir.path());
    let (clones, root) = (Clones::new(dir.path().join("clones")), dir.path().join("ws"));
    let source = clone_of(&remote.url());

    let first_from = clones.made_for(&given(), &source).await.unwrap();
    let first = prepare(&root, &first_from, "alder", None).await.unwrap();
    let pushed = remote.push_another();
    let second_from = clones.made_for(&given(), &source).await.unwrap();
    let second = prepare(&root, &second_from, "birch", None).await.unwrap();

    assert_eq!(first_from, second_from);
    assert_eq!(listed(&dir.path().join("clones")), [first_from.file_name().unwrap().to_str().unwrap()]);
    assert_eq!((first.base_ref.as_str(), &first.warnings), ("origin/main", &Vec::<String>::new()));
    assert_ne!(run(Path::new(&first.path), &["rev-parse", "HEAD"]), pushed);
    assert_eq!(run(Path::new(&second.path), &["rev-parse", "HEAD"]), pushed, "fetched before the second was made");
    assert_eq!(run(&first_from, &["rev-parse", "--is-bare-repository"]), "true");
    let branches = run(&first_from, &["for-each-ref", "--format=%(refname:short)", "refs/heads"]);
    assert_eq!(branches, "alder/start\nbirch/start");
}

/// The test holds the turn as the other worker, and while the worker waits makes a clone of an address the worker
/// couldn't clone itself.
#[tokio::test]
async fn a_worker_waits_for_another_making_the_clone_and_takes_the_one_it_made() {
    let dir = tempfile::tempdir().unwrap();
    let remote = Remote::new(dir.path());
    let clones = Clones::new(dir.path().join("clones"));
    let (making, lock) = clones.making(UNREACHABLE);
    std::fs::create_dir_all(lock.parent().unwrap()).unwrap();
    let other = File::create(&lock).unwrap();
    other.lock().unwrap();
    let (given, source) = (given(), clone_of(UNREACHABLE));
    let logs = Logs::capture();
    let wanting = clones.made_for(&given, &source);
    tokio::pin!(wanting);

    tokio::select! {
        biased;
        () = until_logged(&logs, WAITING) => {}
        ended = &mut wanting => panic!("it didn't wait its turn, and ended with {ended:?}"),
    }
    run(dir.path(), &["clone", "-q", "--bare", &remote.url(), clones.of(UNREACHABLE).to_str().unwrap()]);
    drop(other);
    let taken = waiting::task::for_signal("worker to take its turn", wanting).await.unwrap();

    assert_eq!(taken, clones.of(UNREACHABLE));
    assert!(!making.exists(), "it made another clone");
}

/// The remote is a server that never answers, so the clone stops part way, and then the address is pointed at a
/// repository through what git is given.
#[tokio::test]
async fn a_clone_cut_short_is_made_again_rather_than_taken_for_whole() {
    let dir = tempfile::tempdir().unwrap();
    let remote = Remote::new(dir.path());
    let clones = Arc::new(Clones::new(dir.path().join("clones")));
    let silent = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/ada/rails.git", silent.local_addr().unwrap());
    let (cloning, cut_url) = (clones.clone(), url.clone());
    let cut_short = tokio::spawn(async move {
        let given = given();
        cloning.made_for(&given, &clone_of(&cut_url)).await
    });
    let accepted = waiting::task::for_signal("git to ask the remote", silent.accept()).await;

    cut_short.abort();
    assert!(cut_short.await.unwrap_err().is_cancelled());
    // So a git that reaches for the server again is refused at once, rather than left waiting for an answer.
    drop((accepted, silent));
    let made = clones.made_for(&reaching(&url, &remote), &clone_of(&url)).await.unwrap();

    assert_eq!(run(&made, &["rev-parse", "refs/remotes/origin/main"]), remote.main());
    assert_eq!(run(&made, &["symbolic-ref", "refs/remotes/origin/HEAD"]), "refs/remotes/origin/main");
}

#[tokio::test]
async fn a_clone_s_git_is_given_what_the_worker_gives_every_git() {
    let dir = tempfile::tempdir().unwrap();
    let remote = Remote::new(dir.path());
    let clones = Clones::new(dir.path().join("clones"));

    let made = clones.made_for(&reaching(UNREACHABLE, &remote), &clone_of(UNREACHABLE)).await.unwrap();

    assert_eq!(run(&made, &["rev-parse", "refs/remotes/origin/main"]), remote.main());
}

#[tokio::test]
async fn a_checkout_is_used_as_it_is_and_an_address_like_an_option_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let repo = new_repo(dir.path());
    let clones = Clones::new(dir.path().join("clones"));
    let checkout = RepoSource::Checkout { path: repo.to_string_lossy().into_owned() };

    let made = clones.made_for(&given(), &checkout).await.unwrap();
    let refused = clones.made_for(&given(), &clone_of("--upload-pack=touch /tmp/x")).await.unwrap_err();

    assert_eq!((&made, &clones.repository(&checkout)), (&repo, &repo));
    assert_eq!(refused.code, ErrorCode::InvalidRequest);
    assert!(!dir.path().join("clones").exists());
}

#[tokio::test]
async fn a_checkout_never_replaces_a_folder_created_after_the_hub_checked_the_destination() {
    let dir = tempfile::tempdir().unwrap();
    let remote = Remote::new(dir.path());
    let parent = dir.path().join("code");
    let target = parent.join("site");
    std::fs::create_dir_all(&target).unwrap();
    let url = protocol::model::RepoUrl::try_from(remote.url()).unwrap();
    let (_stop, stopping) = tokio::sync::watch::channel(false);

    let refused = clone_repository(&given(), &url, &target, stopping).await.unwrap_err();

    assert_eq!(refused.code, ErrorCode::Worker);
    assert_eq!(listed(&parent), ["site"]);
    assert!(listed(&target).is_empty(), "the folder stays empty");
}

#[tokio::test]
async fn two_projects_can_check_out_the_same_branch_and_delete_their_clones_independently() {
    let dir = tempfile::tempdir().unwrap();
    let remote = Remote::new(dir.path());
    let clones = Clones::new(dir.path().join("managed"));
    let source = |id: &str| RepoSource::ProjectClone { project_id: id.into(), url: remote.url() };
    let (a, b) = (source("../a"), source("b"));
    let repo = clones.made_for(&given(), &a).await.unwrap();
    let other = clones.made_for(&given(), &b).await.unwrap();
    assert!(repo.starts_with(dir.path().join("managed")));
    assert_ne!(repo, other);
    assert_eq!(repo, clones.repository(&a));
    assert_eq!(repo, clones.made_for(&given(), &a).await.unwrap());
    let legacy = clones.made_for(&given(), &clone_of(&remote.url())).await.unwrap();
    assert_ne!(legacy, repo);

    let first = prepare(&dir.path().join("one"), &repo, "alder", None).await.unwrap();
    let second = prepare(&dir.path().join("two"), &other, "alder", None).await.unwrap();
    let listed = run(&repo, &["worktree", "list", "--porcelain"]);
    assert!(listed.contains(&first.path));
    assert!(!listed.contains(&second.path));
    run(&repo, &["branch", "private", "alder/start"]);
    assert_eq!(run(&other, &["branch", "--list", "private"]), "");

    run(&repo, &["worktree", "remove", &first.path]);
    let drive = dir.path().join("external");
    let external = Clones::new(drive.join("clones"));
    let managed = external.made_for(&given(), &a).await.unwrap();
    let keep = external.made_for(&given(), &b).await.unwrap();
    let mut cleanup = protocol::worker::RemoveProjectClones {
        folders: vec![drive.to_str().unwrap().into()],
        project_id: "../a".into(),
        legacy: vec![],
    };
    clones.remove_project(&cleanup).await.unwrap();
    clones.remove_project(&cleanup).await.unwrap();
    assert!(!repo.exists());
    assert!(!managed.exists());
    assert!(keep.is_dir());
    assert_eq!(run(Path::new(&second.path), &["rev-parse", "HEAD"]), remote.main());
    assert_eq!(run(&legacy, &["rev-parse", "origin/main"]), remote.main());
    cleanup.legacy.push(remote.url().try_into().unwrap());
    clones.remove_project(&cleanup).await.unwrap();
    assert!(!legacy.exists());
    assert!(other.exists());
    assert_eq!(run(&remote.checkout, &["rev-parse", "HEAD"]), remote.main());
}
