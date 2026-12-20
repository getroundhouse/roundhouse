use protocol::event::EventBody;
use protocol::fixtures::{self, events};
use protocol::model::{Seq, WorkspaceStatus};
use protocol::worker::reads::{MOST_HITS, MessageKind, SearchTranscript, Speaker};
use serde_json::json;

use super::fixtures::{find, query, reply};
use crate::store::tests::{idle_session, open_in, store_with_session};
use crate::store::{OneValue, Store, WorkspacePlacement, lock};

#[test]
fn trigrams_can_occur_apart_and_only_a_literal_match_in_the_original_message_counts() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let message = "MErGe twice, merge \"a\" %_İ ÉCOLE 🐙";
    store
        .seed_events(&"s".into(), &[(1, events::user_prompt(message)), (2, reply("A large summer energy bill"))])
        .unwrap();
    let exact = find(&store, &query("merge"));
    assert_eq!(exact.hits.len(), 1);
    assert_eq!(exact.hits[0].snippet, message);
    let candidates = lock(&store.reader)
        .query_row(
            "SELECT count(*) FROM transcript_grams WHERE transcript_grams MATCH 'mer AND erg AND rge'",
            [],
            OneValue::read::<i64>,
        )
        .unwrap();
    assert_eq!(candidates, 2);
    for text in ["merge", "\"a\"", "%_İ", "%_i\u{307}", "école 🐙", "Ge tWI"] {
        assert_eq!(find(&store, &query(text)), exact, "{text}");
    }
    for text in ["%_i", "m%rge", "mer OR erg", "🦀"] {
        assert!(find(&store, &query(text)).hits.is_empty());
    }
    for text in ["é", "_İ", "🐙"] {
        assert_eq!(find(&store, &query(text)), exact);
    }
    assert_eq!(find(&store, &SearchTranscript { chat: Some("s".into()), ..query("merge") }), exact);
}

#[test]
fn new_answers_are_immediately_searchable_and_dropped_prompts_are_hidden() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    store
        .seed_events(&"s".into(), &[(1, events::user_prompt("test dropped")), (2, events::user_prompt("test kept"))])
        .unwrap();
    store
        .seed_events(
            &"s".into(),
            &[
                (3, EventBody::PromptDropped { prompt: Seq::new(1) }),
                (4, events::text("a", "test progress")),
                (5, events::command("tool", "1", "test command", None)),
                (6, events::said("1", "test output")),
                (7, events::text("b", "test reply")),
                (8, reply("test reply")),
            ],
        )
        .unwrap();
    let ask = query("test");
    let page = find(&store, &ask);
    let rows: Vec<_> = page.hits.iter().map(|hit| (hit.snippet.as_str(), hit.context_before)).collect();
    assert_eq!(rows, [("test reply", Seq::new(9)), ("test kept", Seq::new(9))]);
    let range = SearchTranscript { since_ms: Some(2), until_ms: Some(8), ..ask.clone() };
    assert_eq!(find(&store, &range).hits, page.hits[1..]);
    assert!(find(&store, &SearchTranscript { since_ms: Some(3), ..range }).hits.is_empty());
    let replies = SearchTranscript { kind: Some(MessageKind::Reply), from: Some(Speaker::Agent), ..ask };
    assert_eq!(find(&store, &replies).hits, page.hits[..1]);
    assert!(find(&store, &SearchTranscript { from: Some(Speaker::Person), ..replies }).hits.is_empty());
}

#[test]
fn searches_include_archived_chats_across_the_hub_or_in_one_project() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    store.add_project(&"other".into(), &"repo-other".into(), "other", "/other", 0).unwrap();
    for (name, project) in [("closed", "r"), ("foreign", "other")] {
        let mut w = fixtures::workspace(name);
        w.project_id = project.into();
        w.status = WorkspaceStatus::Archived;
        w.archived_at_ms = Some(3);
        store.insert_workspace(&w, &WorkspacePlacement::local_checkout("/repo"), None).unwrap();
        let mut s = idle_session(1);
        s.session.id = name.into();
        s.session.workspace_id = w.id;
        s.session.closed_at_ms = Some(2);
        store.insert_session(&s, None).unwrap();
        store.seed_events(&s.session.id, &[(1, events::user_prompt("same words"))]).unwrap();
    }
    let ask = query("same");
    assert_eq!(find(&store, &ask).hits.len(), 2);
    let page = find(&store, &SearchTranscript { project_id: Some("r".into()), ..ask.clone() });
    assert_eq!(page.hits.len(), 1);
    assert_eq!(page.hits[0].position.chat.as_str(), "closed");
    assert!(find(&store, &SearchTranscript { chat: Some("s".into()), ..ask.clone() }).hits.is_empty());
    assert_eq!(find(&store, &SearchTranscript { workspace: Some("closed".into()), ..ask.clone() }), page);
    assert!(find(&store, &SearchTranscript { workspace: Some("w".into()), ..ask.clone() }).hits.is_empty());

    let project = store.get_project(&"other".into()).unwrap();
    let archived = store.set_archived(&project.id, project.rev, true).unwrap();
    let indexed = || {
        lock(&store.reader)
            .query_row(
                "SELECT count(*) FROM transcript_grams WHERE transcript_grams MATCH 'sam'",
                [],
                OneValue::read::<i64>,
            )
            .unwrap()
    };
    assert_eq!(find(&store, &ask).hits.len(), 2);
    assert_eq!(indexed(), 2);
    store.delete_project(&project.id, archived.rev).unwrap();
    assert_eq!(find(&store, &ask), page);
    assert_eq!(indexed(), 1);
}

#[test]
fn pages_do_not_repeat_or_skip_tied_events_across_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let rows = vec![(10, events::user_prompt("many")); 260];
    store.seed_events(&"s".into(), &rows).unwrap();
    let ask = query("many");
    let first = find(&store, &ask);
    assert_eq!(first.hits.len(), MOST_HITS);
    assert!(first.earlier);
    drop(store);
    let store = open_in(dir.path());
    assert_eq!(find(&store, &ask), first);
    let mut ask = ask;
    let mut page = first;
    let mut seen = Vec::new();
    loop {
        seen.extend(page.hits.iter().map(|h| h.position.seq.get()));
        if !page.earlier {
            break;
        }
        ask.before = Some(page.hits.last().unwrap().position.clone());
        page = find(&store, &ask);
    }
    assert_eq!(seen, (1..=260).rev().collect::<Vec<_>>());
}

#[test]
fn a_scan_seeks_both_message_kinds_and_an_index_read_looks_up_only_candidate_positions() {
    use crate::store::events::tests::plans::plan;
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let finder = lock(&store.finder);
    let conn = &finder.conn;
    let scan = plan(conn, &super::super::query::scan_sql());
    assert!(scan.iter().any(|s| s.contains("events_by_kind (session_id=? AND kind=?)")), "{scan:?}");
    let indexed = plan(conn, &super::super::query::candidates_sql());
    assert!(indexed.iter().any(|s| s.contains("transcript_grams VIRTUAL TABLE INDEX")), "{indexed:?}");
    assert!(indexed.iter().any(|s| s.starts_with("SEARCH e ") && s.contains("session_id=? AND seq=?")), "{indexed:?}");
}

#[test]
fn search_finds_text_after_a_nul_and_bounds_snippets_around_long_unicode_matches() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let text = format!("{}\0After NUL {}{}", "🟢".repeat(150), "👋".repeat(250), "🐙".repeat(150));
    store.seed_events(&"s".into(), &[(1, events::user_prompt(&text))]).unwrap();
    let ask = query("after nul");
    let page = find(&store, &ask);
    let [hit] = page.hits.as_slice() else { panic!("{page:?}") };
    assert!(hit.snippet.starts_with('…') && hit.snippet.ends_with('…'));
    assert!(hit.snippet.contains("After NUL"));
    assert_eq!(find(&store, &query("\0After")).hits[0].position, hit.position);
    let long = query(&"👋".repeat(200));
    assert_eq!(find(&store, &long).hits.len(), 1);
}

#[test]
fn migration_and_new_events_index_the_same_prompts_and_final_replies() {
    use protocol::model::FollowNews;
    use protocol::prompt::PromptFrom;

    use crate::store::older::store_from_before;
    use crate::store::schema::BEFORE_REPOSITORIES;

    let dir = tempfile::tempdir().unwrap();
    let mode = serde_json::to_string(&idle_session(1).session.mode).unwrap();
    let ended = json!(reply("MÉRGE earlier"));
    let mut compact = json!(reply("Mérge compact"));
    compact["only_compacted"] = json!(true);
    let mut follow = json!(events::user_prompt("Mérge follow"));
    follow["from"] =
        json!(PromptFrom::Follow { follow: "f".into(), news: FollowNews::TimedOut { pull_requests: vec![] } });
    let old = format!(
        r#"
        INSERT INTO sessions (id,workspace_id,agent,model,mode,effort,status,created_at_ms,updated_at_ms,last_seq)
            VALUES ('s','w','claude','sonnet','{mode}','high','idle',0,0,4);
        INSERT INTO events (session_id,seq,ts_ms,kind,place,body) VALUES
            ('s',1,1,'user_prompt',1,'{{"type":"user_prompt","text":"Mérge this","attachments":[]}}'),
            ('s',2,2,'turn_ended',2,'{ended}'),
            ('s',3,3,'turn_ended',3,'{compact}'),
            ('s',4,4,'user_prompt',4,'{follow}');
    "#
    );
    let store = store_from_before(dir.path(), BEFORE_REPOSITORIES, &old);
    store.append(&"s".into(), None, &reply("MÉRGE now"), None, None, None).unwrap();

    let page = find(&store, &query("mérge"));
    assert_eq!(find(&store, &SearchTranscript { chat: Some("s".into()), ..query("mérge") }), page);
    let hits: Vec<_> = page.hits.iter().map(|hit| hit.snippet.as_str()).collect();
    assert_eq!(hits, ["MÉRGE now", "MÉRGE earlier", "Mérge this"]);
    let count: i64 =
        lock(&store.reader).query_row("SELECT count(*) FROM transcript_messages", [], OneValue::read).unwrap();
    assert_eq!(count, 3);
}

#[test]
fn rolling_back_an_event_also_removes_its_index_entry() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let mut conn = lock(&store.writer);
    let tx = conn.transaction().unwrap();
    tx.execute(
        "INSERT INTO events (session_id,seq,ts_ms,kind,place,body) VALUES ('s',1,1,'user_prompt',1,?)",
        [serde_json::to_string(&events::user_prompt("apples")).unwrap()],
    )
    .unwrap();
    let hits = |conn: &rusqlite::Connection| {
        conn.query_row(
            "SELECT count(*) FROM transcript_grams WHERE transcript_grams MATCH 'app'",
            [],
            OneValue::read::<i64>,
        )
        .unwrap()
    };
    assert_eq!(hits(&tx), 1);
    tx.rollback().unwrap();
    assert_eq!(hits(&conn), 0);
    assert_eq!(conn.query_row("SELECT count(*) FROM transcript_messages", [], OneValue::read::<i64>).unwrap(), 0);
}

#[test]
fn a_restored_chat_can_reuse_a_position_for_new_text() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let append = |store: &Store, text: &str| {
        store.append(&"s".into(), None, &events::user_prompt(text), None, None, None).unwrap().event.seq
    };
    append(&store, "kept");
    let saved = crate::store::backup::back_up(&lock(&store.writer), 1, &dir.path().join("backups")).unwrap();
    let seq = append(&store, "apples");
    assert_eq!(find(&store, &query("apples")).hits.len(), 1);
    drop(store);

    std::fs::copy(saved, dir.path().join("hub.db")).unwrap();
    let store = open_in(dir.path());
    assert_eq!(append(&store, "pears"), seq);
    assert_eq!(find(&store, &query("kept")).hits.len(), 1);
    assert!(find(&store, &query("apples")).hits.is_empty());
    assert_eq!(find(&store, &query("pears")).hits[0].position.seq, seq);
}
