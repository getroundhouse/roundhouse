use std::path::Path;

use protocol::client::ErrorCode;
use protocol::comparison::{Compared, ComparedFile, DiffRange};
use protocol::model::{ChangeStatus, CommitId, FileDiffBody, LineCounts};

use super::{file, summarize};
use crate::git::tests::{new_repo, run};
use crate::testing::given;

fn head(repo: &Path) -> CommitId {
    CommitId::from(run(repo, &["rev-parse", "HEAD"]))
}

fn request(compared: &Compared, name: &str) -> ComparedFile {
    let listed = compared.summary.files.iter().find(|f| f.path == name);
    ComparedFile {
        base: compared.summary.base_commit.clone(),
        tip: compared.tip.clone(),
        file: name.into(),
        from: listed.and_then(|f| f.from.clone()),
        untracked: listed.is_some_and(|f| f.status == ChangeStatus::Untracked),
        first_line: 0,
    }
}

#[tokio::test]
async fn committed_changes_use_the_two_trees_even_when_head_the_index_and_the_worktree_differ() {
    let dir = tempfile::tempdir().unwrap();
    let repo = new_repo(dir.path());
    let base = head(&repo);
    run(&repo, &["checkout", "-qb", "topic"]);
    run(&repo, &["mv", "a.txt", "renamed.txt"]);
    std::fs::write(repo.join("file.bin"), b"one\0two").unwrap();
    std::fs::write(repo.join("text.txt"), "committed\n").unwrap();
    run(&repo, &["add", "."]);
    run(&repo, &["commit", "-qm", "topic"]);
    let tip = head(&repo);
    run(&repo, &["checkout", "-q", "main"]);
    std::fs::write(repo.join("a.txt"), "main\n").unwrap();
    run(&repo, &["commit", "-qam", "main"]);
    std::fs::write(repo.join(".gitattributes"), "text.txt -diff\n").unwrap();
    std::fs::write(repo.join("text.txt"), "staged\n").unwrap();
    run(&repo, &["add", "."]);
    std::fs::write(repo.join("text.txt"), "unstaged\n").unwrap();
    std::fs::write(repo.join("other.txt"), "untracked\n").unwrap();

    let range = DiffRange { base: "main".into(), tip: Some(tip.clone()) };
    let compared = summarize(&given(), &repo, &range, &[]).await.unwrap();

    assert_eq!(compared.summary.base_commit, base);
    assert_eq!(compared.tip, Some(tip));
    assert_eq!(compared.summary.lines, LineCounts { added: 1, removed: 0 });
    let files = &compared.summary.files;
    assert_eq!(files.len(), 3);
    assert!(files.iter().all(|f| f.version.is_none()));
    assert_eq!(files[1].status, ChangeStatus::Renamed);
    assert_eq!(files[1].from.as_deref(), Some("a.txt"));

    run(&repo, &["branch", "-f", "topic", "main"]);
    let read = async |name: &str| {
        let diff = file(&given(), &repo, &request(&compared, name)).await.unwrap();
        assert_eq!(diff.base_commit, base);
        assert_eq!(diff.version, None);
        diff.body
    };
    assert_eq!(read("file.bin").await, FileDiffBody::Binary);
    assert_eq!(read("other.txt").await, FileDiffBody::Unchanged);
    let FileDiffBody::Patch { patch, .. } = read("renamed.txt").await else { panic!() };
    assert!(patch.contains("rename from a.txt\nrename to renamed.txt\n"));
    let FileDiffBody::Patch { patch, .. } = read("text.txt").await else { panic!() };
    assert!(patch.ends_with("+committed\n"));
    let mut page = request(&compared, "text.txt");
    page.first_line = 1;
    let rest = file(&given(), &repo, &page).await.unwrap();
    let after_first = patch.split_once('\n').unwrap().1;
    assert_eq!(rest.body, FileDiffBody::Patch { patch: after_first.into(), next_line: None });
}

#[tokio::test]
async fn a_workspace_comparison_includes_local_changes_and_keeps_the_original_base_for_a_file() {
    let dir = tempfile::tempdir().unwrap();
    let repo = new_repo(dir.path());
    let original = head(&repo);
    std::fs::write(repo.join("a.txt"), "base\n").unwrap();
    run(&repo, &["commit", "-qam", "base"]);
    let base = head(&repo);
    run(&repo, &["tag", "-am", "base", "v1"]);
    run(&repo, &["update-ref", "refs/remotes/origin/main", base.as_str()]);
    run(&repo, &["checkout", "-qb", "work"]);
    std::fs::write(repo.join("a.txt"), "commit\n").unwrap();
    run(&repo, &["commit", "-qam", "work"]);
    std::fs::write(repo.join("a.txt"), "working\n").unwrap();
    std::fs::write(repo.join("new.txt"), "untracked\n").unwrap();

    let compare = async |name: &str| {
        let range = DiffRange { base: name.into(), tip: None };
        summarize(&given(), &repo, &range, &[]).await.unwrap()
    };
    let compared = compare("main").await;
    assert_eq!(compared.tip, None);
    assert_eq!(compared.summary.base_commit, base);
    assert_eq!(compared.summary.lines, LineCounts { added: 2, removed: 1 });
    for name in ["origin/main", "v1", "refs/tags/v1", base.as_str(), &base.as_str()[..10]] {
        assert_eq!(compare(name).await, compared, "{name}");
    }
    assert_eq!(compare(&base.as_str().to_uppercase()).await, compared);
    assert_eq!(compare("HEAD").await.summary.base_commit, head(&repo));
    run(&repo, &["update-ref", "HEAD", original.as_str()]);

    for (name, lines) in [("a.txt", "-base\n+working\n"), ("new.txt", "+untracked\n")] {
        let diff = file(&given(), &repo, &request(&compared, name)).await.unwrap();
        assert_eq!(diff.base_commit, base);
        let listed = compared.summary.files.iter().find(|f| f.path == name).unwrap();
        assert!(listed.version.is_some());
        assert_eq!(diff.version, listed.version);
        let FileDiffBody::Patch { patch, .. } = diff.body else { panic!() };
        assert!(patch.ends_with(lines), "{patch}");
    }
}

#[tokio::test]
async fn a_missing_or_unsafe_base_never_falls_back_to_head() {
    let dir = tempfile::tempdir().unwrap();
    let repo = new_repo(dir.path());
    let compare = async |base: &str| {
        let range = DiffRange { base: base.into(), tip: None };
        summarize(&given(), &repo, &range, &[]).await.unwrap_err().code
    };

    for name in ["", "--output=x", "HEAD^", "main~1", "HEAD@{0}", "@{-1}", "main..HEAD", ":a.txt", "a\0b"] {
        assert_eq!(compare(name).await, ErrorCode::InvalidRequest, "{name}");
    }
    run(&repo, &["update-ref", "refs/other/base", "HEAD"]);
    for name in ["gone", "refs/other/base", "main-worktree/HEAD", &"a".repeat(40)] {
        assert_eq!(compare(name).await, ErrorCode::NotFound, "{name}");
    }
    run(&repo, &["checkout", "--orphan", "separate"]);
    run(&repo, &["commit", "-qm", "separate"]);
    assert_eq!(compare("main").await, ErrorCode::Worker);
}

#[tokio::test]
async fn only_full_commit_ids_can_identify_the_tip_and_the_endpoints_of_a_file() {
    let dir = tempfile::tempdir().unwrap();
    let repo = new_repo(dir.path());
    let mut range = DiffRange { base: "HEAD".into(), tip: Some(head(&repo)) };
    let compared = summarize(&given(), &repo, &range, &[]).await.unwrap();
    let read = async |request: ComparedFile| file(&given(), &repo, &request).await.unwrap_err().code;

    for name in ["main", "HEAD", "--output=x", &head(&repo).as_str()[..10]] {
        range.tip = Some(CommitId::from(name));
        let error = summarize(&given(), &repo, &range, &[]).await.unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidRequest);
        let mut asked = request(&compared, "a.txt");
        asked.tip = range.tip.clone();
        assert_eq!(read(asked).await, ErrorCode::InvalidRequest);
        let mut asked = request(&compared, "a.txt");
        asked.base = CommitId::from(name);
        assert_eq!(read(asked).await, ErrorCode::InvalidRequest);
    }
    let mut asked = request(&compared, "a.txt");
    asked.untracked = true;
    assert_eq!(read(asked).await, ErrorCode::InvalidRequest);
    assert_eq!(read(request(&compared, "../outside")).await, ErrorCode::InvalidRequest);
    let mut asked = request(&compared, "a.txt");
    asked.tip = Some(CommitId::from(run(&repo, &["rev-parse", "HEAD^{tree}"])));
    assert_eq!(read(asked).await, ErrorCode::NotFound);
}

#[tokio::test]
async fn only_missing_endpoints_authorized_by_the_hub_are_fetched_and_no_refs_move() {
    let dir = tempfile::tempdir().unwrap();
    let origin = new_repo(dir.path());
    run(dir.path(), &["clone", "-q", "repo", "clone"]);
    let repo = dir.path().join("clone");
    let refs = || run(&repo, &["show-ref", "--head"]);
    let before = refs();
    let fetch_head = repo.join(".git/FETCH_HEAD");
    std::fs::write(&fetch_head, "keep me").unwrap();
    run(&origin, &["commit", "--allow-empty", "-qm", "base"]);
    let base = head(&origin);
    std::fs::write(origin.join("a.txt"), "two\n").unwrap();
    run(&origin, &["commit", "-qam", "tip"]);
    let tip = head(&origin);
    run(&origin, &["tag", "at-tip"]);
    let range = DiffRange { base: base.to_string(), tip: Some(tip.clone()) };

    for fetch in [&[][..], std::slice::from_ref(&base), std::slice::from_ref(&tip)] {
        let refused = summarize(&given(), &repo, &range, fetch).await.unwrap_err();
        assert_eq!(refused.code, ErrorCode::NotFound);
    }
    let fetch = [base.clone(), tip.clone(), CommitId::from("a".repeat(40))];
    let compared = summarize(&given(), &repo, &range, &fetch).await.unwrap();

    assert_eq!(compared.summary.base_commit, base);
    assert_eq!(compared.tip, Some(tip));
    assert_eq!(compared.summary.lines, LineCounts { added: 1, removed: 1 });
    assert_eq!(refs(), before);
    assert_eq!(std::fs::read_to_string(fetch_head).unwrap(), "keep me");
    run(&repo, &["remote", "remove", "origin"]);
    assert_eq!(summarize(&given(), &repo, &range, &fetch).await.unwrap(), compared);

    run(&origin, &["commit", "--allow-empty", "-qm", "later"]);
    run(&repo, &["clone", "-q", "--bare", "../repo", "origin"]);
    let later = head(&origin);
    let range = DiffRange { tip: Some(later.clone()), ..range };
    let refused = summarize(&given(), &repo, &range, &[later]).await.unwrap_err();
    assert_eq!(refused.code, ErrorCode::NotFound, "a folder called origin isn't a remote");
}
