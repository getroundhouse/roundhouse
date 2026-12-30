use protocol::event::EventBody;
use protocol::model::{AnswerSoFar, CommentDraft, DecisionDraft, DiffSide, SoFar, WorkspaceId};

use super::id;
use crate::store::tests::{open_in, store_with_chat};
use crate::store::{StoreError, cancelled_approval};

fn ask(store: &crate::store::Store, approval: &str) {
    use protocol::fixtures::{approval_request, asking, question};
    let request =
        approval_request(approval, asking(vec![question("Which?", &["A", "B"], false), question("Why?", &[], false)]));
    store.append(&id(), None, &request.into()).unwrap();
}

fn answer(typed: &str) -> DecisionDraft {
    let so_far = AnswerSoFar { picked: vec![1], typed: typed.to_string(), other: true };
    DecisionDraft { approval_id: "q".into(), so_far: SoFar::Answers { answers: vec![so_far, AnswerSoFar::default()] } }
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

#[test]
fn a_decision_being_drafted_is_kept_until_another_replaces_it_and_none_clears_it() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    ask(&store, "q");
    assert_eq!(store.decision_draft(&id()), None, "nothing's typed yet");
    let before = store.chat(&id()).unwrap().rev;

    let (_, kept) = store.set_decision_draft(&id(), &"q".into(), Some(&answer("half"))).unwrap();

    assert!(kept);
    assert!(
        store.chat(&id()).unwrap().rev > before,
        "clients follow records by revision, so the feed would miss it otherwise"
    );
    assert_eq!(store.decision_draft(&id()), Some(answer("half")));
    store.set_decision_draft(&id(), &"q".into(), Some(&answer("half an answer"))).unwrap();
    let (_, again) = store.set_decision_draft(&id(), &"q".into(), Some(&answer("half an answer"))).unwrap();
    assert!(!again, "nothing changed, so nothing is announced");
    assert_eq!(store.decision_draft(&id()), Some(answer("half an answer")));
    let cleared = [None, None].map(|draft| store.set_decision_draft(&id(), &"q".into(), draft).unwrap().1);
    assert_eq!(cleared, [true, false]);
    assert_eq!(store.decision_draft(&id()), None);
}

#[test]
fn closing_a_chat_lets_go_of_the_decision_being_drafted_and_it_keeps_none_after() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    ask(&store, "q");
    store.set_decision_draft(&id(), &"q".into(), Some(&answer("half"))).unwrap();

    store.closes("s", true);

    assert_eq!(store.decision_draft(&id()), None);
    let (_, typed_late) = store.set_decision_draft(&id(), &"q".into(), Some(&answer("typed as it closed"))).unwrap();
    assert!(!typed_late, "a closed chat keeps none");
}

#[test]
fn deciding_a_request_takes_the_draft_of_it_and_none_is_kept_for_it_after() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    ask(&store, "q");
    store.set_decision_draft(&id(), &"q".into(), Some(&answer("half"))).unwrap();
    store.append(&id(), None, &cancelled_approval("another".into())).unwrap();
    let decision_draft = || store.decision_draft(&id());
    assert_eq!(decision_draft(), Some(answer("half")), "another question's answer isn't this one's");

    store.append(&id(), None, &cancelled_approval("q".into())).unwrap();

    assert_eq!(decision_draft(), None);
    let (_, typed_late) =
        store.set_decision_draft(&id(), &"q".into(), Some(&answer("typed elsewhere as it was answered"))).unwrap();
    assert!(!typed_late, "nobody can send it now");
    let next = DecisionDraft { approval_id: "next".into(), ..answer("for the next question") };
    ask(&store, "next");
    assert!(store.set_decision_draft(&id(), &next.approval_id, Some(&next)).unwrap().1);
    for old in ["missing", "q"] {
        let stale = DecisionDraft { approval_id: old.into(), ..answer("late") };
        for draft in [Some(&stale), None] {
            let (saved, changed) = store.set_decision_draft(&id(), &stale.approval_id, draft).unwrap();
            assert!(!changed);
            assert!(!saved.open);
            assert!(saved.draft.is_none());
            assert_eq!(decision_draft().as_ref(), Some(&next));
        }
    }
}

#[test]
fn a_draft_with_nothing_chosen_or_typed_is_kept_as_none() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    ask(&store, "q");
    store.set_decision_draft(&id(), &"q".into(), Some(&answer("half"))).unwrap();
    let other = AnswerSoFar { other: true, ..AnswerSoFar::default() };
    let nothing = DecisionDraft {
        approval_id: "q".into(),
        so_far: SoFar::Answers { answers: vec![other, AnswerSoFar::default()] },
    };

    let (_, kept) = store.set_decision_draft(&id(), &nothing.approval_id, Some(&nothing)).unwrap();

    assert!(kept);
    assert_eq!(store.decision_draft(&id()), None);
    assert!(!store.set_decision_draft(&id(), &"q".into(), None).unwrap().1, "it's the same as none");
}

#[test]
fn a_comment_being_written_is_kept_on_its_workspace_until_none_clears_it() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    let workspace = WorkspaceId::from("w");
    let before = store.get_workspace(&workspace).unwrap();
    assert_eq!(before.comment_draft, None, "nothing's being written yet");

    let (kept, changed) = store.set_comment_draft(&workspace, Some(&comment("half"))).unwrap();

    assert!(changed);
    assert!(kept.rev > before.rev, "clients follow records by revision, so the feed would miss it otherwise");
    assert_eq!(kept, store.get_workspace(&workspace).unwrap(), "it comes back as stored");
    assert_eq!(kept.comment_draft, Some(comment("half")));
    let editing = CommentDraft { editing: Some("c".into()), ..comment("changed") };
    store.set_comment_draft(&workspace, Some(&editing)).unwrap();
    let (again, changed) = store.set_comment_draft(&workspace, Some(&editing)).unwrap();
    assert!(!changed, "nothing changed, so nothing is announced");
    assert_eq!(again.comment_draft, Some(editing));
    let cleared = [None, None].map(|draft| store.set_comment_draft(&workspace, draft).unwrap().1);
    assert_eq!(cleared, [true, false]);
    assert_eq!(store.get_workspace(&workspace).unwrap().comment_draft, None);
}

#[test]
fn a_comment_being_written_on_a_workspace_that_isnt_there_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let store = open_in(dir.path());

    let refused = store.set_comment_draft(&"w".into(), Some(&comment("half")));

    assert!(matches!(refused, Err(StoreError::NotFound { kind: "workspace", .. })), "{refused:?}");
}

#[test]
fn secret_answers_never_reach_the_shared_draft_or_recorded_decision() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    let request: EventBody = serde_json::from_value(serde_json::json!({
        "type":"approval_requested","approval_id":"q",
        "request":{"asks":{"asks":"questions","questions":[
            {"text":"Secret?","typed":"secret"},{"text":"Public?","typed":"yes"}
        ]}}
    }))
    .unwrap();
    store.append(&id(), None, &request).unwrap();
    let secret = AnswerSoFar { typed: "synthetic-secret".into(), other: true, picked: Vec::new() };
    let public = AnswerSoFar { typed: "public".into(), other: true, picked: Vec::new() };
    let draft =
        DecisionDraft { approval_id: "q".into(), so_far: SoFar::Answers { answers: vec![secret, public.clone()] } };
    let (reply, _) = store.set_decision_draft(&id(), &draft.approval_id, Some(&draft)).unwrap();
    let kept = store.decision_draft(&id()).unwrap();
    assert_eq!(kept.so_far, SoFar::Answers { answers: vec![AnswerSoFar::default(), public] });
    assert_eq!(reply.draft, Some(kept));
}
