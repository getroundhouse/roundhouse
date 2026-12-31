use protocol::model::{DecisionDraft, Draft, DraftToKeep, SoFar};

use super::id;
use crate::store::tests::{open_in, store_with_chat};
use crate::store::{StoreError, cancelled_approval};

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
fn each_draft_edit_is_saved_but_only_a_change_in_presence_wakes_the_chat_list() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    let request = protocol::fixtures::approval_request("ask", protocol::fixtures::to_run("ls"));
    let woken = store.watches("s");
    store.append(&id(), None, &request.into()).unwrap();
    assert!(woken().contains(&"decision"));
    assert_eq!(store.draft(&id()), Draft::default());
    let presence = ["composer", "tabs", "sidebar"];

    for (text, edited, views) in [
        (" ", true, &presence[..1]),
        ("a", true, &presence),
        ("ab", true, &presence[..1]),
        ("ab", false, &[]),
        ("\t", true, &presence),
        ("", true, &presence[..1]),
    ] {
        let before = store.chat(&id()).unwrap().rev;
        let woken = store.watches("s");
        let (kept, changed) = store.set_draft(&id(), &DraftToKeep::new(text), None).unwrap();
        assert_eq!((kept.draft.text.as_str(), changed), (text, edited));
        assert_eq!(woken(), views, "{text:?}");
        assert_eq!(store.draft(&id()), Draft { text: text.into(), ..Draft::default() });
        assert_eq!(store.chat(&id()).unwrap().rev > before, edited, "{text:?}");
    }

    let so_far = SoFar::Use { chosen: None, words: "once".into(), writing: true };
    let draft = DecisionDraft { approval_id: "ask".into(), so_far };
    let woken = store.watches("s");
    store.set_decision_draft(&id(), &draft.approval_id, Some(&draft)).unwrap();
    assert_eq!(woken(), ["decision"]);
    let woken = store.watches("s");
    store.append(&id(), None, &cancelled_approval("ask".into())).unwrap();
    assert!(woken().contains(&"decision"));
}
