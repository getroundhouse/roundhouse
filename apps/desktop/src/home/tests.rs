use protocol::model::Workspace;
use protocol::model::{RepoId, WorkspaceStatus};

use super::{ArchiveFilter, Sort, listed};

fn workspace(name: &str, repo: &str, status: WorkspaceStatus, created_at_ms: i64) -> Workspace {
    let branch = format!("branch-{name}").into();
    Workspace { repo_id: repo.into(), branch, status, created_at_ms, ..protocol::fixtures::workspace(name) }
}

fn names(workspaces: &[Workspace], listed: &[usize]) -> Vec<String> {
    listed.iter().map(|&i| workspaces[i].name.clone()).collect()
}

#[spec_link::spec("home.md", "beside-the-search-you-choose-what-the-list-shows-and-its-order")]
#[test]
fn it_lists_the_workspace_last_worked_in_first_and_one_never_worked_in_by_when_it_was_made() {
    use WorkspaceStatus::Ready;
    let mut workspaces =
        [workspace("alder", "r", Ready, 10), workspace("birch", "r", Ready, 30), workspace("cedar", "r", Ready, 20)];
    workspaces[0].user_active_at_ms = Some(40);

    let order = listed(&workspaces, None, ArchiveFilter::Hide, Sort::LastActive, "");

    assert_eq!(names(&workspaces, &order), ["alder", "birch", "cedar"]);
}

#[spec_link::spec("home.md", "beside-the-search-you-choose-what-the-list-shows-and-its-order")]
#[test]
fn it_sorts_by_when_each_was_made_or_by_name_in_any_case() {
    use WorkspaceStatus::Ready;
    let workspaces =
        [workspace("cedar", "r", Ready, 30), workspace("alder", "r", Ready, 10), workspace("Birch", "r", Ready, 20)];

    let created = listed(&workspaces, None, ArchiveFilter::Hide, Sort::Newest, "");
    let by_name = listed(&workspaces, None, ArchiveFilter::Hide, Sort::Name, "");

    assert_eq!(names(&workspaces, &created), ["cedar", "Birch", "alder"]);
    assert_eq!(names(&workspaces, &by_name), ["alder", "Birch", "cedar"]);
}

#[spec_link::spec("home.md", "each-row-is-a-workspace-with-its-mark-its-name-and-its-project")]
#[spec_link::spec(
    "home.md",
    "archived-workspaces-are-listed-on-home-and-nowhere-else-once-you-choose-to-show-them-and-clicking-one-brings-it-back"
)]
#[spec_link::spec("home.md", "beside-the-search-you-choose-what-the-list-shows-and-its-order")]
#[test]
fn it_shows_archived_workspaces_only_when_asked_and_never_one_being_made() {
    use WorkspaceStatus::{Archived as Gone, Archiving, Creating, Ready, Restoring, Unknown};
    let workspaces = [
        workspace("ready", "r", Ready, 6),
        workspace("going", "r", Archiving, 5),
        workspace("making", "r", Creating, 4),
        workspace("gone", "r", Gone, 3),
        workspace("coming-back", "r", Restoring, 2),
        workspace("strange", "r", Unknown, 1),
    ];
    let shown = |archived| names(&workspaces, &listed(&workspaces, None, archived, Sort::Newest, ""));

    // One on its way out or back is where it was until it gets there.
    assert_eq!(shown(ArchiveFilter::Hide), ["ready", "going"]);
    assert_eq!(shown(ArchiveFilter::Show), ["ready", "going", "gone", "coming-back"]);
    assert_eq!(shown(ArchiveFilter::Only), ["gone", "coming-back"]);
}

#[spec_link::spec("home.md", "the-search-along-the-top-narrows-the-list-as-you-type")]
#[spec_link::spec("home.md", "beside-the-search-you-choose-what-the-list-shows-and-its-order")]
#[test]
fn it_narrows_to_a_repository_and_to_what_the_search_matches() {
    use WorkspaceStatus::Ready;
    let mut titled = workspace("elm", "other", Ready, 1);
    titled.title = Some(protocol::model::Title::typed("Fix the Login bug").unwrap());
    let workspaces = [workspace("alder", "r", Ready, 3), workspace("logins", "r", Ready, 2), titled];
    let repo = RepoId::from("r");

    let in_repo = listed(&workspaces, Some(&repo), ArchiveFilter::Hide, Sort::Newest, "");
    let searched = listed(&workspaces, None, ArchiveFilter::Hide, Sort::Newest, " LOGIN ");
    let by_branch = listed(&workspaces, None, ArchiveFilter::Hide, Sort::Newest, "branch-ald");

    assert_eq!(names(&workspaces, &in_repo), ["alder", "logins"]);
    assert_eq!(names(&workspaces, &searched), ["logins", "elm"]);
    assert_eq!(names(&workspaces, &by_branch), ["alder"]);
}
