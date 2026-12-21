use gpui_kit::{AppContext as _, Context};
use protocol::client::reader::Matches;
use protocol::model::Seq;

use super::Finding;
use super::count::Counts;
use super::query::{long_enough, whole};
use crate::transcript::{Transcript, TranscriptEvent};

impl Transcript {
    pub(super) fn search_document(&mut self, cx: &mut Context<Self>) {
        let Some(Finding::Chat { query: Some(query), .. }) = &mut self.finding else { return };
        query.changed = false;
        let local = whole(&self.log);
        let short = !long_enough(&query.needle);
        if local || short || query.steps.is_none() {
            query.through = self.log.through();
            query.from_hub = false;
            query.counts = Counts::default();
            query.count_held(&self.log, &self.model.borrow(), 0..usize::MAX);
        }
        if local || short {
            query.counted = if local { look::Counted::All } else { look::Counted::Loaded };
            self.after_counting(None, cx);
            return;
        }

        let refreshing = query.steps.is_some();
        let reply = self.hub.find_transcript(self.session.document(), query.needle.query().to_owned());
        query.counted = look::Counted::Counting;
        query.counting = Some(cx.spawn(async move |this, cx| match reply.recv().await {
            Ok(Matches::Found { through, hits }) => {
                let counts = cx
                    .background_spawn(async move {
                        let mut counts = Counts::default();
                        counts.add_page(hits);
                        counts
                    })
                    .await;
                let _ = this.update(cx, |t, cx| t.finish_search(through, counts, refreshing, cx));
            }
            reply @ (Ok(Matches::Invalid(_) | Matches::Missing | Matches::LimitTooSmall) | Err(_)) => {
                let _ = this.update(cx, |t, cx| t.search_failed(reply.err(), cx));
            }
        }));
        if query.steps.is_none() {
            self.after_counting(None, cx);
        }
        cx.notify();
    }

    fn finish_search(&mut self, through: Seq, counts: Counts, refreshing: bool, cx: &mut Context<Self>) {
        let Some(Finding::Chat { query: Some(query), .. }) = &mut self.finding else { return };
        query.counting = None;
        query.through = through;
        query.counted = look::Counted::All;
        let previous = query.at.and_then(|at| query.counts.target(at));
        query.replace_counts(counts, &self.log, &self.model.borrow());
        if !refreshing && query.needs_refresh() && query.steps.as_ref().is_some_and(|steps| steps.refresh) {
            self.search_document(cx);
            return;
        }
        self.after_counting(previous, cx);
    }

    fn search_failed(&mut self, error: Option<client_core::ClientError>, cx: &mut Context<Self>) {
        let Some(Finding::Chat { query: Some(query), .. }) = &mut self.finding else { return };
        query.counting = None;
        query.counted = look::Counted::Loaded;
        query.through = self.log.through();
        query.changed = true;
        query.from_hub = false;
        query.counts = Counts::default();
        query.count_held(&self.log, &self.model.borrow(), 0..usize::MAX);
        if let Some(error) = error {
            cx.emit(TranscriptEvent::Error(client_core::refusals::couldnt("find in the whole chat", &error)));
        }
        self.after_counting(None, cx);
    }
}
