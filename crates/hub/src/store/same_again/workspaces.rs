use protocol::client::aws::SaveAwsRole;
use protocol::fixtures;
use protocol::model::{BranchName, DiffComment, DiffSide, ProjectId, RepoUrl, Rev};

use super::super::Store;
use super::rule::Said;
use crate::lifecycle::Input;

pub(super) fn repository(store: &Store) -> Rev {
    store.repository_in(&"r".into(), None).unwrap().rev
}

pub(super) fn repo(store: &Store) -> Rev {
    store.get_project(&"r".into()).unwrap().rev
}

pub(super) fn read_address(store: &Store) -> Said {
    let url = RepoUrl::try_from("https://github.com/ada/roundhouse.git".to_owned()).unwrap();
    Said::Changed(store.read_repo_url(&"repo-r".into(), "/repo", Some(&url)).unwrap().is_some())
}

pub(super) fn aws_role(store: &Store) -> Said {
    let (project, role) = (ProjectId::from("r"), Some(fixtures::aws_role("Deploy")));
    let save = SaveAwsRole { expected: store.aws_role(&project).unwrap(), project, role };
    Said::record(&store.transaction(|tx| Store::save_aws_role(tx, &save)).unwrap())
}

pub(super) fn workspace(store: &Store) -> Rev {
    store.get_workspace(&"w".into()).unwrap().rev
}

pub(super) fn setup(store: &Store) -> Said {
    Said::Changed(store.advance_workspace(&"w".into(), Input::StartSetup, None).unwrap().is_some())
}

/// Sets the branch of `w`, as archiving it does to record the branch its worktree was on.
pub(super) fn branch(store: &Store) -> Said {
    Said::Changed(store.set_workspace_branch(&"w".into(), &BranchName::from("alder/renamed")).unwrap())
}

pub(super) fn comment(store: &Store) -> Rev {
    store.list_comments(&"w".into()).unwrap()[0].rev
}

pub(super) fn commented(store: &Store) {
    let comment = DiffComment {
        id: "c".into(),
        workspace_id: "w".into(),
        path: "src/lib.rs".into(),
        side: DiffSide::New,
        line: 12,
        range: None,
        text: "why?".into(),
        created_at_ms: 1,
        rev: Rev::default(),
    };
    store.add_comment(&comment, None).unwrap();
}

pub(super) fn edit(store: &Store) -> Said {
    Said::record(&store.edit_comment(&"c".into(), "why not?").unwrap().made)
}

pub(super) fn child(store: &Store) -> Rev {
    store.child_rev("a")
}

pub(super) fn made_child(store: &Store) {
    store.insert_child(&fixtures::child_worktree("a"));
}

pub(super) fn remove_child(store: &Store) -> Said {
    Said::Changed(store.child_removed(&"a".into()).unwrap())
}
