use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use client_core::{ListWatch, RecordsFeed, TranscriptBookmark, TranscriptReader};
use gpui_kit::{App, Context, Task, WeakEntity};
use protocol::client::background::BackgroundWork;
use protocol::client::chats::ChatsClient;
use protocol::client::reader::Document;
use protocol::client::window::Window;
use protocol::event::TaskKind;
use protocol::model::TaskId;

use super::Transcript;
use super::drawing::row_of;
use crate::texts::Of;

/// The visible transcript needs background work. A covering proposal or a pending send can
/// keep the reader live while the transcript is hidden.
pub(super) struct Demand {
    pub(super) shown: bool,
    pub(super) needed: bool,
    pub(super) sends: usize,
}

impl Transcript {
    /// An image or a chip can change the height of every row that drew it, including a reply still being written.
    pub(crate) fn redraw_each(this: WeakEntity<Self>) -> impl Fn(Vec<Of>, &mut App) {
        move |drawers, cx| {
            let _ = this.update(cx, |transcript, cx| {
                for of in drawers {
                    transcript.redraw(of, cx);
                }
            });
        }
    }

    /// Whether the row that draws `of` shows in the window, rather than being drawn out of sight only to be measured.
    pub(crate) fn in_sight(&self, of: Of) -> bool {
        row_of(&self.log, self.list.row_count(), of).is_some_and(|row| self.list.shows(row))
    }

    /// Release a hidden transcript's background and chip subscriptions until it comes back into view.
    pub fn set_shown(&mut self, shown: bool, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.demand.shown, shown) != shown {
            self.show_work(cx);
        }
        if let Some(panel) = self.question()
            && panel.read(cx).links.set_shown(shown)
        {
            panel.update(cx, |_, cx| cx.notify());
        }
        if self.references.links.set_shown(shown) {
            // What it draws next is what it shows.
            cx.notify();
        }
    }

    pub(super) fn show_work(&mut self, cx: &mut Context<Self>) {
        let Reading::Live { reader, background, .. } = &mut self.reader else { return };
        if !self.demand.shown {
            *background = None;
            self.model.borrow_mut().chips = None;
            self.outline.chips = None;
            return;
        }
        let Some(feed) = self.hub.records() else { return };
        self.model.borrow_mut().chips = Some(feed.chips().view());
        self.model.borrow().follow_chips();
        self.outline.resume(feed.chips().view());
        let work = ListWatch::new(self.hub.client::<ChatsClient>().background(self.chat_id.clone()));
        // Replacing the list or dropping its subscription cancels any rows still waiting to appear.
        let mut pending = None;
        let mut deadlines = Rc::new(HashMap::new());
        *background = Some(observe(reader, work, cx, move |t, work, cx| {
            drop(pending.take());
            deadlines = Rc::new(command_deadlines(&work, &deadlines, cx.background_executor().now()));
            pending = t.show_background(work, deadlines.clone(), cx);
        }));
    }

    fn show_background(
        &mut self,
        work: Arc<BackgroundWork>,
        deadlines: Rc<HashMap<TaskId, Instant>>,
        cx: &mut Context<Self>,
    ) -> Option<Task<()>> {
        let show = move |t: &mut Self, cx: &mut Context<Self>| {
            let now = cx.background_executor().now();
            let next = deadlines.values().copied().filter(|at| *at > now).min();
            t.background = if next.is_some() {
                let tasks = work
                    .tasks
                    .iter()
                    .filter(|task| deadlines.get(&task.id).is_none_or(|at| *at <= now))
                    .cloned()
                    .collect();
                Arc::new(BackgroundWork { tasks, follows: work.follows.clone() })
            } else {
                work.clone()
            };
            t.work_changed(cx);
            next.map(|at| at - now)
        };
        let mut wait = show(self, cx)?;
        Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(wait).await;
                let Ok(Some(next)) = this.update(cx, &show) else { break };
                wait = next;
            }
        }))
    }
}

/// Overlapping commands can finish in quick succession. Keep them out of the count that groups follows.
fn command_deadlines(
    work: &BackgroundWork,
    previous: &HashMap<TaskId, Instant>,
    now: Instant,
) -> HashMap<TaskId, Instant> {
    const GRACE: Duration = Duration::from_millis(1500);
    let mut deadlines = HashMap::new();
    for task in &work.tasks {
        let (TaskKind::Command, Some(command)) = (task.kind, task.inferred_command) else { continue };
        let at = now + GRACE.saturating_sub(Duration::from_millis(command.elapsed_ms));
        // A follow can change without a new report from the worker. Never postpone a line or hide it again.
        deadlines.insert(task.id.clone(), previous.get(&task.id).copied().unwrap_or(at).min(at));
    }
    deadlines
}

pub(super) enum Reading {
    Live {
        reader: Rc<TranscriptReader>,
        _changes: Task<()>,
        _controls: Task<()>,
        _meta: Option<Task<()>>,
        background: Option<Task<()>>,
    },
    Paused(TranscriptBookmark),
}

fn observe<S: 'static>(
    reader: &Rc<TranscriptReader>,
    watch: ListWatch<S>,
    cx: &mut Context<Transcript>,
    mut apply: impl FnMut(&mut Transcript, Arc<S>, &mut Context<Transcript>) + 'static,
) -> Task<()> {
    let source = Rc::downgrade(reader);
    cx.spawn(async move |this, cx| {
        while source.upgrade().is_some() {
            if let Ok(Some(value)) = watch.fresh()
                && this.update(cx, |t, cx| apply(t, value, cx)).is_err()
            {
                break;
            }
            if watch.changed().recv_async().await.is_err() {
                break;
            }
        }
    })
}

impl Reading {
    pub(super) fn start(open: TranscriptReader, feed: &RecordsFeed, cx: &mut Context<Transcript>) -> Self {
        let reader = Rc::new(open);
        let signals = reader.changed().clone();
        let changes = cx.spawn(async move |this, cx| {
            while signals.recv_async().await.is_ok() {
                if this.update(cx, Transcript::catch_up).is_err() {
                    return;
                }
            }
        });

        let doc = reader.document();
        let records = feed.clone();
        let controls = observe(&reader, reader.hub().open_chat(&doc.chat), cx, move |t, chat, cx| {
            if t.chat_id != chat.id || t.workspace_id != chat.workspace_id {
                return;
            }
            let controls_changed = t.chat != chat;
            t.chat = chat;
            t.records_changed(&records.snapshot(), cx);
            if controls_changed {
                t.take_view(cx);
            }
        });
        let meta = doc.child.is_none().then(|| {
            let records = feed.clone();
            observe(&reader, reader.hub().chat_meta(&doc.chat), cx, move |t, meta, cx| {
                if t.chat_id == meta.id && t.workspace_id == meta.workspace_id {
                    t.meta = Some(meta);
                    t.records_changed(&records.snapshot(), cx);
                }
            })
        });
        Self::Live { reader, _changes: changes, _controls: controls, _meta: meta, background: None }
    }

    pub(super) fn active(&self) -> Option<&Rc<TranscriptReader>> {
        match self {
            Self::Live { reader, .. } => Some(reader),
            Self::Paused(_) => None,
        }
    }

    pub(super) fn document(&self) -> Document {
        match self {
            Self::Live { reader, .. } => reader.document(),
            Self::Paused(place) => place.document(),
        }
    }

    pub(super) fn requested(&self) -> Window {
        match self {
            Self::Live { reader, .. } => reader.requested(),
            Self::Paused(place) => place.requested(),
        }
    }

    pub(super) fn move_window(&self, window: Window) {
        if let Some(reader) = self.active() {
            reader.move_window(window);
        }
    }

    #[cfg(any(test, feature = "testing"))]
    pub(super) fn read<T>(&self, read: impl FnOnce(&client_core::transcript_log::TranscriptLog) -> T) -> T {
        match self {
            Self::Live { reader, .. } => reader.read(read),
            Self::Paused(place) => read(&place.version()),
        }
    }
}

impl Transcript {
    /// A proposal can need related records while covering the chat. A send still owns its pending row
    /// until the hub accepts it or hands it back.
    pub fn set_reading(&mut self, needed: bool, cx: &mut Context<Self>) {
        self.demand.needed = needed;
        self.sync_reader(cx);
    }

    pub(super) fn sync_reader(&mut self, cx: &mut Context<Self>) {
        let needed = self.demand.needed || self.demand.sends != 0;
        match &self.reader {
            Reading::Live { reader, .. } if !needed => {
                self.reader = Reading::Paused(reader.bookmark());
                self.passages.pause();
                self.ticking = None;
                let mut model = self.model.borrow_mut();
                model.chips = None;
                model.records.release_directory();
                self.outline.chips = None;
            }
            Reading::Paused(place) if needed => {
                let Some(feed) = self.hub.records() else { return };
                self.reader = Reading::start(place.resume(), &feed, cx);
                self.ticking = super::at_work::tick(&self.model.borrow().at_work, cx);
                self.show_work(cx);
                self.records_changed(&feed.snapshot(), cx);
                self.catch_up(cx);
                cx.notify();
            }
            Reading::Paused(_) | Reading::Live { .. } => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use client_core::Hub;
    use client_core::stand_in_hub::{Does, StandIn};
    use gpui_kit::{AppContext as _, TestAppContext};
    use protocol::client::window::Filter;
    use protocol::model::Place;

    use super::*;

    #[gpui_kit::test]
    fn a_hidden_view_keeps_its_place_without_keeping_its_reader(cx: &mut TestAppContext) {
        let (connection, _requests) = StandIn::default().connect_pipe("test", |_| Does::Nothing).unwrap();
        let hub = Hub::caught_up_on(&connection);
        let feed = hub.records().unwrap();
        let chat = protocol::fixtures::open_chat("s");
        let view = cx.update(|cx| cx.new(|cx| Transcript::new(hub, &feed, &chat, cx)));
        let chosen = Window::At { filter: Filter::Conversation, position: Place::new(8), before: 3, after: 5 };
        let first = view.update(cx, |view, cx| {
            view.reader.move_window(chosen);
            let first = Rc::downgrade(view.reader.active().unwrap());
            assert!(matches!(view.reader, Reading::Live { background: Some(_), .. }));
            view.set_shown(false, cx);
            assert!(matches!(view.reader, Reading::Live { background: None, .. }));
            assert!(view.model.borrow().chips.is_none());
            view.set_reading(false, cx);
            first
        });
        assert!(first.upgrade().is_none());
        view.update(cx, |view, cx| {
            assert!(view.reader.active().is_none());
            view.set_reading(true, cx);
            let next = Rc::downgrade(view.reader.active().unwrap());
            assert_eq!(next.upgrade().unwrap().requested(), chosen);
            assert!(matches!(view.reader, Reading::Live { background: None, .. }));
            view.set_shown(true, cx);
            assert!(matches!(view.reader, Reading::Live { background: Some(_), .. }));
            assert!(view.model.borrow().chips.is_some());
            view.set_reading(true, cx);
            assert!(next.upgrade().is_some());
            view.set_reading(false, cx);
            assert!(next.upgrade().is_none());
        });
    }
}
