use super::*;

#[test]
fn a_newer_record_is_from_elsewhere_only_when_its_draft_isnt_the_one_kept_from_here() {
    let dir = tempfile::tempdir().unwrap();
    let drafts = Drafts::start(&keeping_hub(&dir.path().join("hub.sock"), 5));

    drafts.set(DraftChange::Composer(chat("a"), DraftToKeep::new("typed here")));
    drafts.flushed().recv_timeout(waiting::LIMIT).unwrap();

    assert!(
        !drafts.from_elsewhere(&KeptDraft::composer(&told("a", 5, "typed here"))),
        "the record the hub kept it in is this client's"
    );
    assert!(
        !drafts.from_elsewhere(&KeptDraft::composer(&told("a", 4, "typed before"))),
        "and so is an older one that arrives late"
    );
    assert!(
        !drafts.from_elsewhere(&KeptDraft::composer(&told("a", 6, "typed here"))),
        "and one newer for something else, such as its status"
    );
    assert!(drafts.from_elsewhere(&KeptDraft::composer(&told("a", 7, "typed elsewhere"))));
    assert!(
        drafts.from_elsewhere(&KeptDraft::composer(&told("b", 1, "typed elsewhere"))),
        "nothing was typed there here"
    );
    assert!(!drafts.from_elsewhere(&KeptDraft::composer(&told("c", 1, ""))), "nor anything elsewhere");
}

#[test]
fn a_draft_taken_from_a_record_isnt_from_elsewhere_until_another_is_made_there() {
    let dir = tempfile::tempdir().unwrap();
    let (client, _) = hub(&dir.path().join("hub.sock"), Answer::Answered);
    let drafts = Drafts::start(&client);
    let elsewhere = told("a", 3, "typed elsewhere");
    assert!(drafts.from_elsewhere(&KeptDraft::composer(&elsewhere)));

    drafts.took(KeptDraft::composer(&elsewhere));

    assert!(!drafts.from_elsewhere(&KeptDraft::composer(&elsewhere)));
    assert!(
        !drafts.from_elsewhere(&KeptDraft::composer(&told("a", 4, "typed elsewhere"))),
        "a newer record that carries it"
    );
    assert!(drafts.from_elsewhere(&KeptDraft::composer(&told("a", 5, "typed elsewhere again"))));
}

/// Meanwhile the composer shows the newest typed here, and once nothing is on its way, a newer record is taken.
#[test]
fn nothing_from_elsewhere_is_taken_while_a_draft_from_here_is_on_its_way() {
    let dir = tempfile::tempdir().unwrap();
    let (gone, _) = hub(&dir.path().join("gone.sock"), Answer::HangsUp);
    let drafts = Drafts::start(&gone);
    assert_eq!(
        drafts.take_composer(&told("b", 2, "typed elsewhere")).text,
        "typed elsewhere",
        "nothing was typed here"
    );
    drafts.typed(DraftChange::Composer(chat("a"), DraftToKeep::new("typed")));
    drafts.typed(DraftChange::Composer(chat("a"), DraftToKeep::new("typed as the hub went")));
    drafts.flushed().recv_timeout(waiting::LIMIT).unwrap();

    assert!(
        !drafts.from_elsewhere(&KeptDraft::composer(&told("a", 100, "typed elsewhere"))),
        "held back while what's typed here is on its way"
    );
    let shown = drafts.take_composer(&told("a", 3, "typed before")).text;
    assert_eq!(shown, "typed as the hub went", "the newest handed over, while there's no hub");
    assert!(drafts.caught_up().try_recv().is_err());
    drafts.reconnect(&keeping_hub(&dir.path().join("hub.sock"), 5));

    drafts.caught_up().recv_timeout(waiting::LIMIT).unwrap();
    assert!(!drafts.unkept(&DraftKey::Composer(chat("a"))));
    assert!(
        drafts.from_elsewhere(&KeptDraft::composer(&told("a", 100, "typed elsewhere"))),
        "a newer record, once nothing is on its way"
    );
    assert!(!drafts.from_elsewhere(&KeptDraft::composer(&told("a", 5, "typed as the hub went"))));
    assert_eq!(
        drafts.take_composer(&told("a", 100, "typed elsewhere")).text,
        "typed elsewhere",
        "and the composer shows it"
    );
}

#[test]
fn reopening_a_composer_keeps_the_saved_files_until_the_feed_catches_up() {
    let drafts = Drafts::started(None);
    let mut saved = told("a", 2, "Look here");
    saved.draft.files.push(file("image").attachment);
    drafts.took(KeptDraft::composer(&saved));

    let shown = drafts.take_composer(&told("a", 1, ""));
    assert_eq!(shown.files, [saved.draft.files[0].id.clone()]);
    assert_eq!(shown.text, "Look here");
    assert!(drafts.take_composer(&told("a", 3, "")).files.is_empty());
}

#[test]
fn reopening_a_question_keeps_the_local_answer_until_the_feed_catches_up() {
    use protocol::capability::asking::QuestionAnswer;
    use protocol::client::drafts::ChatQuestionAnswers;
    use protocol::model::{OpenQuestion, Place, Seq};

    let drafts = Drafts::started(None);
    let mut card = OpenQuestion {
        session_id: chat("a"),
        question_id: "q".into(),
        seq: Seq::FIRST,
        place: Place::new(1),
        questions: Vec::new(),
        draft: Vec::new(),
        rev: Rev::new(1),
    };
    let answers = vec![QuestionAnswer { typed: Some("Release".into()), picked: Vec::new() }];
    let edit = DraftChange::Question(ChatQuestionAnswers {
        id: card.session_id.clone(),
        question_id: card.question_id.clone(),
        answers: answers.clone(),
    });
    drafts.typed(edit);
    drafts.flushed().recv_timeout(waiting::LIMIT).unwrap();
    assert_eq!(drafts.take_question(&card), answers);

    let mut saved = card.clone();
    saved.draft.clone_from(&answers);
    saved.rev = Rev::new(2);
    let dir = tempfile::tempdir().unwrap();
    let client = crate::stand_in_hub::connect(&dir.path().join("hub.sock"), move |request| {
        use protocol::client::{ClientRequest, ClientResponse, ReplyOutcome};

        use crate::stand_in_hub::Does;
        let ClientRequest::ChatQuestionDraft(draft) = request else { return Does::Nothing };
        assert!(draft.typed_at_ms > 0);
        Does::Answers(Box::new(ReplyOutcome::Response(ClientResponse::OpenQuestion(saved.clone()))))
    });
    drafts.reconnect(&client);
    drafts.caught_up().recv_timeout(waiting::LIMIT).unwrap();
    assert_eq!(drafts.take_question(&card), answers);
    card.rev = Rev::new(3);
    assert!(drafts.take_question(&card).is_empty());
}
