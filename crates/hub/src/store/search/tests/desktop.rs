use protocol::client::log::TranscriptScope;
use protocol::client::transcripts::{Search, Spelling};
use protocol::event::EventBody;
use protocol::fixtures::{self, events};
use protocol::model::{ArchiveFilter, Seq, WorkspaceStatus};
use protocol::worker::reads::MOST_HITS;

use super::fixtures::{find, groups, preview, query, reply, search, shown};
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
    let mut answer = events::text("a", "in the sidebar");
    let EventBody::Assistant { blocks, .. } = &mut answer else { unreachable!() };
    let output =
        fixtures::command_output(&"x".repeat(70000), Some(0), protocol::capability::calls::output::Ended::Exited);
    blocks.push(fixtures::typed_result("tool", output, false));
    store
        .seed_events(
            &chat.session.id,
            &[
                (1, events::user_prompt("where?")),
                (2, events::taken(Seq::new(1))),
                (3, events::within("child", events::text("hidden", "in the sidebar"))),
                (4, answer),
                (5, reply("in the sidebar")),
            ],
        )
        .unwrap();
    store.seed_events(&"s".into(), &vec![(8, events::user_prompt("sidebar sidebar")); 33]).unwrap();
    store.seed_events(&"s".into(), &[(9, EventBody::PromptDropped { prompt: Seq::new(1) })]).unwrap();
    for text in ["si", "Sidebar"] {
        let needle = search(text);
        assert_eq!(find(&store, &query(text)).hits.len(), MOST_HITS);
        let (mode, groups) = groups(&store, &needle);
        assert_eq!(groups.len(), 2);
        assert_eq!((groups[0].workspace.as_str(), groups[0].count, groups[1].count), ("w", 32, 1));
        let (exchange, _) = shown(preview(&store, &needle, mode, &groups[1], 0));
        assert_eq!(exchange.chat, chat.session.id);
        assert_eq!((exchange.seq, exchange.place), (Seq::new(4), Place::new(3)));
        assert_eq!(exchange.prompt.as_deref(), Some("where?"));
        assert_eq!(exchange.reply.as_deref(), Some("in the sidebar"));
        assert_eq!(shown(preview(&store, &needle, mode, &groups[0], 31)).0.place, Place::new(2));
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
        let needle = search(text);
        let (mode, found) = groups(&store, &needle);
        shown(preview(&store, &needle, mode, &found[0], 0)).0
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

    let words = search("mcp hub");
    let (mode, found) = groups(&store, &words);
    assert_eq!(found.len(), 2);
    assert_eq!((found[0].workspace.as_str(), found[0].count, found[0].newest_ms), ("w", 4, 5));
    let preview = |offset| shown(preview(&store, &words, mode, &found[0], offset)).0;
    assert_eq!(preview(0).seq, Seq::new(1));
    assert_eq!(preview(1).seq, Seq::new(2));
    let excerpt = preview(2).prompt.unwrap();
    assert!(excerpt.starts_with("Hub") && excerpt.ends_with("MCP") && excerpt.chars().count() < 500);
    assert_eq!(preview(3).seq, Seq::new(5));
    let (_, exact) = groups(&store, &search(r#""mcp hub""#));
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
    let needle = search("SQLite postgres");
    let (mode, found) = groups(&store, &needle);
    let (hit, _) = shown(preview(&store, &needle, mode, &found[0], 0));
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
    let filtered = |project_id, archive| {
        groups(&store, &Search { query: "MCP hub".into(), scope: TranscriptScope { project_id, archive } })
    };
    let all = filtered(None, ArchiveFilter::Show);
    assert_eq!(all.0, Spelling::AsTyped);
    let rows = all.1.iter().map(|g| (g.workspace.as_str(), g.count)).collect::<Vec<_>>();
    assert_eq!(rows, [("elsewhere", 1), ("w", 1), ("old", 1)]);
    let project = filtered(Some("r".into()), ArchiveFilter::Show);
    assert_eq!(project.0, Spelling::AllowTypos);
    assert_eq!(project.1.len(), 2);
    assert_eq!(project.1[0].count, 2);
    let active = filtered(None, ArchiveFilter::Hide);
    assert_eq!(active.0, Spelling::AllowTypos);
    assert_eq!(active.1.len(), 2);
    assert_eq!(active.1[1].count, 2);
    let archived = filtered(None, ArchiveFilter::Only);
    assert_eq!(archived.1.len(), 1);
    assert_eq!(archived.1[0].workspace.as_str(), "old");
    assert_eq!(groups(&store, &search(r#""MCP hub""#)).0, Spelling::AsTyped);
}
