use protocol::model::{Draft, DraftToKeep};

use super::id;
use crate::store::StoreError;
use crate::store::tests::{open_in, store_with_chat};

#[test]
fn a_draft_is_kept_until_another_replaces_it_and_an_empty_one_clears_it() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    assert_eq!(store.draft(&id()), Draft::default(), "nothing's typed yet");

    let (_, kept) = store.set_draft(&id(), &DraftToKeep::new("half a thought"), None).unwrap();

    assert!(kept);
    assert_eq!(store.draft(&id()).text, "half a thought");
    store.set_draft(&id(), &DraftToKeep::new("half a thought, and more"), None).unwrap();
    assert_eq!(store.draft(&id()).text, "half a thought, and more");
    let (_, cleared) = store.set_draft(&id(), &DraftToKeep::default(), None).unwrap();
    assert!(cleared);
    assert_eq!(store.draft(&id()), Draft::default());
}

#[test]
fn a_change_to_the_draft_gives_the_chat_a_newer_revision() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    let before = store.chat(&id()).unwrap().rev;

    store.set_draft(&id(), &DraftToKeep::new("typed"), None).unwrap();
    let after = store.chat(&id()).unwrap().rev;

    assert!(after > before, "clients follow records by revision, so the feed would miss it otherwise");
}

#[test]
fn a_draft_for_a_chat_that_isnt_there_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let store = open_in(dir.path());

    assert!(matches!(
        store.set_draft(&id(), &DraftToKeep::new("typed"), None),
        Err(StoreError::NotFound { kind: "chat", .. })
    ));
}

#[test]
fn only_a_change_in_draft_presence_wakes_the_chat_list() {
    use protocol::model::{DecisionDraft, SoFar};

    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    store
        .append(&id(), None, &protocol::fixtures::approval_request("q", protocol::fixtures::to_run("ls")).into())
        .unwrap();
    let unchanged =
        [store.watch_chat(&id()), store.watch_meta(&id()), store.watch_background(&id()), store.watch_queue(&id())];
    let mut composer = store.watch_composer(&id());
    let decision = store.watch_decision(&id());
    let mut list = store.watch_chats(&"w".into());

    for (text, edited, presence_changed) in [
        (" ", true, false),
        ("a", true, true),
        ("ab", true, false),
        ("ab", false, false),
        ("\t", true, true),
        ("", true, false),
    ] {
        let (kept, changed) = store.set_draft(&id(), &DraftToKeep::new(text), None).unwrap();
        assert_eq!(kept.draft.text, text);
        assert_eq!(changed, edited);
        assert!(unchanged.iter().all(|watch| !watch.has_changed().unwrap()));
        assert!(!decision.has_changed().unwrap());
        assert_eq!(composer.has_changed().unwrap(), edited, "{text:?}");
        assert_eq!(list.has_changed().unwrap(), presence_changed, "{text:?}");
        composer.borrow_and_update();
        list.borrow_and_update();
    }

    let draft = DecisionDraft {
        approval_id: "q".into(),
        so_far: SoFar::Use { chosen: None, words: "once".into(), writing: true },
    };
    store.set_decision_draft(&id(), &draft.approval_id, Some(&draft)).unwrap();
    assert!(decision.has_changed().unwrap());
    assert!(unchanged.iter().all(|watch| !watch.has_changed().unwrap()));
    assert!(!composer.has_changed().unwrap());
    assert!(!list.has_changed().unwrap());
}
