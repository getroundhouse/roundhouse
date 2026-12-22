use client_core::refusals::{self, Refusal};
use client_core::{CommandStatus, Hub};
use gpui_kit::{App, AppContext as _, Context, ElementId, Entity, Window};
use rrpc::{Client, Command, Message};

/// A change one part of a screen asks the hub for, one at a time. Once every clone has gone, nothing more is heard of
/// it, though the hub still finishes it.
#[derive(Clone)]
pub struct CommandHandle(Entity<CommandStatus>);

/// Kept for as long as what's being drawn stays in sight. A view that scrolls or closes parts of itself holds a
/// [`CommandHandle::new`] instead.
pub fn use_command(key: impl Into<ElementId>, window: &mut Window, cx: &mut App) -> CommandHandle {
    CommandHandle(window.use_keyed_state(key, cx, |_, _| CommandStatus::default()))
}

impl CommandHandle {
    /// Draws the view making it again at each change.
    pub fn new<V: 'static>(cx: &mut Context<V>) -> Self {
        let status = cx.new(|_| CommandStatus::default());
        cx.observe(&status, |_, _, cx| cx.notify()).detach();
        Self(status)
    }

    pub fn status<'a>(&self, cx: &'a App) -> &'a CommandStatus {
        self.0.read(cx)
    }

    /// Does nothing while the last is still waiting. `what` is worded as [`refusals::couldnt`] words it.
    pub fn start<C, T>(&self, what: &'static str, hub: &Hub, call: impl FnOnce(C) -> Command<T>, cx: &mut App)
    where
        C: From<Client>,
        T: Message + Refusal,
    {
        self.run(what, hub, call, |_, _| {}, cx);
    }

    /// Starts as [`Self::start`] does. If the hub does what was asked, `then` gets its answer.
    pub fn start_then<C, T, V: 'static>(
        &self,
        what: &'static str,
        hub: &Hub,
        call: impl FnOnce(C) -> Command<T>,
        then: impl FnOnce(&mut V, T, &mut Context<V>) + 'static,
        cx: &mut Context<V>,
    ) where
        C: From<Client>,
        T: Message + Refusal,
    {
        let view = cx.weak_entity();
        let then = move |outcome, cx: &mut App| {
            let _ = view.update(cx, |view, cx| then(view, outcome, cx));
        };
        self.run(what, hub, call, then, cx);
    }

    fn run<C, T>(
        &self,
        what: &'static str,
        hub: &Hub,
        call: impl FnOnce(C) -> Command<T>,
        then: impl FnOnce(T, &mut App) + 'static,
        cx: &mut App,
    ) where
        C: From<Client>,
        T: Message + Refusal,
    {
        self.0.update(cx, |status, cx| {
            if status.is_waiting() {
                return;
            }
            let reply = hub.send(call);
            *status = CommandStatus::Waiting;
            cx.notify();
            cx.spawn(async move |this, cx| {
                let answer = refusals::worded(what, reply.await);
                cx.update(|cx| {
                    let heard = this.update(cx, |status, cx| {
                        *status = match &answer {
                            Ok(_) => CommandStatus::Idle,
                            Err(why) => CommandStatus::Failed(why.clone()),
                        };
                        cx.notify();
                    });
                    if let (Ok(()), Ok(outcome)) = (heard, answer) {
                        then(outcome, cx);
                    }
                });
            })
            .detach();
        });
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use client_core::stand_in_hub;
    use gpui_kit::{IntoElement, Render, StyleRefinement, Styled as _, TestAppContext, VisualTestContext, div};
    use protocol::client::titles::{RenameOutcome, WorkspacesClient};
    use protocol::client::v7::ClientToHub;
    use protocol::client::workspaces::WorkspaceRename;
    use rrpc::{Error, Link, Opening, Pending, Request, Result, Task};
    use tokio::sync::{mpsc, oneshot};

    use super::*;

    type Answer = oneshot::Sender<Result<RenameOutcome>>;

    /// Each call waits for the answer the test gives it.
    struct Asked(mpsc::UnboundedSender<Answer>);

    impl Link for Asked {
        fn enqueue(&self, _: Request) -> Result<Pending<Vec<u8>>> {
            let (answer, answered) = oneshot::channel();
            self.0.send(answer).unwrap();
            let reply = async move { rrpc::encode(answered.await.map_err(|_| Error::Disconnected)??) };
            Ok(Pending::new(Instant::now(), Box::pin(reply)))
        }

        fn exchange(&self, _: Request) -> Task<'_, Opening> {
            panic!("unexpected subscription")
        }
    }

    struct Panel {
        hub: Hub,
        save: CommandHandle,
        drawn: CommandStatus,
        saved: usize,
    }

    impl Panel {
        fn save(&mut self, cx: &mut Context<Self>) {
            let rename = |api: WorkspacesClient| api.rename(WorkspaceRename { id: "ws".into(), title: "Alpha".into() });
            self.save.start_then("save it", &self.hub, rename, |this: &mut Self, _, _| this.saved += 1, cx);
        }
    }

    impl Render for Panel {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            self.drawn = self.save.status(cx).clone();
            div()
        }
    }

    /// GPUI draws a cached view again only when that view is told to.
    struct Page(Entity<Panel>);

    impl Render for Page {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            self.0.clone().cached(StyleRefinement::default().size_full())
        }
    }

    fn panel(cx: &mut TestAppContext) -> (Entity<Panel>, mpsc::UnboundedReceiver<Answer>, &mut VisualTestContext) {
        cx.update(gpui_kit::init);
        let (asked, calls) = mpsc::unbounded_channel();
        let (page, cx) = cx.add_window_view(|_, cx| {
            let hub = Hub::caught_up_on(&stand_in_hub::sending_to(ClientToHub::client(Asked(asked))));
            Page(cx.new(|cx| Panel { hub, save: CommandHandle::new(cx), drawn: CommandStatus::Idle, saved: 0 }))
        });
        let panel = page.read_with(cx, |page, _| page.0.clone());
        cx.run_until_parked();
        (panel, calls, cx)
    }

    #[gpui_kit::test]
    fn one_change_goes_at_a_time_and_its_screen_draws_how_it_went(cx: &mut TestAppContext) {
        let (panel, mut calls, cx) = panel(cx);
        let failed = |why: &str| CommandStatus::Failed(why.into());

        for (answer, drawn, saved) in [
            (Err(Error::Timeout), failed("Tried to save it, but the hub didn't respond."), 0),
            (Ok(RenameOutcome::Missing), failed("Couldn't save it: The record no longer exists."), 0),
            (Ok(RenameOutcome::Renamed), CommandStatus::Idle, 1),
        ] {
            for _ in 0..2 {
                panel.update(cx, Panel::save);
                cx.run_until_parked();
            }
            assert_eq!(panel.read_with(cx, |panel, _| panel.drawn.clone()), CommandStatus::Waiting);
            let call = calls.try_recv().unwrap();
            assert!(calls.is_empty(), "the second press sent nothing");

            call.send(answer).unwrap();
            cx.run_until_parked();

            assert_eq!(panel.read_with(cx, |panel, _| (panel.drawn.clone(), panel.saved)), (drawn, saved));
        }
    }

    #[gpui_kit::test]
    fn a_change_answered_after_its_panel_closed_does_nothing_to_the_next_one(cx: &mut TestAppContext) {
        let (panel, mut calls, cx) = panel(cx);
        panel.update(cx, Panel::save);
        panel.update(cx, |panel, cx| {
            panel.save = CommandHandle::new(cx);
            cx.notify();
        });
        cx.run_until_parked();

        calls.try_recv().unwrap().send(Ok(RenameOutcome::Renamed)).unwrap();
        cx.run_until_parked();

        assert_eq!(panel.read_with(cx, |panel, _| (panel.drawn.clone(), panel.saved)), (CommandStatus::Idle, 0));
    }
}
