use protocol::client::proposals::PageLimit;
use protocol::client::reader::{Document, Order};
use protocol::client::window::Filter;
use protocol::event::ContentBlock;
use protocol::model::{ProposalId, RevisionNumber};
use rusqlite::{OptionalExtension, params};

use super::batch::{Batch, STORED_LIMIT};
use super::index::{Entry, ReaderError, View};
use super::window::Loaded;
use crate::store::{ByColumn, Columns, Scan, Store, columns};

const SCAN: u32 = 256;

pub(crate) struct FindView<'a>(pub(super) View<'a>);

impl Store {
    /// Keep the same snapshot for links, positions, proposal revisions and every output passage.
    pub(crate) fn scan_transcript<T>(
        &self,
        document: &Document,
        scan: &Scan,
        read: impl FnOnce(&FindView<'_>) -> Result<T, ReaderError>,
    ) -> Result<T, ReaderError> {
        let mut finder = self.finder_for(scan).ok_or(ReaderError::Incomplete)?;
        let tx = finder.conn.transaction()?;
        let mut document = document.clone();
        if let Some(child) = &mut document.child
            && let Some(id) = Self::recorded_child(&tx, &document.chat, child)?
        {
            *child = id;
        }
        let view = View::open(&tx, &document, Filter::Conversation)?;
        view.check_child()?;
        read(&FindView(view))
    }
}

#[cfg(test)]
pub(super) fn snapshot<T>(store: &Store, read: impl FnOnce(&FindView<'_>) -> T) -> T {
    let until = std::sync::Arc::new(std::time::Instant::now() + protocol::client_to_hub::INITIAL_READ);
    store.scan_transcript(&super::tests::doc(), &Scan::new(&until), |view| Ok(read(view))).unwrap()
}

#[cfg(test)]
impl Store {
    pub(crate) fn reader_item(&self, document: &Document, order: Order) -> Result<Loaded, ReaderError> {
        let mut finder = self.finder.lock();
        let tx = finder.conn.transaction()?;
        let view = View::open(&tx, document, Filter::Conversation)?;
        let key = view.checked(order)?;
        view.scan(vec![key], 1, STORED_LIMIT)
    }

    pub(crate) fn reader_page(
        &self,
        document: &Document,
        after: Option<Order>,
        limit: PageLimit,
    ) -> Result<Loaded, ReaderError> {
        let until = std::sync::Arc::new(std::time::Instant::now() + protocol::client_to_hub::INITIAL_READ);
        self.scan_transcript(document, &Scan::new(&until), |view| view.page(after, limit))
    }
}

columns! {struct Title{number,title="CASE WHEN octet_length(proposed)<=?3 THEN json_extract(proposed,'$.title') END"}}

impl FindView<'_> {
    pub(crate) fn title(&self, proposal: &ProposalId) -> Result<Option<(RevisionNumber, String)>, ReaderError> {
        let sql = format!(
            "SELECT {} FROM proposal_revisions WHERE proposal_id=?1 AND EXISTS(
            SELECT 1 FROM proposals WHERE id=?1 AND session_id=?2) ORDER BY number DESC LIMIT 1",
            Title::LIST
        );
        let c = Title::at(0);
        let view = &self.0;
        let value = view
            .db
            .prepare_cached(&sql)?
            .query_row(params![proposal.as_str(), view.document.chat.as_str(), STORED_LIMIT], |row| {
                Ok((RevisionNumber(row.at(c.number)?), row.at::<Option<String>>(c.title)?))
            })
            .optional()?;
        value.map(|(number, text)| Ok((number, text.ok_or(ReaderError::Limit)?))).transpose()
    }

    pub(crate) fn page(&self, after: Option<Order>, limit: PageLimit) -> Result<Loaded, ReaderError> {
        let view = &self.0;
        let center = after.map(|order| view.checked(order)).transpose()?;
        let n = limit.items.get().min(SCAN);
        let keys = view.neighbors(center, true, n + 1)?;
        let mut page = view.scan(keys, n as usize, limit.bytes.get() as usize)?;
        page.earlier = after.is_some();
        Ok(page)
    }
}

const PROPOSAL_CALL: &str = "SELECT 1 FROM proposal_revisions r INDEXED BY revisions_by_call
    CROSS JOIN proposals p ON p.id=r.proposal_id WHERE r.call=?2 AND p.session_id=?1
    UNION ALL SELECT 1 FROM proposals INDEXED BY withdrawals_by_call
    WHERE session_id=?1 AND withdrawn IS NOT NULL
    AND CASE WHEN json_valid(withdrawn) THEN json_extract(withdrawn,'$.call') END=?2";

impl View<'_> {
    fn checked(&self, order: Order) -> Result<Entry, ReaderError> {
        let key = self.get(order.id)?;
        if key.order != order {
            return Err(ReaderError::Changed);
        }
        Ok(key)
    }

    fn scan(&self, mut keys: Vec<Entry>, items: usize, bytes: usize) -> Result<Loaded, ReaderError> {
        let mut page = self.empty();
        let mut batch = Batch::default();
        let count = keys.len();
        keys.truncate(items);
        batch.load(self, &mut keys, bytes)?;
        page.later = keys.len() < count;
        page.complete = !page.later;
        let mut proposal = self.db.prepare_cached(PROPOSAL_CALL)?;
        for key in keys {
            let item = batch.assemble(self, key, true)?;
            if let Some(ContentBlock::Call { id, .. }) = item.block()
                && proposal.exists(params![self.document.chat.as_str(), id.as_str()])?
            {
                page.proposal_calls.insert(key.order.id);
            }
            page.items.push(item);
            page.visible.push(key.order);
        }
        Ok(page)
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU32;

    use protocol::capability::calls::Call;
    use protocol::capability::calls::output::Ended;
    use protocol::client::reader::{Field, ItemId, Part, PartRead, Span};
    use protocol::client::window::Window;
    use protocol::event::{Again, EventBody};
    use protocol::fixtures::{self, events};
    use protocol::model::{Seq, Withdrawal};

    use super::super::tests::{ALL, append, around, doc};
    use super::*;
    use crate::store::NewRevision;
    use crate::store::events::tests::plans::plan;
    use crate::store::tests::{idle_session, store_with_session};

    #[test]
    fn a_repeat_updates_the_earlier_card_outside_its_page_and_survives_replay() {
        let dir = tempfile::tempdir().unwrap();
        let store = store_with_session(dir.path());
        let repeat = |previous, times, child| {
            let mut body = fixtures::request_failed("limited", child);
            let EventBody::RequestFailed { again, .. } = &mut body else { unreachable!() };
            *again = Some(Again { previous, times });
            body
        };
        let unrelated = append(&store, &fixtures::request_failed("limited", None));
        let first = append(&store, &fixtures::request_failed("limited", None));
        append(&store, &repeat(first, 2, Some("child")));
        let window = around(first);
        let before = store.subscription_batch(&doc(), window, Seq::default(), None).unwrap();
        assert_eq!(before.items[0].repeated_by, None);

        let second = append(&store, &repeat(first, 2, None));
        let patch = store.subscription_batch(&doc(), window, before.through, Some(&before.visible)).unwrap();
        assert!(!patch.reset && patch.complete);
        assert_eq!(patch.visible, before.visible);
        assert_eq!(patch.items[0].repeated_by, Some(second));

        let third = append(&store, &repeat(second, 3, None));
        let check = || {
            let mut after = None;
            for (seq, next) in [(unrelated, None), (first, Some(second)), (second, Some(third)), (third, None)] {
                let page = store.reader_page(&doc(), after, PageLimit { items: NonZeroU32::MIN, ..ALL }).unwrap();
                assert_eq!(page.items.len(), 1);
                assert_eq!(page.items[0].order.id.seq, seq);
                assert_eq!(page.items[0].repeated_by, next);
                assert_eq!(page.complete, seq == third);
                after = Some(page.items[0].order);
            }
        };
        check();
        let mut db = store.writer.lock();
        let tx = db.transaction().unwrap();
        crate::store::events::backfill::rebuild(&tx, &doc().chat).unwrap();
        tx.commit().unwrap();
        drop(db);
        check();
    }

    #[test]
    fn find_reads_the_whole_command_and_only_a_preview_of_its_chunked_output() {
        let dir = tempfile::tempdir().unwrap();
        let store = store_with_session(dir.path());
        let command = "echo 🌱\n".repeat(3000);
        let output = "🌱".repeat(3000);
        let call = events::command("m", "run", &command, None);
        let reply = events::typed_result("run", fixtures::command_output(&output, Some(0), Ended::Exited), false);
        let seq = append(&store, &call);
        let result = append(&store, &reply);
        append(&store, &events::text("later", "next"));

        let first = store.reader_page(&doc(), None, PageLimit { bytes: NonZeroU32::MIN, ..ALL }).unwrap();
        assert!(!first.complete);
        let item = &first.items[0];
        assert_eq!(item.order.id.seq, seq);
        assert_eq!(item.text(Field::Command), Some(command.as_str()));
        assert!(item.text(Field::Output).unwrap().len() < output.len());
        assert_eq!(item.partials.len(), 1);
        assert_eq!(item.partials[0].field, Field::Output);
        assert_eq!(item.partials[0].bytes, output.len() as u64);
        assert_eq!(item.reply.as_ref().unwrap().source.seq, result);
        assert_eq!(store.reader_item(&doc(), item.order).unwrap().items, std::slice::from_ref(item));
        let visible = store.subscription_batch(&doc(), around(seq), Seq::default(), None).unwrap();
        assert!(visible.items[0].text(Field::Command).unwrap().len() < command.len());
    }

    #[test]
    fn a_remote_command_s_long_output_is_shortened_in_the_chat_and_read_whole_by_find_and_copy() {
        let dir = tempfile::tempdir().unwrap();
        let store = store_with_session(dir.path());
        let remote = fixtures::on_computer("c", "mini", "make");
        let output = "🌱".repeat(6000);
        append(&store, &remote.asked());
        append(&store, &remote.started());
        let ended = append(&store, &remote.exited(0, &output, ""));

        let shown = store.subscription_batch(&doc(), Window::LATEST, Seq::default(), None).unwrap().items.remove(0);
        let found = store.reader_page(&doc(), None, ALL).unwrap().items.remove(0);
        let part = Part { document: doc(), item: shown.order.id, field: Field::Output, version: ended };
        let whole = Span { start: 0, end: output.len() as u64 };
        let copied = store.read_part(&part, whole, NonZeroU32::MAX).unwrap();

        assert!(shown.text(Field::Output).unwrap().len() < output.len());
        assert_eq!(shown.partials.iter().map(|p| (p.field, p.version)).collect::<Vec<_>>(), [(Field::Output, ended)]);
        assert_eq!(found.text(Field::Output), Some(output.as_str()));
        assert!(matches!(copied, PartRead::Slice { text, .. } if text == output));
    }

    #[test]
    fn a_call_with_too_many_links_never_yields_an_incomplete_report() {
        use protocol::capability::calls::call::Runs;

        let dir = tempfile::tempdir().unwrap();
        let store = store_with_session(dir.path());
        append(&store, &events::text("m", "before"));
        append(&store, &events::subagent("agent", "launch", "review", "check", "read", Runs::Background));
        let start = events::subagent_started("launch", "review", "check", "read");
        store.seed_events(&doc().chat, &vec![(1, start.clone()); 512]).unwrap();
        let loaded = store.reader_page(&doc(), None, ALL).unwrap();
        assert_eq!(loaded.items[1].invocations.len(), 512);

        let between = append(&store, &events::text("n", "between"));
        let command = append(&store, &events::command("last", "run", "build", None));
        let dropped = append(&store, &EventBody::ToolCallDropped { tool_use_id: "run".into() });
        let forward = store.reader_page(&doc(), None, ALL).unwrap();
        assert!(!forward.complete);
        assert_eq!(forward.items[..2], loaded.items);
        assert_eq!(forward.items.last().unwrap().order.id.seq, between);
        let backward = store.subscription_batch(&doc(), Window::LATEST, Seq::default(), None).unwrap();
        assert!(!backward.complete && backward.earlier);
        assert_eq!(backward.visible.iter().map(|k| k.id.seq).collect::<Vec<_>>(), [between, command]);
        assert_eq!(backward.items[1].dropped, Some(dropped));

        append(&store, &start);
        let prefix = store.reader_page(&doc(), None, ALL).unwrap();
        assert_eq!(prefix.visible, loaded.visible[..1]);
        assert!(!prefix.complete);
        let resume = store.reader_page(&doc(), Some(prefix.visible[0]), ALL);
        assert!(matches!(resume, Err(ReaderError::Limit)));
        assert!(matches!(store.reader_item(&doc(), loaded.visible[1]), Err(ReaderError::Limit)));
    }

    #[test]
    fn only_proposals_in_the_same_chat_mark_a_call_for_omission() {
        let dir = tempfile::tempdir().unwrap();
        let store = store_with_session(dir.path());
        let mut calls = events::command("m", "create", "one", None);
        let EventBody::Assistant { blocks, .. } = &mut calls else { unreachable!() };
        blocks.extend(
            ["revise", "withdraw", "other"]
                .map(|id| ContentBlock::Call { id: id.into(), call: Call::Command(fixtures::typed_command("call")) }),
        );
        let seq = append(&store, &calls);
        assert!(store.reader_page(&doc(), None, ALL).unwrap().proposal_calls.is_empty());
        let mut proposal = fixtures::proposal("p");
        proposal.current.call = Some("create".into());
        store.insert_proposal(&proposal, &"new".into()).unwrap();
        let revision = NewRevision {
            changed: "update".into(),
            call: Some("revise".into()),
            proposed: proposal.current.proposed,
            made_at_ms: 2,
            images: vec![],
        };
        store.revise_proposal(&proposal.id, &revision, &"update".into()).unwrap();
        let withdrawal = Withdrawal { call: Some("withdraw".into()), why: "done".into(), at_ms: 3 };
        store.withdraw_proposal(&proposal.id, &withdrawal).unwrap();
        let mut other = idle_session(1);
        other.session.id = "other".into();
        store.insert_session(&other, None).unwrap();
        let mut foreign = fixtures::proposal("foreign");
        foreign.session_id = other.session.id;
        foreign.current.call = Some("other".into());
        store.insert_proposal(&foreign, &"new".into()).unwrap();

        let scan = store.reader_page(&doc(), None, ALL).unwrap();
        let expected = [0, 1, 2].map(|member| ItemId { seq, member });
        assert_eq!(scan.proposal_calls, expected.into());
        let one = store.reader_item(&doc(), scan.visible[1]).unwrap();
        assert_eq!(one.proposal_calls, [expected[1]].into());
        assert_eq!(snapshot(&store, |view| view.title(&foreign.id).unwrap()), None);
    }

    #[test]
    fn a_proposal_lookup_seeks_by_call_for_revisions_and_withdrawals() {
        let dir = tempfile::tempdir().unwrap();
        let store = store_with_session(dir.path());
        let steps = plan(&store.reader.lock(), PROPOSAL_CALL);
        for index in ["revisions_by_call (call=?)", "withdrawals_by_call (session_id=? AND <expr>=?)"] {
            assert!(steps.iter().any(|step| step.contains(index)), "{steps:?}");
        }
    }
}
