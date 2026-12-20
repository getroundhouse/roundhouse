//! What transcript search has read never changes an answer.

use std::path::Path;
use std::time::Instant;

use proptest::prelude::*;
use proptest::test_runner::{Config, RngSeed};
use protocol::client::log::{TranscriptGroup, TranscriptScope};
use protocol::client::transcripts::{PreviewOutcome, SEARCH_TIMEOUT, Search, SearchOutcome, Spelling};
use protocol::event::EventBody;
use protocol::fixtures::events::user_prompt;
use protocol::model::{ArchiveFilter, Seq, SessionId};
use protocol::worker::reads::{MessageKind, Speaker};

use super::fixtures::reply;
use crate::store::search::corpus::{Corpus, Kept};
use crate::store::search::loading::{BATCH, Loaded};
use crate::store::search::messages::Message;
use crate::store::tests::{another_workspace, idle_session, store_with_session};
use crate::store::{Ended, Move, Store, lock};

const CHATS: [(&str, &str); 3] = [("s", "w"), ("t", "w"), ("u", "x")];

/// Two workspaces, `w` with the chats `s` and `t` and `x` with `u`, read by a corpus with room for `most_text`.
fn store_holding(dir: &Path, most_text: u32) -> Store {
    let store = store_with_session(dir);
    another_workspace(&store, "x");
    for (chat, workspace) in &CHATS[1..] {
        let mut session = idle_session(1);
        session.session.id = (*chat).into();
        session.session.workspace_id = (*workspace).into();
        session.agent_session_id = Some((*chat).into());
        store.insert_session(&session, None).unwrap();
    }
    lock(&store.finder).corpus = Corpus::holding(most_text);
    store
}

#[derive(Clone, Debug)]
enum Step {
    Say { chat: usize, at_ms: i64, reply: bool, text: String },
    Drop { chat: usize, prompt: u64 },
    Move { archive: bool },
    Warm,
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        6 => (0..CHATS.len(), 0..4i64, any::<bool>(), "[ab é]{1,6}")
            .prop_map(|(chat, at_ms, reply, text)| Step::Say { chat, at_ms, reply, text }),
        2 => (0..CHATS.len(), 1..6u64).prop_map(|(chat, prompt)| Step::Drop { chat, prompt }),
        1 => any::<bool>().prop_map(|archive| Step::Move { archive }),
        1 => Just(Step::Warm),
    ]
}

fn take(store: &Store, step: &Step) {
    match step {
        Step::Say { chat, at_ms, reply: from_agent, text } => {
            let said = if *from_agent { reply(text) } else { user_prompt(text) };
            store.seed_events(&CHATS[*chat].0.into(), &[(*at_ms, said)]).unwrap();
        }
        Step::Drop { chat, prompt } => {
            let dropped = EventBody::PromptDropped { prompt: Seq::new(*prompt) };
            store.seed_events(&CHATS[*chat].0.into(), &[(9, dropped)]).unwrap();
        }
        Step::Move { archive } => {
            let moving = if *archive { Move::Archive } else { Move::Restore };
            store.end_move(&"x".into(), moving, Ended::Done).unwrap();
        }
        Step::Warm => store.warm_search(&|| true).unwrap(),
    }
}

type Asked = (Search, Spelling, TranscriptGroup);

/// Every answer a palette could be given now: each list, each of its previews and one past the end, and the previews
/// of the lists it was given `earlier`.
fn answers(store: &Store, earlier: &[Asked]) -> (Vec<Asked>, Vec<PreviewOutcome>) {
    let deadline = Instant::now() + SEARCH_TIMEOUT;
    let mut listed = Vec::new();
    for query in ["a", "ab", "ba b", "aab", "é a"] {
        for archive in [ArchiveFilter::Hide, ArchiveFilter::Show, ArchiveFilter::Only] {
            let search = Search { query: query.into(), scope: TranscriptScope { archive, project_id: None } };
            let found = store.search_groups(&search, deadline, 4096).unwrap();
            let SearchOutcome::Found { mode, groups } = found else { panic!("{found:?}") };
            listed.extend(groups.into_iter().map(|group| (search.clone(), mode, group)));
        }
    }
    let mut previews = Vec::new();
    for (search, mode, group) in listed.iter().chain(earlier) {
        for offset in 0..=group.count {
            let target = (&group.workspace, group.newest_ms);
            previews.push(store.preview_match(search, *mode, target, offset, deadline).unwrap());
        }
    }
    (listed, previews)
}

proptest! {
    #![proptest_config(Config { rng_seed: RngSeed::Fixed(1), failure_persistence: None, cases: 24, ..Config::default() })]

    #[test]
    fn a_search_answers_the_same_whatever_has_been_read(steps in proptest::collection::vec(step(), 1..10)) {
        // One that keeps all it reads, one that reads the log every time, and one with room for a message or two.
        let dirs = [u32::MAX, 0, 8].map(|most_text| (tempfile::tempdir().unwrap(), most_text));
        let stores = dirs.each_ref().map(|(dir, most_text)| store_holding(dir.path(), *most_text));
        let mut earlier = Vec::new();
        for step in &steps {
            for store in &stores {
                take(store, step);
            }
            let [kept, unkept, tight] = stores.each_ref().map(|store| answers(store, &earlier));
            prop_assert_eq!(&kept, &unkept);
            prop_assert_eq!(&kept, &tight);
            earlier = kept.0;
        }
    }
}

fn count(store: &Store, query: &str) -> Vec<(String, u64)> {
    let search = Search { query: query.into(), scope: TranscriptScope::default() };
    let found = store.search_groups(&search, Instant::now() + SEARCH_TIMEOUT, 4096).unwrap();
    let SearchOutcome::Found { groups, .. } = found else { panic!("{found:?}") };
    groups.into_iter().map(|group| (group.workspace.to_string(), group.count)).collect()
}

#[test]
fn a_search_reads_only_what_it_s_missing_and_a_new_message_waits_for_the_next() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_holding(dir.path(), u32::MAX);
    let (in_w, in_x) = (BATCH + 40, 2 * BATCH + 3);
    store.seed_events(&"s".into(), &vec![(1, user_prompt("the sidebar")); in_w]).unwrap();
    store.seed_events(&"u".into(), &vec![(1, user_prompt("the sidebar")); in_x]).unwrap();
    assert_eq!(store.search_unread(), in_w + in_x);

    // A preview reads its own workspace.
    let search = Search { query: "sidebar".into(), scope: TranscriptScope::default() };
    let later = Instant::now() + SEARCH_TIMEOUT;
    let shown = store.preview_match(&search, Spelling::AsTyped, (&"w".into(), 1), 0, later).unwrap();
    assert!(matches!(shown, PreviewOutcome::Found { count, .. } if count == in_w as u64));
    assert_eq!(store.search_unread(), in_x);

    let all = [("w".to_owned(), in_w as u64), ("x".to_owned(), in_x as u64)];
    assert_eq!(count(&store, "sidebar"), all);
    assert_eq!(store.search_unread(), 0);

    // Recording a message tells the corpus nothing.
    store.seed_events(&"s".into(), &[(2, user_prompt("another sidebar"))]).unwrap();
    assert_eq!(store.search_unread(), 1);
    assert_eq!(count(&store, "sidebar")[0].1, in_w as u64 + 1);
    assert_eq!(store.search_unread(), 0);
}

#[test]
fn a_prompt_dropped_or_a_workspace_archived_after_it_s_read_stops_showing() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_holding(dir.path(), u32::MAX);
    store.seed_events(&"s".into(), &[(1, user_prompt("sidebar one")), (2, user_prompt("sidebar two"))]).unwrap();
    store.seed_events(&"u".into(), &[(3, user_prompt("sidebar three"))]).unwrap();
    store.warm_search(&|| true).unwrap();
    assert_eq!(count(&store, "sidebar"), [("x".to_owned(), 1), ("w".to_owned(), 2)]);

    // Neither is a message, so the corpus has nothing new to read.
    store.seed_events(&"s".into(), &[(4, EventBody::PromptDropped { prompt: Seq::FIRST })]).unwrap();
    store.end_move(&"x".into(), Move::Archive, Ended::Done).unwrap();
    assert_eq!(store.search_unread(), 0);
    assert_eq!(count(&store, "sidebar"), [("w".to_owned(), 1), ("x".to_owned(), 1)]);
    let active = TranscriptScope { archive: ArchiveFilter::Hide, project_id: None };
    let search = Search { query: "sidebar".into(), scope: active };
    let found = store.search_groups(&search, Instant::now() + SEARCH_TIMEOUT, 4096).unwrap();
    assert!(matches!(found, SearchOutcome::Found { groups, .. } if groups.len() == 1));
    assert_eq!(store.search_unread(), 0);
}

#[test]
fn a_row_that_isn_t_a_message_is_read_once_and_one_with_no_room_every_time() {
    let chat: SessionId = "s".into();
    let said = |id: i64, text: &str| {
        let message = Message {
            seq: Seq::new(id.unsigned_abs()),
            at_ms: id,
            question: None,
            kind: MessageKind::Prompt,
            from: Speaker::Person,
            text: text.to_owned(),
        };
        Loaded { id, chat: chat.clone(), message: Some(message) }
    };
    let mut corpus = Corpus::holding(5);
    assert!(corpus.keep(&Loaded { id: 1, chat: chat.clone(), message: None }).is_none());
    assert!(corpus.knows(1) && matches!(corpus.get(1), Kept::NotAMessage));

    let fits = said(2, "héé");
    assert_eq!(corpus.keep(&fits).map(|entry| (entry.text, entry.chat_slot)), Some(("héé", 0)));
    let Kept::Message(kept) = corpus.get(2) else { panic!("the message wasn't kept") };
    assert_eq!((kept.text, kept.seq, kept.at_ms, kept.chat), ("héé", Seq::new(2), 2, &chat));
    // Read again, as when a pass and a search read the same row, it's kept once.
    assert_eq!(corpus.keep(&fits).map(|entry| entry.chat_slot), Some(0));

    let too_long = said(3, "a");
    assert_eq!(corpus.keep(&too_long).map(|entry| (entry.text, entry.chat_slot)), Some(("a", 0)));
    assert!(!corpus.knows(3) && matches!(corpus.get(3), Kept::Unread));
}
