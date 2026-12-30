use protocol::model::{DiffSide, SoFar};

use super::*;

fn denying(typed: &str) -> DecisionDraft {
    DecisionDraft {
        approval_id: "q".into(),
        so_far: SoFar::Use { chosen: None, words: typed.to_string(), writing: true },
    }
}

fn comment(text: &str) -> CommentDraft {
    CommentDraft {
        path: "src/lib.rs".into(),
        side: DiffSide::New,
        line: 12,
        range: None,
        editing: None,
        text: text.to_string(),
    }
}

fn workspace(id: &str) -> WorkspaceId {
    id.into()
}

/// The keeper keeps different drafts in no particular order.
fn sorted(mut said: Vec<(String, String)>) -> Vec<(String, String)> {
    said.sort();
    said
}

#[test]
fn a_decision_and_a_comment_are_each_kept_apart_from_the_chats_draft() {
    let dir = tempfile::tempdir().unwrap();
    let (client, heard) = hub(&dir.path().join("hub.sock"), Answer::Answered);
    let drafts = Drafts::start(&client);

    drafts.typed(DraftChange::Composer(chat("a"), DraftToKeep::new("typed")));
    drafts.typed(DraftChange::Decision(chat("a"), "q".into(), Some(denying("half"))));
    drafts.typed(DraftChange::Decision(chat("a"), "q".into(), Some(denying("half an answer"))));
    drafts.typed(DraftChange::Comment(workspace("w"), Some(comment("why?"))));

    assert!(drafts.unkept(&DraftKey::Decision(chat("a"), "q".into())));
    assert!(drafts.unkept(&DraftKey::Comment(workspace("w"))));
    let said = pairs(&[("a", "decision half an answer"), ("a", "typed"), ("w", "comment why?")]);
    assert_eq!(sorted(kept(&drafts, &heard)), said, "only the newest of each");
    let keys =
        [DraftKey::Composer(chat("a")), DraftKey::Decision(chat("a"), "q".into()), DraftKey::Comment(workspace("w"))];
    assert!(keys.iter().all(|key| !drafts.unkept(key)));
}

fn drafted(rev: u64, typed: &str) -> protocol::client::chat_drafts::KeptDecision {
    protocol::client::chat_drafts::KeptDecision {
        id: chat("a"),
        approval: "q".into(),
        open: true,
        rev: Rev::new(rev),
        draft: Some(denying(typed)),
    }
}

#[test]
fn each_draft_tells_what_was_made_elsewhere_by_its_own_copy() {
    let dir = tempfile::tempdir().unwrap();
    let drafts = Drafts::start(&keeping_hub(&dir.path().join("hub.sock"), 5));

    drafts.set(DraftChange::Decision(chat("a"), "q".into(), Some(denying("half"))));
    drafts.flushed().recv_timeout(waiting::LIMIT).unwrap();
    drafts.set(DraftChange::Comment(workspace("w"), Some(comment("why?"))));
    drafts.flushed().recv_timeout(waiting::LIMIT).unwrap();

    assert!(
        !drafts.from_elsewhere(&KeptDraft::decision(&drafted(5, "half"))),
        "the record the hub kept it in is this client's"
    );
    assert!(!drafts.from_elsewhere(&KeptDraft::decision(&drafted(7, "half"))), "and one newer for something else");
    assert!(drafts.from_elsewhere(&KeptDraft::decision(&drafted(8, "half an answer"))));
    let typed_elsewhere = told("a", 5, "typed elsewhere");
    assert!(
        drafts.from_elsewhere(&KeptDraft::composer(&typed_elsewhere)),
        "nothing was typed in the chat's composer here"
    );
    assert!(!drafts.from_elsewhere(&KeptDraft::comment(&detail("w", 6, Some(comment("why?"))))));
    assert!(drafts.from_elsewhere(&KeptDraft::comment(&detail("w", 7, Some(comment("why not?"))))));
}

#[test]
fn a_decision_or_a_comment_taken_from_a_record_isnt_from_elsewhere_until_another_is_made_there() {
    let dir = tempfile::tempdir().unwrap();
    let (client, _) = hub(&dir.path().join("hub.sock"), Answer::Answered);
    let drafts = Drafts::start(&client);

    drafts.took(KeptDraft::decision(&drafted(3, "half")));
    drafts.took(KeptDraft::comment(&detail("w", 3, Some(comment("why?")))));

    assert!(!drafts.from_elsewhere(&KeptDraft::decision(&drafted(4, "half"))));
    assert!(drafts.from_elsewhere(&KeptDraft::decision(&drafted(5, "half an answer"))));
    assert!(!drafts.from_elsewhere(&KeptDraft::comment(&detail("w", 4, Some(comment("why?"))))));
    assert!(drafts.from_elsewhere(&KeptDraft::comment(&detail("w", 5, None))));
}

#[test]
fn restored_drafts_can_be_older_or_empty_but_cannot_displace_local_edits() {
    let dir = tempfile::tempdir().unwrap();
    let drafts = Drafts::started(None);
    drafts.took(KeptDraft::comment(&detail("w", 92, Some(comment("before restore")))));
    drafts.typed(DraftChange::Comment(workspace("local"), Some(comment("local"))));
    drafts.take_composer(&told("a", 90, "before restore"));
    drafts.take_decision(&drafted(91, "before restore"));
    drafts.typed(DraftChange::Composer(chat("b"), DraftToKeep::new("local")));
    let empty = told("a", 2, "");
    let earlier = drafted(3, "restored");
    drafts.reconnect(&keeping_hub(&dir.path().join("hub.sock"), 5));
    assert!(drafts.from_elsewhere(&KeptDraft::comment(&detail("w", 1, None))));
    assert!(!drafts.from_elsewhere(&KeptDraft::comment(&detail("local", 1, None))));
    assert!(drafts.from_elsewhere(&KeptDraft::composer(&empty)));
    assert!(drafts.take_composer(&empty).text.is_empty());
    assert!(drafts.from_elsewhere(&KeptDraft::decision(&earlier)));
    assert_eq!(drafts.take_decision(&earlier), earlier.draft);
    assert_eq!(drafts.take_composer(&told("b", 1, "before")).text, "local");
    drafts.flushed().recv_timeout(waiting::LIMIT).unwrap();
    assert_eq!(drafts.take_composer(&told("b", 1, "before")).text, "local");
    drafts.set(DraftChange::Decision(chat("a"), "q".into(), Some(denying("newer"))));
    drafts.flushed().recv_timeout(waiting::LIMIT).unwrap();
    assert_eq!(drafts.take_decision(&earlier), Some(denying("newer")));
}

fn detail(id: &str, rev: u64, draft: Option<CommentDraft>) -> protocol::client::workspaces::WorkspaceDetail {
    writing(id, rev, draft).into()
}
