use std::time::Instant;

use protocol::client::log::TranscriptScope;
use protocol::client::transcripts::{Group, PreviewOutcome, SEARCH_TIMEOUT, Search, SearchOutcome, Spelling};
use protocol::event::EventBody;
use protocol::find::NeedleError;
use protocol::fixtures::events::user_prompt;
use protocol::model::{ArchiveFilter, DeviceId, Place, RevisionNumber, Seq};
use protocol::prompt::{Prompt, PromptFrom};

use crate::store::tests::{another_workspace, idle_session, store_with_session};

fn search(query: &str) -> Search {
    Search { query: query.to_owned(), scope: TranscriptScope::default() }
}

#[test]
fn replacing_a_hit_with_the_same_time_and_count_invalidates_the_selected_offset() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let chat = "s".into();
    let phone = "phone".into();
    let query = search("sidebar");
    let deadline = Instant::now() + SEARCH_TIMEOUT;
    let read = || {
        let result = store.search_page(&phone, &query, None, deadline, 4096).unwrap();
        let SearchOutcome::Found { groups, mode, next: None } = result else { panic!() };
        assert_eq!(mode, Spelling::AllowTypos);
        groups[0].clone()
    };
    let preview = |group: &Group, offset| {
        store.preview_match(&phone, &query, Spelling::AllowTypos, group, offset, deadline).unwrap()
    };
    let from = PromptFrom::ProposalResponse {
        by: Some("other".into()),
        proposal: "p".into(),
        revision: RevisionNumber::FIRST,
    };
    let response = EventBody::UserPrompt { client_msg_id: None, prompt: Prompt::new("sidebar choice"), from };
    store.seed_events(&chat, &[(8, user_prompt("sidebar first")), (8, response)]).unwrap();
    let before = read();
    let PreviewOutcome::Found(first) = preview(&before, 0) else { panic!() };
    assert_eq!((first.seq, first.place), (Seq::new(2), Place::new(2)));
    assert!(first.from_agent && !first.matched_reply);
    assert_eq!(first.prompt.as_deref(), Some("sidebar choice"));
    assert_eq!(preview(&before, 2), PreviewOutcome::OutOfRange);

    store.seed_events(&chat, &[(9, EventBody::PromptDropped { prompt: Seq::new(2) })]).unwrap();
    assert_eq!(preview(&before, 0), PreviewOutcome::MatchesExpired);
    let remaining = read();
    assert_eq!(remaining.summary.count, 1);
    store.seed_events(&chat, &[(8, user_prompt("sidebar replacement"))]).unwrap();
    let after = read();
    assert_eq!(after.summary, before.summary);
    assert_eq!(preview(&remaining, 0), PreviewOutcome::MatchesExpired);
    assert_eq!(preview(&before, 0), PreviewOutcome::MatchesExpired);
    let PreviewOutcome::Found(replacement) = preview(&after, 0) else { panic!() };
    assert_eq!(replacement.seq, Seq::new(4));
    let PreviewOutcome::Found(survivor) = preview(&after, 1) else { panic!() };
    assert_eq!(survivor.seq, Seq::FIRST);

    store.seed_events(&chat, &[(10, user_prompt("sidebar later"))]).unwrap();
    assert_eq!(read().summary.count, 3);
    assert_eq!(preview(&after, 0), PreviewOutcome::Found(replacement));
    assert_eq!(preview(&after, 1), PreviewOutcome::Found(survivor));
}

#[test]
fn a_reference_requires_the_same_caller_query_filters_spelling_and_workspace() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let query = search("MCP hub");
    let deadline = Instant::now() + SEARCH_TIMEOUT;
    let phone = "phone".into();
    another_workspace(&store, "z");
    let mut chat = idle_session(1);
    chat.session.id = "second".into();
    chat.session.workspace_id = "z".into();
    store.insert_session(&chat, None).unwrap();
    for id in ["s", "second"] {
        store.seed_events(&id.into(), &[(2, user_prompt("MCP hub")), (4, user_prompt("hub on the MCP"))]).unwrap();
    }
    let result = store.search_page(&phone, &query, None, deadline, 4096).unwrap();
    let SearchOutcome::Found { mode, groups, .. } = result else { panic!() };
    let group = &groups[0];
    let read = |key: &DeviceId, query: &Search, mode, group: &Group| {
        store.preview_match(key, query, mode, group, 0, deadline).unwrap()
    };
    let PreviewOutcome::Found(hit) = read(&phone, &query, mode, group) else { panic!() };
    assert_eq!((hit.at_ms, group.summary.newest_ms), (2, 4));
    let mut project = query.clone();
    project.scope.project_id = Some("r".into());
    let mut filter = query.clone();
    filter.scope.archive = ArchiveFilter::Hide;
    let mut moved = groups[1].clone();
    assert!(matches!(read(&phone, &query, mode, &moved), PreviewOutcome::Found(_)));
    moved.matches = group.matches;
    let mut changed_count = group.clone();
    changed_count.summary.count += 1;
    for changed in [
        read(&"other".into(), &query, mode, group),
        read(&phone, &search("mcp hub"), mode, group),
        read(&phone, &project, mode, group),
        read(&phone, &filter, mode, group),
        read(&phone, &query, Spelling::AsTyped, group),
        read(&phone, &query, mode, &moved),
        read(&phone, &query, mode, &changed_count),
    ] {
        assert_eq!(changed, PreviewOutcome::MatchesExpired);
    }
    assert_eq!(read(&phone, &search(""), mode, group), PreviewOutcome::Invalid(NeedleError::Empty));
}

#[test]
fn each_page_proves_the_whole_order_even_when_a_previous_group_changes() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let deadline = Instant::now() + SEARCH_TIMEOUT;
    let phone = "phone".into();
    let query = search("hub");
    let frame = 400;
    let read = |cursor| store.search_page(&phone, &query, cursor, deadline, frame).unwrap();
    let empty = read(None);
    assert!(matches!(empty, SearchOutcome::Found { groups, next: None, .. } if groups.is_empty()));
    another_workspace(&store, "a");
    let mut chat = idle_session(1);
    chat.session.id = "second".into();
    chat.session.workspace_id = "a".into();
    store.insert_session(&chat, None).unwrap();
    for id in ["s", "second"] {
        store.seed_events(&id.into(), &[(8, user_prompt("hub"))]).unwrap();
    }
    let first = read(None);
    let SearchOutcome::Found { ref groups, next: Some(next), .. } = first else { panic!() };
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].summary.workspace.as_str(), "a");
    assert!(rrpc::encode(rrpc::Reply::new(first)).unwrap().len() < frame);
    let SearchOutcome::Found { groups, next: None, .. } = read(Some(next)) else { panic!() };
    assert_eq!(groups[0].summary.workspace.as_str(), "w");
    store.seed_events(&chat.session.id, &[(8, user_prompt("hub"))]).unwrap();
    assert_eq!(read(Some(next)), SearchOutcome::CursorExpired);
    let too_long = search(&"a".repeat(1_001));
    assert_eq!(
        store.search_page(&phone, &too_long, None, deadline, frame).unwrap(),
        SearchOutcome::Invalid(NeedleError::TooLong)
    );
}
