use protocol::client::log::{TranscriptPreview, TranscriptScope};
use protocol::event::EventBody;
use protocol::find::transcript::{TranscriptMode, TranscriptQuery};
use protocol::fixtures::{self, events};
use protocol::model::{ArchiveFilter, Seq, WorkspaceStatus};
use protocol::worker::reads::MOST_HITS;

use super::fixtures::{find, query, reply};
use crate::store::WorkspacePlacement;
use crate::store::tests::{idle_session, store_with_session};

#[test]
fn desktop_counts_past_the_agents_page_and_jumps_to_the_rendered_reply() {
    use protocol::model::Place;
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    store.add_project(&"other".into(), &"other".into(), "other", "/other", 0).unwrap();
    let mut w = fixtures::workspace("old");
    w.project_id = "other".into();
    w.status = WorkspaceStatus::Archived;
    w.archived_at_ms = Some(4);
    store.insert_workspace(&w, &WorkspacePlacement::local_checkout("/other"), None).unwrap();
    let mut chat = idle_session(1);
    chat.session.id = "closed".into();
    chat.session.workspace_id = w.id.clone();
    chat.session.closed_at_ms = Some(4);
    store.insert_session(&chat, None).unwrap();
    store
        .seed_events(
            &chat.session.id,
            &[
                (1, events::user_prompt("where?")),
                (2, events::taken(Seq::new(1))),
                (3, events::within("child", events::text("hidden", "in the sidebar"))),
                (4, events::text("a", "in the sidebar")),
                (5, reply("in the sidebar")),
            ],
        )
        .unwrap();
    store.seed_events(&"s".into(), &vec![(8, events::user_prompt("sidebar sidebar")); 33]).unwrap();
    store.seed_events(&"s".into(), &[(9, EventBody::PromptDropped { prompt: Seq::new(1) })]).unwrap();
    for text in ["si", "Sidebar"] {
        let needle = TranscriptQuery::new(text).unwrap();
        assert_eq!(find(&store, &query(text)).hits.len(), MOST_HITS);
        let groups = store.transcript_groups(&needle, &TranscriptScope::default()).unwrap().groups;
        assert_eq!(groups.len(), 2);
        assert_eq!((groups[0].workspace.as_str(), groups[0].count, groups[1].count), ("w", 32, 1));
        let ask = TranscriptPreview {
            mode: TranscriptMode::AllowTypos,
            workspace: w.id.clone(),
            query: text.into(),
            newest_ms: 5,
            offset: 0,
        };
        let exchange = store.transcript_preview(&ask, &needle).unwrap().exchange.unwrap();
        assert_eq!(exchange.chat, chat.session.id);
        assert_eq!((exchange.seq, exchange.place), (Seq::new(4), Place::new(3)));
        assert_eq!(exchange.prompt.as_deref(), Some("where?"));
        assert_eq!(exchange.reply.as_deref(), Some("in the sidebar"));
        let older = TranscriptPreview { workspace: "w".into(), newest_ms: 8, offset: 31, ..ask };
        assert_eq!(store.transcript_preview(&older, &needle).unwrap().exchange.unwrap().place, Place::new(2));
    }
}

#[test]
fn the_preview_pairs_a_queued_prompt_with_the_turn_that_took_it() {
    use protocol::model::Place;
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    store
        .seed_events(
            &"s".into(),
            &[
                (1, events::user_prompt("first")),
                (2, events::taken(Seq::new(1))),
                (3, events::user_prompt("queued")),
                (4, reply("first response")),
                (5, events::taken(Seq::new(3))),
                (6, events::user_prompt("waiting")),
                (7, reply("second response")),
            ],
        )
        .unwrap();
    let preview = |text: &str| {
        let ask = TranscriptPreview {
            mode: TranscriptMode::AllowTypos,
            workspace: "w".into(),
            query: text.into(),
            newest_ms: 7,
            offset: 0,
        };
        store.transcript_preview(&ask, &TranscriptQuery::new(text).unwrap()).unwrap().exchange.unwrap()
    };
    assert_eq!(preview("first response").prompt.as_deref(), Some("first"));
    assert!(preview("waiting").reply.is_none());
    let queued = preview("queued");
    assert_eq!((queued.seq, queued.place), (Seq::new(3), Place::new(3)));
    assert_eq!(queued.reply.as_deref(), Some("second response"));
    assert_eq!(preview("second response").prompt.as_deref(), Some("queued"));
}

#[test]
fn desktop_ranks_messages_and_workspaces_by_the_best_match_but_keeps_the_newest_age() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let distant = format!("Hub {} MCP", "🌲".repeat(900));
    store
        .seed_events(
            &"s".into(),
            &[
                (1, events::user_prompt("MCP hub")),
                (2, events::text("a", "hub and MCP")),
                (3, reply("hub and MCP")),
                (4, events::user_prompt(&distant)),
                (5, events::user_prompt("MPC hub")),
                (6, events::user_prompt("MCP")),
                (7, reply("hub")),
            ],
        )
        .unwrap();
    crate::store::tests::another_workspace(&store, "another");
    let mut session = idle_session(1);
    session.session.id = "second".into();
    session.session.workspace_id = "another".into();
    store.insert_session(&session, None).unwrap();
    store.seed_events(&session.session.id, &[(8, events::user_prompt("the Hub runs MCP"))]).unwrap();

    let words = TranscriptQuery::new("mcp hub").unwrap();
    let groups = store.transcript_groups(&words, &TranscriptScope::default()).unwrap().groups;
    assert_eq!(groups.len(), 2);
    assert_eq!((groups[0].workspace.as_str(), groups[0].count, groups[0].newest_ms), ("w", 4, 5));
    let preview = |offset| {
        let ask = TranscriptPreview {
            mode: TranscriptMode::AllowTypos,
            workspace: "w".into(),
            query: "mcp hub".into(),
            newest_ms: 5,
            offset,
        };
        store.transcript_preview(&ask, &words).unwrap().exchange.unwrap()
    };
    assert_eq!(preview(0).seq, Seq::new(1));
    assert_eq!(preview(1).seq, Seq::new(2));
    let excerpt = preview(2).prompt.unwrap();
    assert!(excerpt.starts_with("Hub") && excerpt.ends_with("MCP") && excerpt.chars().count() < 500);
    assert_eq!(preview(3).seq, Seq::new(5));
    let phrase = TranscriptQuery::new(r#""mcp hub""#).unwrap();
    let exact = store.transcript_groups(&phrase, &TranscriptScope::default()).unwrap().groups;
    assert_eq!(exact.len(), 1);
    assert_eq!(exact[0].count, 1);
    assert_eq!(find(&store, &query("mcp hub")).hits.len(), 1);
}

#[test]
fn a_split_final_reply_takes_precedence_over_a_progress_update_with_both_words() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    store
        .seed_events(
            &"s".into(),
            &[
                (1, events::user_prompt("Compare the databases")),
                (2, events::text("progress", "Checking SQLite and Postgres")),
                (3, events::text("left", "Postgres and ")),
                (4, events::text("right", "SQLite")),
                (5, reply("Postgres and SQLite")),
            ],
        )
        .unwrap();
    let ask = TranscriptPreview {
        mode: TranscriptMode::AllowTypos,
        workspace: "w".into(),
        query: "SQLite postgres".into(),
        newest_ms: 5,
        offset: 0,
    };
    let query = ask.mode.parse(&ask.query).unwrap();
    let hit = store.transcript_preview(&ask, &query).unwrap().exchange.unwrap();
    assert_eq!(hit.seq, Seq::new(4));
}

#[test]
fn only_visible_workspaces_count_toward_the_three_that_skip_corrections() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    store.add_project(&"other".into(), &"repo-other".into(), "other", "/other", 0).unwrap();
    store
        .seed_events(
            &"s".into(),
            &[
                (1, events::user_prompt("hub on the MCP server")),
                (2, events::user_prompt("MPC hub")),
                (3, events::user_prompt("MCP on GitHub")),
                (4, events::user_prompt("MCP hubs")),
            ],
        )
        .unwrap();
    for (name, project, archived) in [("old", "r", true), ("elsewhere", "other", false)] {
        let mut w = fixtures::workspace(name);
        w.project_id = project.into();
        if archived {
            w.status = WorkspaceStatus::Archived;
            w.archived_at_ms = Some(10);
        }
        store.insert_workspace(&w, &WorkspacePlacement::local_checkout("/repo"), None).unwrap();
        let mut chat = idle_session(1);
        chat.session.id = name.into();
        chat.session.workspace_id = w.id;
        store.insert_session(&chat, None).unwrap();
        store.seed_events(&chat.session.id, &[(8, events::user_prompt("MCP hub"))]).unwrap();
    }
    let words = TranscriptQuery::new("MCP hub").unwrap();
    let search =
        |project_id, archive| store.transcript_groups(&words, &TranscriptScope { project_id, archive }).unwrap();
    let all = search(None, ArchiveFilter::Show);
    assert_eq!(all.mode, TranscriptMode::AsTyped);
    let rows = all.groups.iter().map(|g| (g.workspace.as_str(), g.count)).collect::<Vec<_>>();
    assert_eq!(rows, [("elsewhere", 1), ("w", 1), ("old", 1)]);
    let project = search(Some("r".into()), ArchiveFilter::Show);
    assert_eq!(project.mode, TranscriptMode::AllowTypos);
    assert_eq!(project.groups.len(), 2);
    assert_eq!(project.groups[0].count, 2);
    let active = search(None, ArchiveFilter::Hide);
    assert_eq!(active.mode, TranscriptMode::AllowTypos);
    assert_eq!(active.groups.len(), 2);
    assert_eq!(active.groups[1].count, 2);
    let archived = search(None, ArchiveFilter::Only);
    assert_eq!(archived.groups.len(), 1);
    assert_eq!(archived.groups[0].workspace.as_str(), "old");
    let phrase = TranscriptQuery::new(r#""MCP hub""#).unwrap();
    assert_eq!(store.transcript_groups(&phrase, &TranscriptScope::default()).unwrap().mode, TranscriptMode::AsTyped);
}
