#![cfg(test)]

use client_core::{DraftChange, DraftKey, Drafts, FileToSend, FilesFor, KeptDraft, ListWatch, RecordsFeed};
use protocol::attachment::MediaType;
use protocol::client::chat_controls::ChatStatus;
use protocol::client::chat_drafts::ChatDraftsClient;
use protocol::model::{
    AnswerSoFar, CommentDraft, DecisionDraft, DiffSide, Draft, DraftToKeep, NewWorkspaceDraftToKeep, SoFar, WorkspaceId,
};

use crate::support::{TestDaemon, wait_for_setup, wait_until};

#[test]
fn a_drafts_files_are_kept_across_a_restart_until_its_let_go_of_them() {
    let mut daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, chat) = daemon.workspace(&client);
    let drafts = Drafts::start(&client);
    let log = FileToSend::checked("build.log", MediaType::Text, b"error at line 42\n".to_vec()).unwrap();
    let never_given = FileToSend::checked("other.log", MediaType::Text, b"a line\n".to_vec()).unwrap();

    drafts.attach(FilesFor::Chat(chat.id.clone()), log.clone());
    let files = vec![log.attachment.id.clone(), never_given.attachment.id.clone()];
    drafts.set(DraftChange::Composer(
        chat.id.clone(),
        DraftToKeep { text: "look".to_string(), files, ..Default::default() },
    ));
    drafts.flushed().recv().unwrap();

    daemon.kill_hub();
    daemon.start_hub();
    let client = daemon.client();
    let (id, file) = (&chat.id, &log.attachment.id);
    let kept = test_hub::composer_draft(&client, id).draft;
    assert_eq!(kept.files, std::slice::from_ref(&log.attachment), "the hub leaves out one it wasn't given");
    assert_eq!(client.attachment_read(id, file).unwrap(), log.data);
    client.attachment_remove(id, file).unwrap();
    assert!(client.attachment_read(id, file).is_ok(), "the hub keeps a file the draft names");
    test_hub::save_composer(&client, id, DraftToKeep::new("look"));
    client.attachment_remove(id, file).unwrap();
    assert!(client.attachment_read(id, file).is_err());
}

/// The hub starting again comes between the two, so they can't be typed in the same millisecond.
#[test]
fn a_change_held_while_the_hub_was_gone_gives_way_to_one_typed_after_it_elsewhere() {
    let mut daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, chat) = daemon.workspace(&client);
    let hub = daemon.hub();
    let phone = hub.hub().drafts();
    daemon.kill_hub();
    phone.typed(DraftChange::Composer(chat.id.clone(), DraftToKeep::new("typed on the train")));
    phone.flushed().recv().unwrap();
    assert!(phone.unkept(&DraftKey::Composer(chat.id.clone())), "held for the next connection");
    daemon.start_hub();
    let desk = daemon.client();
    test_hub::save_composer(&desk, &chat.id, DraftToKeep::new("typed at the desk"));

    // The hub connects again by itself, and the phone's change goes then.
    phone.caught_up().recv_timeout(waiting::LIMIT).unwrap();
    let kept = test_hub::composer_draft(&desk, &chat.id);
    assert_eq!(kept.draft.text, "typed at the desk");
    assert!(phone.from_elsewhere(&KeptDraft::composer(&kept)), "so the phone shows it in place of the phone's draft");
}

#[test]
fn a_change_held_while_the_hub_was_gone_replaces_one_typed_before_it_elsewhere() {
    let mut daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, chat) = daemon.workspace(&client);
    let hub = daemon.hub();
    let phone = hub.hub().drafts();
    test_hub::save_composer(&daemon.client(), &chat.id, DraftToKeep::new("typed at the desk"));
    daemon.kill_hub();
    phone.typed(DraftChange::Composer(chat.id.clone(), DraftToKeep::new("typed on the train")));
    phone.flushed().recv().unwrap();
    daemon.start_hub();

    wait_until("the hub to be caught up on again", || hub.hub().caught_up());
    phone.flushed().recv().unwrap();
    assert!(!phone.unkept(&DraftKey::Composer(chat.id.clone())));
    assert_eq!(test_hub::composer_draft(&daemon.client(), &chat.id).draft.text, "typed on the train");
}

fn comment_in(feed: &RecordsFeed, id: &WorkspaceId) -> Option<String> {
    feed.snapshot().workspace_detail(id).and_then(|w| w.comment_draft.as_ref()).map(|draft| draft.text.clone())
}

#[test]
fn a_draft_and_a_comment_being_written_are_kept_across_a_restart_and_every_client_hears_of_them() {
    let mut daemon = TestDaemon::start();
    let client = daemon.client();
    let feed = RecordsFeed::start(&daemon.client());
    let (workspace, chat) = daemon.workspace(&client);
    let _detail = feed.follow_workspace(&workspace.id);
    let comment = CommentDraft {
        path: "README.md".into(),
        side: DiffSide::New,
        line: 2,
        range: Some(protocol::model::CommentRange {
            old: Some(protocol::model::LineSpan { first: 1, last: 3 }),
            new: Some(protocol::model::LineSpan { first: 1, last: 2 }),
            context: false,
        }),
        editing: None,
        text: "why?".into(),
    };
    let app = daemon.hub();
    let api = app.hub().client::<ChatDraftsClient>();
    let composer = ListWatch::new(api.composer(chat.id.clone()));
    wait_until("an empty composer", || composer.fresh().unwrap().is_some_and(|s| s.draft == Draft::default()));
    let setup = wait_for_setup(&client, &workspace.id);
    wait_until("setup and the first draft reading", || {
        let snapshot = feed.snapshot();
        snapshot.workspace(&workspace.id).is_some_and(|w| w.setup == setup)
            && snapshot.workspace_detail(&workspace.id).is_some_and(|w| w.comment_draft.is_none())
    });

    let drafted = test_hub::save_composer(&client, &chat.id, DraftToKeep::new("half a thought"));
    let commented = client.workspace_comment_draft(&workspace.id, Some(&comment)).unwrap();

    assert_eq!(drafted.draft.text, "half a thought");
    assert_eq!(test_hub::listed_chat(&client, &chat.id).activity.status, ChatStatus::Idle);
    assert_eq!(commented.comment_draft.as_ref(), Some(&comment));
    wait_until("the composer to hear the edit", || composer.fresh().unwrap().is_some_and(|s| s.draft == drafted.draft));
    wait_until("the feed to say what's being written", || comment_in(&feed, &workspace.id).as_deref() == Some("why?"));
    daemon.kill_hub();
    daemon.start_hub();
    let client = daemon.client();
    assert_eq!(test_hub::composer_draft(&client, &chat.id).draft, drafted.draft);
    let kept = test_hub::workspace_detail(&client, &workspace.id);
    assert_eq!(kept.comment_draft, Some(comment));
    assert_eq!(test_hub::save_composer(&client, &chat.id, DraftToKeep::default()).draft, Draft::default());
    assert_eq!(client.workspace_comment_draft(&workspace.id, None).unwrap().comment_draft, None);
}

#[test]
fn a_draft_answer_follows_the_open_request_across_a_restart() {
    let mut daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, chat) = daemon.workspace(&client);
    client.chat_prompt(&chat.id, "ask:Which day?=Monday/Friday", None).unwrap();
    let approval = crate::support::wait_for_approval(&client, &chat.id);
    let app = daemon.hub();
    let api = app.hub().client::<ChatDraftsClient>();
    let decision = ListWatch::new(api.decision(chat.id.clone(), approval.clone()));
    wait_until("the request with no draft", || decision.fresh().unwrap().is_some_and(|s| s.draft.is_none()));
    let so_far = AnswerSoFar { picked: Vec::new(), typed: "Tuesday".into(), other: true };
    let answer = DecisionDraft { approval_id: approval.clone(), so_far: SoFar::Answers { answers: vec![so_far] } };
    let save = |client: &client_core::Connection, draft| {
        client
            .send(|api: ChatDraftsClient| {
                api.save_decision(chat.id.clone(), client_core::new_request_id(), approval.clone(), draft)
            })
            .wait()
            .unwrap()
            .unwrap()
    };
    let saved = save(&client, Some(answer.clone()));
    assert_eq!(saved.draft.as_ref(), Some(&answer));
    wait_until("the answer to arrive", || decision.fresh().unwrap().is_some_and(|s| s.draft == saved.draft));
    daemon.kill_hub();
    daemon.start_hub();
    let client = daemon.client();
    assert_eq!(test_hub::decision_draft(&client, &chat.id, &approval).draft, Some(answer));
    assert_eq!(save(&client, None).draft, None);
    wait_until("the answer to clear", || decision.fresh().unwrap().is_some_and(|s| s.draft.is_none()));
}

#[test]
fn whats_in_the_new_workspace_dialog_is_kept_with_its_files_across_a_restart_and_every_client_hears_of_it() {
    let mut daemon = TestDaemon::start();
    let client = daemon.client();
    let feed = RecordsFeed::start(&daemon.client());
    let dialog_in = || feed.snapshot().new_workspace_draft().map(|draft| draft.text.clone());
    wait_until("client-core's first list", || dialog_in().is_some());
    let notes = FileToSend::checked("notes.txt", MediaType::Text, b"one\n".to_vec()).unwrap();
    let file = &notes.attachment.id;
    let added = client.new_workspace_draft_file_add(file, "notes.txt", MediaType::Text, notes.data.clone()).unwrap();
    let draft = NewWorkspaceDraftToKeep {
        text: "fix the login".into(),
        files: vec![file.clone()],
        mode: Some(protocol::fixtures::plan_mode()),
        ..NewWorkspaceDraftToKeep::default()
    };

    let kept = client.new_workspace_draft_keep(&draft).unwrap();

    assert_eq!(
        (kept.text.as_str(), kept.files.as_slice(), kept.mode),
        ("fix the login", [added].as_slice(), Some(protocol::fixtures::plan_mode()))
    );
    wait_until("the feed to say what's in the dialog", || dialog_in().as_deref() == Some("fix the login"));
    daemon.kill_hub();
    daemon.start_hub();
    let client = daemon.client();
    assert_eq!(client.records().unwrap().new_workspace_draft, Some(kept));
    assert_eq!(client.new_workspace_draft_file_read(file).unwrap(), notes.data);
    client.new_workspace_draft_file_remove(file).unwrap();
    assert!(client.new_workspace_draft_file_read(file).is_ok(), "the hub keeps a file the draft names");
    client.new_workspace_draft_keep(&NewWorkspaceDraftToKeep::default()).unwrap();
    client.new_workspace_draft_file_remove(file).unwrap();
    assert!(client.new_workspace_draft_file_read(file).is_err());
}
