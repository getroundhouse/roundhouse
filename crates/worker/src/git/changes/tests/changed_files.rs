use std::path::Path;

use protocol::model::{ChangedFile, ChangedFileAt, ChangedFilesPage};
use protocol::worker::ListChangedFiles;

use super::super::ChangeSummaries;
use crate::git::tests::{new_repo, run};
use crate::testing::given;

const BOUND: usize = 2;

fn at(files: &[ChangedFile]) -> Vec<ChangedFileAt> {
    files.iter().map(ChangedFile::at).collect()
}

fn tracked(path: &str) -> ChangedFileAt {
    ChangedFileAt { untracked: false, path: path.into() }
}

fn untracked(path: &str) -> ChangedFileAt {
    ChangedFileAt { untracked: true, path: path.into() }
}

async fn page(summaries: &ChangeSummaries, worktree: &Path, after: &ChangedFileAt) -> ChangedFilesPage {
    let path = worktree.to_str().unwrap().to_owned();
    let asked = ListChangedFiles { path, base_ref: None, review: None, after: after.clone(), occurrence: 1 };
    summaries.page(&given(), &asked).await.unwrap()
}

fn changing_five(dir: &Path) -> std::path::PathBuf {
    let repo = new_repo(dir);
    std::fs::write(repo.join("b.txt"), "two\n").unwrap();
    run(&repo, &["add", "b.txt"]);
    run(&repo, &["commit", "-qm", "b"]);
    std::fs::write(repo.join("a.txt"), "changed\n").unwrap();
    std::fs::write(repo.join("b.txt"), "changed\n").unwrap();
    for name in ["u1.txt", "u2.txt", "u3.txt"] {
        std::fs::write(repo.join(name), "new\n").unwrap();
    }
    repo
}

#[tokio::test]
async fn changed_files_past_a_summary_are_read_a_page_at_a_time_to_the_last() {
    let dir = tempfile::tempdir().unwrap();
    let repo = changing_five(dir.path());
    let summaries = ChangeSummaries::listing_at_most(BOUND);

    let summary = summaries.summarize(&given(), &repo, None, None).await.unwrap();
    let first = page(&summaries, &repo, &summary.files[BOUND - 1].at()).await;
    let last = page(&summaries, &repo, &first.files[BOUND - 1].at()).await;

    assert_eq!((at(&summary.files), summary.left_out), (vec![tracked("a.txt"), tracked("b.txt")], 3));
    assert_eq!((at(&first.files), first.left_out), (vec![untracked("u1.txt"), untracked("u2.txt")], 1));
    assert_eq!((at(&last.files), last.left_out), (vec![untracked("u3.txt")], 0), "the last says so");
    assert_eq!((&first.base_commit, &last.base_commit), (&summary.base_commit, &summary.base_commit));
    let past_the_last = page(&summaries, &repo, &untracked("u3.txt")).await;
    assert_eq!((past_the_last.files, past_the_last.left_out), (Vec::new(), 0));
}

/// A page starts after a file, not at a count.
#[tokio::test]
async fn changed_files_added_or_removed_between_two_pages_shift_nothing_after_where_the_next_starts() {
    let dir = tempfile::tempdir().unwrap();
    let repo = changing_five(dir.path());
    let summaries = ChangeSummaries::listing_at_most(BOUND);
    let first = page(&summaries, &repo, &tracked("b.txt")).await;
    let after = first.files[BOUND - 1].at();

    std::fs::write(repo.join("a.txt"), "one\n").unwrap();
    std::fs::remove_file(repo.join("u1.txt")).unwrap();
    std::fs::write(repo.join("t0.txt"), "behind\n").unwrap();
    std::fs::write(repo.join("u4.txt"), "after\n").unwrap();
    let next = page(&summaries, &repo, &after).await;

    assert_eq!(after, untracked("u2.txt"));
    assert_eq!((at(&next.files), next.left_out), (vec![untracked("u3.txt"), untracked("u4.txt")], 0));
    let summary = summaries.summarize(&given(), &repo, None, None).await.unwrap();
    assert_eq!(at(&summary.files), [tracked("b.txt"), untracked("t0.txt")], "a new summary has what moved behind");
}
