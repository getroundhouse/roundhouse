use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::Instant;

use protocol::capability::calls::output::Ended;
use protocol::client::proposals::PageLimit;
use protocol::client::reader::{Document, Matches};
use protocol::event::{ContentBlock, EventBody};
use protocol::fixtures::command_output;
use protocol::fixtures::events::{command, taken, text, typed_result, user_prompt};
use protocol::model::Seq;

use super::search::Search;
use crate::store::tests::store_with_session;
use crate::store::{ReaderError, Scan, Store};

fn document() -> Document {
    Document { chat: "s".into(), child: None }
}

const ONE: PageLimit = PageLimit { items: NonZeroU32::MIN, bytes: NonZeroU32::new(8192).unwrap() };

fn deadline() -> Arc<Instant> {
    Arc::new(Instant::now() + waiting::LIMIT)
}

fn find(store: &Store, query: &str) -> Matches {
    let until = deadline();
    store.find_transcript(&document(), query, &Scan::new(&until), 8192).unwrap()
}

#[test]
fn after_a_restart_only_the_latest_report_reaches_the_window_and_find() {
    use protocol::capability::calls::call::Runs;
    use protocol::client::reader::{Field, Part, PartRead, Partial, Span};
    use protocol::client::window::Window;
    use protocol::fixtures::events::{subagent, subagent_ended, subagent_started};

    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let doc = document();
    let start = subagent_started("launch", "review", "check", "read");
    let previous = subagent_ended("launch", &format!("obsolete {}", "x".repeat(2 << 20)), 1);
    let latest = format!("{} current", "猫".repeat(6000));
    let events = [
        (1, subagent("m", "launch", "review", "check", "read", Runs::Background)),
        (2, start.clone()),
        (3, previous.clone()),
        (4, start),
        (5, subagent_ended("launch", &latest, 2)),
    ];
    store.seed_events(&doc.chat, &events).unwrap();

    let page = store.subscription_batch(&doc, Window::LATEST, Seq::default(), None).unwrap();
    let mut item = page.items.into_iter().next().unwrap();
    assert_eq!(item.invocations[0].report, None);
    let preview = item.text(Field::Report).unwrap();
    assert!(!preview.is_empty() && latest.starts_with(preview) && !preview.contains("current"));
    let part = Part { document: doc.clone(), item: item.order.id, field: Field::Report, version: Seq::new(5) };
    let range = Span { start: 0, end: latest.len() as u64 };
    assert_eq!(item.partials, [Partial { field: part.field, version: part.version, bytes: range.end }]);
    let PartRead::Slice { text, .. } = store.read_part(&part, range, NonZeroU32::MAX).unwrap() else { panic!() };
    assert!(item.restore(Field::Report, text));
    assert_eq!(item.text(Field::Report), Some(latest.as_str()));
    let old = Part { version: Seq::new(3), ..part };
    assert_eq!(store.read_part(&old, range, NonZeroU32::MAX).unwrap(), PartRead::Changed);
    assert_eq!(store.read_events(&doc.chat, old.version, 1, u64::MAX, false).unwrap()[0].body, previous);
    assert!(matches!(find(&store, "obsolete"), Matches::Found { hits, .. } if hits.is_empty()));
    let Matches::Found { hits, .. } = find(&store, "current") else { panic!() };
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].order, item.order);
    assert_eq!(hits[0].count, 1);
}

#[test]
fn a_chunk_boundary_match_belongs_to_the_command_and_names_the_result() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let doc = document();
    let prefix = "x".repeat((512 << 10) - 2);
    let output = command_output(&format!("{prefix}héllo"), Some(0), Ended::Exited);
    let call = command("m", "c", "run", None);
    let result = typed_result("c", output, false);
    for body in [call, result] {
        store.append(&doc.chat, None, &body, None, None, None).unwrap();
    }
    let page = find(&store, "HÉLLO");
    assert!(rrpc::encode(&page).unwrap().len() < 8192);
    let Matches::Found { hits, .. } = page else { panic!("{page:?}") };
    let mut matches = Vec::new();
    for hit in hits {
        assert_eq!(hit.order.id.seq, Seq::new(1));
        assert_eq!(hit.count, 1);
        let passage = hit.output.unwrap();
        assert_eq!(passage.version, Seq::new(2));
        let range = passage.range;
        assert!(range.end - range.start <= super::output::BYTES);
        matches.push(range);
    }
    let start = prefix.len() as u64;
    assert_eq!(matches.len(), 1);
    assert!(matches[0].start <= start && matches[0].end == start + 6);
}

#[test]
fn pages_keep_members_in_order_before_the_prompt_that_moved_during_appends() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let doc = document();
    let mut message = text("m", "**needle** here");
    let EventBody::Assistant { blocks, .. } = &mut message else { unreachable!() };
    blocks.push(ContentBlock::text("needle here"));
    for body in [user_prompt("needle here"), message, taken(Seq::new(1))] {
        store.append(&doc.chat, None, &body, None, None, None).unwrap();
    }
    let Matches::Found { through, hits } = find(&store, "needle here") else { panic!() };
    assert_eq!(through, Seq::new(3));
    let items: Vec<_> = hits.iter().map(|h| (h.order.id.seq.get(), h.order.id.member, h.count)).collect();
    assert_eq!(items, [(2, 0, 1), (2, 1, 1), (1, 0, 1)]);
    let until = deadline();
    assert!(matches!(store.find_transcript(&doc, "needle", &Scan::new(&until), 1), Err(ReaderError::Limit)));
    assert!(matches!(find(&store, ""), Matches::Invalid(_)));
}

#[test]
fn a_late_result_and_a_moved_prompt_wait_for_the_next_search_even_on_pages_still_to_read() {
    use protocol::fixtures::events::{printed, within};

    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let doc = document();
    let append = |body| store.append(&doc.chat, None, &body, None, None, None).unwrap();
    append(command("m", "c", "needle", None));
    append(user_prompt("needle"));
    append(EventBody::PromptDropped { prompt: Seq::new(2) });
    append(command("n", "d", "needle", None));
    append(text("later", "needle"));

    let until = deadline();
    let scan = Scan::new(&until);
    store
        .scan_transcript(&doc, &scan, |view| {
            let mut search = Search::new(protocol::find::Needle::new("needle").unwrap(), &scan, 8192)?;
            let first = view.page(None, ONE)?;
            search.count(view, &first)?;
            append(printed("c", "needle"));
            append(printed("d", "needle"));
            append(taken(Seq::new(2)));
            append(within("child", printed("other", "needle")));
            let mut after = first.visible[0];
            loop {
                let page = view.page(Some(after), ONE)?;
                assert_eq!(page.through, Seq::new(5));
                search.count(view, &page)?;
                if page.complete {
                    break;
                }
                after = page.visible[0];
            }
            let items: Vec<_> = search.hits.iter().map(|h| (h.order.id.seq.get(), h.count)).collect();
            assert_eq!(items, [(1, 1), (2, 1), (4, 1), (5, 1)]);
            Ok(())
        })
        .unwrap();

    let Matches::Found { through, hits } = find(&store, "needle") else { panic!() };
    assert_eq!(through, Seq::new(9));
    let items: Vec<_> = hits.iter().map(|h| (h.order.id.seq.get(), h.count)).collect();
    assert_eq!(items, [(1, 2), (4, 2), (5, 1), (2, 1)]);
}

#[test]
fn cancelling_a_search_stops_the_current_batch_and_releases_the_finder() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let doc = document();
    store.seed_events(&doc.chat, &[(1, text("m", "needle")), (2, text("n", "needle"))]).unwrap();
    let until = deadline();
    let scan = Scan::new(&until);
    let result = store.scan_transcript(&doc, &scan, |view| {
        let mut search = Search::new(protocol::find::Needle::new("needle").unwrap(), &scan, 8192)?;
        let first = view.page(None, ONE)?;
        search.count(view, &first)?;
        let second = view.page(Some(first.visible[0]), ONE)?;
        drop(until);
        search.count(view, &second)
    });
    assert!(matches!(result, Err(ReaderError::Incomplete)));
    assert!(matches!(find(&store, "needle"), Matches::Found { hits, .. } if hits.len() == 2));
}

#[test]
fn a_proposal_answer_matches_the_latest_title_and_names_that_revision() {
    use protocol::model::{PromptFrom, RevisionNumber};

    use crate::store::NewRevision;

    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let doc = document();
    let proposal = protocol::fixtures::proposal("p");
    store.insert_proposal(&proposal, &"insert".into()).unwrap();
    let mut body = user_prompt("yes");
    let EventBody::UserPrompt { from, .. } = &mut body else { unreachable!() };
    *from = PromptFrom::ProposalResponse { proposal: proposal.id.clone(), revision: RevisionNumber::FIRST, by: None };
    for body in [body, taken(Seq::FIRST)] {
        store.append(&doc.chat, None, &body, None, None, None).unwrap();
    }
    let title = |query| {
        let Matches::Found { hits, .. } = find(&store, query) else { panic!() };
        hits.first().and_then(|hit| hit.title)
    };
    assert_eq!(title("Search"), Some(RevisionNumber::FIRST));
    let mut proposed = proposal.current.proposed;
    proposed.title = "Layout".into();
    let revision = NewRevision { changed: "new name".into(), call: None, proposed, made_at_ms: 0, images: vec![] };
    let until = deadline();
    let scan = Scan::new(&until);
    store
        .scan_transcript(&doc, &scan, |view| {
            let page = view.page(None, ONE)?;
            store.revise_proposal(&proposal.id, &revision, &"revise".into()).unwrap();
            let mut search = Search::new(protocol::find::Needle::new("Search").unwrap(), &scan, 8192)?;
            search.count(view, &page)?;
            assert_eq!(search.hits[0].title, Some(RevisionNumber::FIRST));
            Ok(())
        })
        .unwrap();
    assert_eq!(title("Search"), None);
    assert_eq!(title("Layout"), Some(RevisionNumber(2)));
}

#[test]
fn a_dense_output_costs_one_count_per_passage_even_when_the_command_also_matches() {
    use protocol::find::Needle;

    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let doc = document();
    let text = "a".repeat(200_001);
    let output = command_output(&text, Some(0), Ended::Exited);
    for body in [command("m", "c", "echo aaa", None), typed_result("c", output, false)] {
        store.append(&doc.chat, None, &body, None, None, None).unwrap();
    }
    let mut byte = 0;
    let mut count = 0;
    let pattern = Needle::new("aaa").unwrap();
    let answer = find(&store, "aaa");
    let Matches::Found { hits, .. } = answer else { panic!() };
    assert_eq!(hits.len(), 5);
    for (i, hit) in hits.into_iter().enumerate() {
        assert_eq!(hit.order.id.seq, Seq::FIRST);
        if let Some(passage) = hit.output {
            assert_eq!(passage.range.start, byte);
            byte = passage.range.end;
            let piece = &text[usize::try_from(passage.range.start).unwrap()..usize::try_from(byte).unwrap()];
            assert_eq!(pattern.ranges(piece).count() as u64, hit.count);
            count += hit.count;
        } else {
            assert_eq!(i, 0);
            assert_eq!(hit.count, 1);
        }
    }
    assert_eq!(count, 66_667);
    assert_eq!(byte, text.len() as u64);
}

#[test]
fn a_search_counts_only_link_labels_and_includes_the_text_after_a_preview() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let doc = document();
    let long = "w".repeat(20 << 10) + " See [the docs](https://hidden.test) and see **the** docs.";
    store.append(&doc.chat, None, &text("m", &long), None, None, None).unwrap();

    for (query, count) in [("hidden.test", 0), ("see the docs", 2), ("the docs", 2)] {
        let found = find(&store, query);
        assert!(rrpc::encode(&found).unwrap().len() < 128);
        let Matches::Found { hits, .. } = found else { panic!("{found:?}") };
        assert_eq!(hits.iter().map(|hit| hit.count).sum::<u64>(), count, "{query}");
    }
}

#[test]
fn a_blank_preview_can_lead_to_a_match_but_a_denied_command_has_no_visible_output() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let doc = document();
    for id in ["refused", "ran"] {
        let mut reply =
            typed_result(id, command_output(&(" ".repeat(6_000) + "needle"), Some(0), Ended::Exited), false);
        if id == "refused" {
            let EventBody::AgentUser { blocks, .. } = &mut reply else { panic!() };
            let ContentBlock::CallResult { denied, .. } = &mut blocks[0] else { panic!() };
            *denied = Some(protocol::event::Denied { said: Some("skip this".into()) });
        }
        for event in [command(id, id, "run", None), reply] {
            store.append(&doc.chat, None, &event, None, None, None).unwrap();
        }
    }
    for (query, seq) in [("needle", 3), ("skip this", 1)] {
        let page = find(&store, query);
        let Matches::Found { hits, .. } = page else { panic!() };
        assert_eq!(hits[0].order.id.seq, Seq::new(seq));
    }
}
