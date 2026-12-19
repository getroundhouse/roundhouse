use std::time::Instant;

use protocol::client::log::{Exchange, TranscriptGroup, TranscriptScope};
use protocol::client::transcripts::{PreviewOutcome, SEARCH_TIMEOUT, Search, SearchOutcome, Spelling};
use protocol::event::EventBody;
use protocol::find::NeedleError;
use protocol::fixtures::events::user_prompt;
use protocol::model::{ArchiveFilter, Place, RevisionNumber, Seq};
use protocol::prompt::{Prompt, PromptFrom};

use crate::store::tests::{another_workspace, idle_session, store_with_session};
use crate::store::{Store, StoreError};

fn search(query: &str) -> Search {
    Search { query: query.to_owned(), scope: TranscriptScope::default() }
}

fn groups(store: &Store, search: &Search) -> (Spelling, Vec<TranscriptGroup>) {
    let found = store.search_groups(search, Instant::now() + SEARCH_TIMEOUT, 4096).unwrap();
    let SearchOutcome::Found { mode, groups } = found else { panic!("{found:?}") };
    (mode, groups)
}

fn preview(store: &Store, search: &Search, mode: Spelling, group: &TranscriptGroup, offset: u64) -> PreviewOutcome {
    let target = (&group.workspace, group.newest_ms);
    store.preview_match(search, mode, target, offset, Instant::now() + SEARCH_TIMEOUT).unwrap()
}

fn shown(outcome: PreviewOutcome) -> (Exchange, u64) {
    let PreviewOutcome::Found { exchange, count } = outcome else { panic!("{outcome:?}") };
    (exchange, count)
}

#[test]
fn a_preview_counts_the_matches_left_and_later_arrivals_leave_its_offsets_alone() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let chat = "s".into();
    let query = search("sidebar");
    let from = PromptFrom::ProposalResponse {
        by: Some("other".into()),
        proposal: "p".into(),
        revision: RevisionNumber::FIRST,
    };
    let response = EventBody::UserPrompt { client_msg_id: None, prompt: Prompt::new("sidebar choice"), from };
    let rows = [(7, user_prompt("sidebar oldest")), (8, user_prompt("sidebar first")), (8, response)];
    store.seed_events(&chat, &rows).unwrap();
    let (mode, found) = groups(&store, &query);
    assert_eq!(mode, Spelling::AllowTypos);
    let before = found[0].clone();
    assert_eq!((before.count, before.newest_ms), (3, 8));
    let at = |offset| preview(&store, &query, mode, &before, offset);
    let (first, count) = shown(at(0));
    assert_eq!((first.seq, first.place, count), (Seq::new(3), Place::new(3), 3));
    assert!(first.from_agent && !first.matched_reply);
    assert_eq!(first.prompt.as_deref(), Some("sidebar choice"));
    assert_eq!(shown(at(2)).0.seq, Seq::FIRST);
    assert_eq!(at(3), PreviewOutcome::OutOfRange { count: 3 });

    // A match that goes moves the ones after it up. The others stay where a preview can reach them.
    store.seed_events(&chat, &[(9, EventBody::PromptDropped { prompt: Seq::new(3) })]).unwrap();
    let (second, count) = shown(at(0));
    assert_eq!((second.seq, count), (Seq::new(2), 2));
    assert_eq!(shown(at(1)).0.seq, Seq::FIRST);
    assert_eq!(at(2), PreviewOutcome::OutOfRange { count: 2 });
    store.seed_events(&chat, &[(9, EventBody::PromptDropped { prompt: Seq::FIRST })]).unwrap();
    assert_eq!(shown(at(0)), (second.clone(), 1));

    // One recorded at the boundary's own time joins. Anything later is the next search's.
    store.seed_events(&chat, &[(8, user_prompt("sidebar replacement")), (10, user_prompt("sidebar later"))]).unwrap();
    let (joined, count) = shown(at(0));
    assert_eq!((joined.seq, count), (Seq::new(6), 2));
    assert_eq!(shown(at(1)), (second, 2));
    assert_eq!(groups(&store, &query).1[0].count, 3);

    store.seed_events(&chat, &[(11, EventBody::PromptDropped { prompt: Seq::new(2) })]).unwrap();
    store.seed_events(&chat, &[(11, EventBody::PromptDropped { prompt: Seq::new(6) })]).unwrap();
    assert_eq!(at(0), PreviewOutcome::OutOfRange { count: 0 });
    let gone = TranscriptGroup { workspace: "gone".into(), ..before };
    assert_eq!(preview(&store, &query, mode, &gone, 0), PreviewOutcome::OutOfRange { count: 0 });
}

#[test]
fn a_preview_keeps_the_searchs_words_filters_and_spelling() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let query = search("MCP hub");
    another_workspace(&store, "z");
    let mut chat = idle_session(1);
    chat.session.id = "second".into();
    chat.session.workspace_id = "z".into();
    store.insert_session(&chat, None).unwrap();
    for id in ["s", "second"] {
        let rows = [(2, user_prompt("MCP hub")), (4, user_prompt("hub on the MCP")), (4, user_prompt("MPC hub"))];
        store.seed_events(&id.into(), &rows).unwrap();
    }
    let (mode, found) = groups(&store, &query);
    assert_eq!((mode, found.len()), (Spelling::AllowTypos, 2));
    let group = &found[0];
    let read = |query: &Search, mode| preview(&store, query, mode, group, 0);
    let (hit, count) = shown(read(&query, mode));
    assert_eq!((hit.at_ms, group.newest_ms, count), (2, 4, 3));
    assert_eq!(shown(read(&query, Spelling::AsTyped)).1, 2);
    assert_eq!(shown(read(&search("hub on"), mode)).0.at_ms, 4);

    let mut project = query.clone();
    project.scope.project_id = Some("r".into());
    assert_eq!(shown(read(&project, mode)).1, 3);
    project.scope.project_id = Some("other".into());
    let mut archived = query.clone();
    archived.scope.archive = ArchiveFilter::Only;
    for outside in [project, archived] {
        assert_eq!(read(&outside, mode), PreviewOutcome::OutOfRange { count: 0 });
    }
    assert_eq!(read(&search(""), mode), PreviewOutcome::Invalid(NeedleError::Empty));
    let too_long = search(&"a".repeat(1_001));
    assert_eq!(read(&too_long, mode), PreviewOutcome::Invalid(NeedleError::TooLong));
    let deadline = Instant::now() + SEARCH_TIMEOUT;
    let listed = |search: &Search, frame| store.search_groups(search, deadline, frame);
    assert_eq!(listed(&too_long, 4096).unwrap(), SearchOutcome::Invalid(NeedleError::TooLong));
    let SearchOutcome::Found { groups: none, .. } = listed(&search("absent"), 64).unwrap() else { panic!() };
    assert!(none.is_empty());

    // Both workspaces arrive in a reply no larger than the hub allowed for, or the search fails.
    let room = 64 + 2 * 32 + "w".len() + "z".len();
    assert!(rrpc::encode(listed(&query, room).unwrap()).unwrap().len() <= room);
    assert!(matches!(listed(&query, room - 1), Err(StoreError::SearchLimit)));
}
