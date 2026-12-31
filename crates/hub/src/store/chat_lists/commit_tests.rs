use protocol::model::{
    BranchName, ClientDevice, CommentDraft, DiffComment, DiffSide, Ending, Rev, Withdrawal, WorkspaceId,
    WorkspaceStatus,
};

use crate::store::tests::{ask_question, new_chat, store_with_chat};
use crate::store::{Creation, Store, WorkspacePlacement};

/// The write has to wake `view`, and every other view it leaves out of date.
fn refreshes(store: &Store, view: &str, write: impl FnOnce()) {
    let woken = store.watches("s");
    write();
    let woken = woken();
    assert!(woken.contains(&view), "{view} isn't among {woken:?}");
}

#[test]
fn a_write_to_a_workspace_or_its_comments_refreshes_its_detail_and_the_directory() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    let id = WorkspaceId::from("w");
    let detail = |write: &dyn Fn()| refreshes(&store, "detail", write);
    let branch = BranchName::from("renamed");
    detail(&|| drop(store.workspace_ready(&id, "/moved", &"alder".into(), "main").unwrap()));
    detail(&|| assert!(store.set_workspace_branch(&id, &branch).unwrap()));
    detail(&|| assert!(store.set_workspace_pull_request(&id, None, Some(&branch)).unwrap().is_some()));
    detail(&|| drop(store.create_chat(&new_chat("another", "w"), Creation::Seed).unwrap()));

    let (path, side) = ("file".to_owned(), DiffSide::New);
    let draft = CommentDraft { path, side, line: 1, range: None, editing: None, text: "why?".into() };
    detail(&|| assert!(store.set_comment_draft(&id, Some(&draft)).unwrap().1));
    let comment = DiffComment {
        id: "c".into(),
        workspace_id: id.clone(),
        path: "another".into(),
        side,
        line: 1,
        range: None,
        text: "why?".into(),
        created_at_ms: 1,
        rev: Rev::default(),
    };
    detail(&|| assert_eq!(store.add_comment(&comment, None).unwrap().workspace, None));
    detail(&|| assert_eq!(store.edit_comment(&comment.id, "how?").unwrap().workspace, None));
    detail(&|| assert!(store.delete_comment(&comment.id).unwrap().made.is_some()));

    let mut making = protocol::fixtures::workspace("making");
    (making.name, making.status) = ("birch".into(), WorkspaceStatus::Creating);
    let placement = WorkspacePlacement::local_checkout("/repo");
    refreshes(&store, "sidebar", || drop(store.insert_workspace(&making, &placement, None).unwrap().unwrap()));
    refreshes(&store, "sidebar", || {
        drop(store.rename_unready_workspace(&making.id, "cedar", &branch).unwrap().unwrap());
    });
}

#[test]
fn a_write_to_what_a_chat_asked_proposed_or_read_out_refreshes_its_records() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    let id = "s".into();
    let related = |write: &dyn Fn()| refreshes(&store, "related", write);
    let key = ask_question(&store, "a").question_id;
    let typed = [protocol::capability::asking::QuestionAnswer { typed: Some("On main".into()), picked: vec![] }];
    related(&|| drop(store.draft_question(&id, &key, &typed, 2_000).unwrap()));

    let proposal = protocol::fixtures::proposal("p");
    related(&|| store.judged(&store.insert_proposal(&proposal, &"k".into()).unwrap().1));
    let withdrawal = Withdrawal { why: "Done".into(), call: None, at_ms: 5 };
    related(&|| drop(store.withdraw_proposal(&proposal.id, &withdrawal).unwrap()));

    let device = ClientDevice { id: "d".into(), name: "Mac".into() };
    store.plays("s", |chat| store.start_conversation(chat, &device));
    related(&|| {
        store.plays("s", |chat| store.reply_ended(chat, Some(&device), &"m".into(), Ending::ToTheEnd));
    });
    related(&|| drop(store.closes("s", true)));
    assert!(store.open_question(&id, &key).unwrap().draft.is_empty());
}
