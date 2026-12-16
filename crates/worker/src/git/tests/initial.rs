use std::path::Path;

use protocol::client::ErrorCode;

use super::super::prepare_workspace;
use super::support::{named, new_repo, prepare, run};
use crate::git::worktrees::tests::while_one_is_made;
use crate::testing::given;

#[tokio::test]
async fn the_first_workspaces_share_an_empty_commit_and_leave_the_index_and_files_alone() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("workspaces");
    let repo = dir.path().join("notes");
    run(dir.path(), &["init", "-q", "-b", "trunk", "notes"]);
    std::fs::write(repo.join("notes.txt"), "draft").unwrap();
    run(&repo, &["add", "notes.txt"]);
    std::fs::write(repo.join(".env"), "untracked").unwrap();
    let before = super::changes(&repo);

    let refused = prepare(&root, &repo, "ash", Some("typo")).await;
    assert_eq!(refused.err().map(|e| e.code), Some(ErrorCode::InvalidRequest));
    assert!(run(&repo, &["branch", "--list"]).is_empty());
    let (one, two) = tokio::join!(prepare(&root, &repo, "alder", None), prepare(&root, &repo, "birch", None));
    let first = run(&repo, &["rev-parse", "trunk"]);
    for workspace in [one.unwrap(), two.unwrap()] {
        assert_eq!(workspace.base_ref, "trunk");
        let path = Path::new(&workspace.path);
        assert_eq!(run(path, &["rev-parse", "HEAD"]), first);
        assert!(run(path, &["ls-tree", "HEAD"]).is_empty());
    }
    assert_eq!(run(&repo, &["rev-list", "--count", "--all"]), "1");
    assert_eq!(super::changes(&repo), before);
    assert_eq!(std::fs::read_to_string(repo.join(".env")).unwrap(), "untracked");
}

#[tokio::test]
async fn an_unborn_branch_in_a_repository_with_history_does_not_get_an_initial_commit() {
    let dir = tempfile::tempdir().unwrap();
    let repo = new_repo(dir.path());
    run(&repo, &["symbolic-ref", "HEAD", "refs/heads/other"]);
    let result = prepare(&dir.path().join("workspaces"), &repo, "alder", None).await;
    assert_eq!(result.err().map(|e| e.code), Some(ErrorCode::InvalidRequest));
    assert_eq!(run(&repo, &["branch", "--format=%(refname:short)"]), "main");
}

#[tokio::test]
async fn the_first_workspace_publishes_only_the_empty_commit_to_a_github_origin() {
    let dir = tempfile::tempdir().unwrap();
    let origin = dir.path().join("origin");
    run(dir.path(), &["init", "--bare", "-q", "-b", "main", "origin"]);
    let address = "https://github.com/example/notes.git";
    let env = given()
        .with("GIT_CONFIG_COUNT", "2")
        .with("GIT_CONFIG_KEY_0", format!("url.{}.insteadOf", origin.display()))
        .with("GIT_CONFIG_VALUE_0", address)
        .with("GIT_CONFIG_KEY_1", "init.defaultBranch")
        .with("GIT_CONFIG_VALUE_1", "main");
    let clones = super::super::Clones::new(dir.path().join("clones"));
    let source = protocol::worker::RepoSource::Clone { url: address.into() };
    let repo = clones.made_for(&env, &source).await.unwrap();
    let second = super::super::Clones::new(dir.path().join("second")).made_for(&env, &source).await.unwrap();
    assert!(run(&origin, &["branch", "--list"]).is_empty());
    let root = dir.path().join("workspaces");
    let other = dir.path().join("another");
    run(dir.path(), &["init", "--bare", "-q", "another"]);
    run(&repo, &["remote", "set-url", "--push", "origin", other.to_str().unwrap()]);
    let place = || named(&root, "notes", "alder");
    let refused = prepare_workspace(&env, place(), &repo, &"alder/start".into(), None).await;
    assert_eq!(refused.err().map(|e| e.code), Some(ErrorCode::Worker));
    for untouched in [&other, &origin, &repo] {
        assert!(run(untouched, &["branch", "--list"]).is_empty());
    }
    run(&repo, &["config", "--unset", "remote.origin.pushurl"]);
    let ready = prepare_workspace(&env, place(), &repo, &"alder/start".into(), None).await.unwrap();
    let first = run(&origin, &["rev-parse", "main"]);
    assert_eq!(run(Path::new(&ready.path), &["rev-parse", "HEAD"]), first);
    let other_place = named(&root, "notes", "birch");
    let next = prepare_workspace(&env, other_place, &second, &"birch/start".into(), None).await.unwrap();
    assert_eq!(next.base_ref, "origin/main");
    assert_eq!(run(Path::new(&next.path), &["rev-parse", "HEAD"]), first);
    assert_eq!(run(&origin, &["rev-list", "--count", "--all"]), "1");
    assert!(run(&origin, &["ls-tree", "main"]).is_empty());
    assert_eq!(run(&origin, &["branch", "--format=%(refname:short)"]), "main");
}

#[tokio::test]
async fn initializing_a_folder_never_commits_its_files_or_replaces_an_existing_repository() {
    use protocol::worker::InitRepository;

    use super::super::{init_repository, inspect_repository};

    let dir = tempfile::tempdir().unwrap();
    for existing in [true, false] {
        let path = dir.path().join(if existing { "documents" } else { "notes" });
        if existing {
            std::fs::create_dir(&path).unwrap();
            std::fs::write(path.join("draft"), "unfinished").unwrap();
        }
        let init = InitRepository { path: path.to_string_lossy().into_owned(), existing };
        let env = given();
        init_repository(&env, init.clone()).await.unwrap();
        let details = inspect_repository(&env, &init.path).await.unwrap();
        assert!(details.empty && details.url.is_none());
        if existing {
            assert_eq!(std::fs::read_to_string(path.join("draft")).unwrap(), "unfinished");
            assert!(run(&path, &["ls-files"]).is_empty());
        }
        run(&path, &["commit", "--allow-empty", "-qm", "mine"]);
        assert_eq!(init_repository(&env, init.clone()).await.unwrap_err().code, ErrorCode::Worker);
        assert!(!inspect_repository(&env, &init.path).await.unwrap().empty);
        assert_eq!(run(&path, &["log", "-1", "--format=%s"]), "mine");
    }
}

#[tokio::test]
async fn linking_fetches_without_pushing_history_or_changing_an_existing_origin() {
    use protocol::worker::LinkRepository;

    use super::super::link_repository;

    let dir = tempfile::tempdir().unwrap();
    let repo = new_repo(dir.path());
    let origin = dir.path().join("origin");
    run(dir.path(), &["init", "--bare", "-q", "-b", "main", "origin"]);
    let address = "https://github.com/example/notes.git";
    let env = given()
        .with("GIT_CONFIG_COUNT", "1")
        .with("GIT_CONFIG_KEY_0", format!("url.{}.insteadOf", origin.display()))
        .with("GIT_CONFIG_VALUE_0", address);
    let mut link =
        LinkRepository { path: repo.to_string_lossy().into_owned(), url: address.to_owned().try_into().unwrap() };
    let before = run(&repo, &["rev-parse", "HEAD"]);
    std::fs::write(repo.join("draft"), "private").unwrap();
    run(&repo, &["add", "draft"]);
    while_one_is_made(&repo, link_repository(&env, link.clone())).await.unwrap();
    link_repository(&env, link.clone()).await.unwrap();
    assert!(run(&origin, &["branch", "--list"]).is_empty());
    assert_eq!(run(&repo, &["rev-parse", "HEAD"]), before);
    assert_eq!(run(&repo, &["diff", "--cached", "--name-only"]), "draft");
    link.url = "https://github.com/example/other.git".to_owned().try_into().unwrap();
    assert!(link_repository(&env, link).await.is_err());
    assert_eq!(run(&repo, &["remote", "get-url", "origin"]), address);
}

#[tokio::test]
async fn linking_an_unborn_checkout_uses_the_existing_remote_branch_only_in_the_workspace() {
    use protocol::worker::LinkRepository;

    let dir = tempfile::tempdir().unwrap();
    let origin = new_repo(dir.path());
    let repo = dir.path().join("drafts");
    run(dir.path(), &["init", "-q", "-b", "main", "drafts"]);
    std::fs::write(repo.join("a.txt"), "local draft").unwrap();
    let address = "https://github.com/example/notes";
    let env = given()
        .with("GIT_CONFIG_COUNT", "1")
        .with("GIT_CONFIG_KEY_0", format!("url.{}.insteadOf", origin.display()))
        .with("GIT_CONFIG_VALUE_0", address);
    let link =
        LinkRepository { path: repo.to_string_lossy().into_owned(), url: address.to_owned().try_into().unwrap() };
    super::super::link_repository(&env, link).await.unwrap();
    let root = dir.path().join("workspaces");
    let place = named(&root, "notes", "alder");
    let ready = prepare_workspace(&env, place, &repo, &"alder/start".into(), None).await.unwrap();
    let checkout = Path::new(&ready.path);
    assert_eq!(run(checkout, &["rev-parse", "HEAD"]), run(&origin, &["rev-parse", "HEAD"]));
    assert_eq!(std::fs::read_to_string(checkout.join("a.txt")).unwrap(), "one\n");
    assert_eq!(std::fs::read_to_string(repo.join("a.txt")).unwrap(), "local draft");
    assert!(run(&repo, &["ls-files"]).is_empty());
}
