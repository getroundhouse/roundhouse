use protocol::model::ReviewCommits;
use protocol::worker::ReviewBase;

use super::super::ChangeSummaries;
use crate::git::tests::{new_repo, run};
use crate::testing::given;

#[tokio::test]
async fn fetching_the_destination_keeps_the_whole_review_and_later_work_on_its_branch() {
    let dir = tempfile::tempdir().unwrap();
    let repo = new_repo(dir.path());
    let base = run(&repo, &["rev-parse", "HEAD"]);
    run(&repo, &["switch", "-qc", "feature"]);
    let add = |file: &str| {
        std::fs::write(repo.join(file), "work\n").unwrap();
        run(&repo, &["add", file]);
        run(&repo, &["commit", "-qm", file]);
        run(&repo, &["rev-parse", "HEAD"])
    };
    let lower = add("lower");
    let head = add("upper");
    let review = ReviewBase {
        branch: "feature".into(),
        commits: ReviewCommits { base: base.clone().into(), head: head.clone().into() },
    };
    let changes = ChangeSummaries::default();
    let read = async || changes.summarize(&given(), &repo, Some("origin/main"), Some(&review)).await.unwrap();

    for tip in [&base, &lower, &head] {
        run(&repo, &["update-ref", "refs/remotes/origin/main", tip]);
        let summary = read().await;
        assert_eq!(summary.base_commit.as_str(), base);
        assert_eq!(summary.files.len(), 2);
    }

    add("follow-up");
    std::fs::write(repo.join("untracked"), "live\n").unwrap();
    assert_eq!(read().await.files.len(), 4);
    run(&repo, &["switch", "-qc", "next", "origin/main"]);
    let next = read().await;
    assert_eq!(next.base_commit.as_str(), head);
    assert_eq!(next.files.len(), 1);
}

#[tokio::test]
async fn the_merge_strategy_doesnt_change_the_review_or_its_patch() {
    let dir = tempfile::tempdir().unwrap();
    let repo = new_repo(dir.path());
    let base = run(&repo, &["rev-parse", "HEAD"]);
    run(&repo, &["switch", "-qc", "feature"]);
    std::fs::write(repo.join("a.txt"), "work\n").unwrap();
    run(&repo, &["commit", "-qam", "feature"]);
    let head = run(&repo, &["rev-parse", "HEAD"]);
    run(&repo, &["switch", "-q", "main"]);
    std::fs::write(repo.join("other"), "elsewhere\n").unwrap();
    run(&repo, &["add", "other"]);
    run(&repo, &["commit", "-qm", "other"]);
    let destination = run(&repo, &["rev-parse", "HEAD"]);
    run(&repo, &["switch", "-qc", "rebased", "feature"]);
    run(&repo, &["rebase", "main"]);
    run(&repo, &["switch", "-qc", "squashed", "main"]);
    run(&repo, &["merge", "--squash", "feature"]);
    run(&repo, &["commit", "-qm", "squash"]);
    run(&repo, &["switch", "-q", "main"]);
    run(&repo, &["merge", "--no-ff", "-qm", "merge", "feature"]);
    run(&repo, &["switch", "-q", "feature"]);
    let review =
        ReviewBase { branch: "feature".into(), commits: ReviewCommits { base: destination.into(), head: head.into() } };
    let changes = ChangeSummaries::default();
    for tip in ["rebased", "squashed", "main"] {
        run(&repo, &["update-ref", "refs/remotes/origin/main", tip]);
        let listing = changes.summarize(&given(), &repo, Some("origin/main"), Some(&review)).await.unwrap();
        assert_eq!(listing.base_commit.as_str(), base, "{tip}");
        assert_eq!(listing.files.len(), 1);
        assert_eq!(listing.lines.added, 1);
        assert_eq!(listing.lines.removed, 1);
    }

    let request = protocol::worker::DiffFile {
        path: repo.to_str().unwrap().to_owned(),
        base_ref: Some("origin/main".into()),
        file: "a.txt".into(),
        untracked: false,
        from: None,
        first_line: 0,
        review: Some(review.clone()),
    };
    let file = crate::git::diff_file(&given(), &request).await.unwrap();
    assert_eq!(file.base_commit.as_str(), base);
    assert!(matches!(file.body, protocol::model::FileDiffBody::Patch { patch, .. } if patch.contains("+work")));

    run(&repo, &["reset", "--hard", "rebased"]);
    run(&repo, &["update-ref", "refs/remotes/origin/main", "rebased"]);
    let reset = changes.summarize(&given(), &repo, Some("origin/main"), Some(&review)).await.unwrap();
    assert!(reset.files.is_empty(), "a rewritten checkout no longer contains the reviewed head");
}
