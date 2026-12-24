use client_core::{CommandStatus, refusals};
use gpui_kit::{App, AppContext as _, Context, ElementId, Entity, Window};
use protocol::client::Outcome;
use rrpc::{Command, CommandReply, Message};

/// A change one part of a screen asks the hub for, one at a time. Once every clone has gone, nothing more is heard of
/// it, though the hub still finishes it.
#[derive(Clone)]
pub struct CommandHandle(Entity<CommandStatus>);

/// Keeps progress for a control while it is drawn.
pub fn use_command(key: impl Into<ElementId>, window: &mut Window, cx: &mut App) -> CommandHandle {
    CommandHandle(window.use_keyed_state(key, cx, |_, _| CommandStatus::default()))
}

impl CommandHandle {
    /// Draws the view making it again at each change.
    pub fn new<V: 'static>(cx: &mut Context<V>) -> Self {
        Self(cx.new(|_| CommandStatus::default())).shared(cx)
    }

    /// The same command, which draws this view again too.
    #[must_use]
    pub fn shared<V: 'static>(&self, cx: &mut Context<V>) -> Self {
        cx.observe(&self.0, |_, _, cx| cx.notify()).detach();
        self.clone()
    }

    pub fn status<'a>(&self, cx: &'a App) -> &'a CommandStatus {
        self.0.read(cx)
    }

    /// Runs `then` in the originating view on success, if the view is still open.
    pub fn start_in<T, V: 'static>(
        &self,
        what: &'static str,
        call: Command<T>,
        then: impl FnOnce(&mut V, T::Success, &mut Window, &mut Context<V>) + 'static,
        window: &Window,
        cx: &mut Context<V>,
    ) where
        T: Message + refusals::Outcome,
    {
        let (view, window) = (cx.weak_entity(), window.window_handle());
        let then = move |outcome, cx: &mut App| {
            let _ = window.update(cx, |_, window, cx| view.update(cx, |view, cx| then(view, outcome, window, cx)));
        };
        self.start_then(what, call, then, cx);
    }

    /// Sends once unless a command is pending. The watch or a fresh query supplies the saved value.
    ///
    /// ```compile_fail,E0277
    /// use protocol::client::machines::{MachineInfo, SaveFailure};
    /// type Save = rrpc::Command<Result<MachineInfo, SaveFailure>>;
    /// fn save(handle: &client_ui::CommandHandle, call: Save, cx: &mut gpui_kit::App) {
    ///     handle.start("change the CLI", call, cx);
    /// }
    /// ```
    pub fn start<T: Message + refusals::Outcome<Success = ()>>(
        &self,
        what: &'static str,
        call: Command<T>,
        cx: &mut App,
    ) {
        self.start_then(what, call, |(), _| {}, cx);
    }

    pub fn start_then<T: Message + refusals::Outcome>(
        &self,
        what: &'static str,
        call: Command<T>,
        then: impl FnOnce(T::Success, &mut App) + 'static,
        cx: &mut App,
    ) {
        self.observe(
            || {
                let reply = call.enqueue().unwrap_or_else(CommandReply::failed);
                async move { refusals::worded(what, reply.await) }
            },
            |answer| answer.as_ref().err().map_or(CommandStatus::Idle, |why| CommandStatus::Failed(why.clone())),
            |answer, cx| {
                if let Ok(value) = answer {
                    then(value, cx);
                }
            },
            cx,
        );
    }

    /// Calls `send` immediately unless busy. `then` gets a refusal too, so the view can return a draft or ask for
    /// confirmation, and it's the one to tell the person. The status only says whether it's waiting. Dropping the last
    /// handle skips delivery but leaves the edit running.
    pub fn start_outcome<T: 'static, F>(
        &self,
        send: impl FnOnce() -> F,
        then: impl FnOnce(client_core::Result<T>, &mut App) + 'static,
        cx: &mut App,
    ) where
        F: Future<Output = rrpc::Result<Outcome<T>>> + 'static,
    {
        self.observe(
            || {
                let reply = send();
                async move { reply.await?.into_result().map_err(Into::into) }
            },
            |_| CommandStatus::Idle,
            then,
            cx,
        );
    }

    fn observe<T: 'static, E: 'static, F>(
        &self,
        send: impl FnOnce() -> F,
        settled: impl FnOnce(&Result<T, E>) -> CommandStatus + 'static,
        then: impl FnOnce(Result<T, E>, &mut App) + 'static,
        cx: &mut App,
    ) where
        F: Future<Output = Result<T, E>> + 'static,
    {
        self.0.update(cx, |status, cx| {
            if status.is_waiting() {
                return;
            }
            let reply = send();
            *status = CommandStatus::Waiting;
            cx.notify();
            cx.spawn(async move |this, cx| {
                let answer = reply.await;
                cx.update(|cx| {
                    let heard = this.update(cx, |status, cx| {
                        *status = settled(&answer);
                        cx.notify();
                    });
                    if heard.is_ok() {
                        then(answer, cx);
                    }
                });
            })
            .detach();
        });
    }
}

#[cfg(test)]
mod tests {
    use client_core::Hub;
    use gpui_kit::{IntoElement, Render, TestAppContext, div};
    use protocol::client::titles::RenameOutcome;
    use protocol::client::workspaces::{WorkspaceRename, WorkspacesClient};
    use rrpc::Error;

    use super::*;
    use crate::stand_in;

    struct Panel {
        hub: Hub,
        save: CommandHandle,
        drawn: CommandStatus,
        saved: usize,
    }

    impl Panel {
        fn new(hub: &Hub, cx: &mut Context<Self>) -> Self {
            Self { hub: hub.clone(), save: CommandHandle::new(cx), drawn: CommandStatus::Idle, saved: 0 }
        }

        fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
            let rename = self
                .hub
                .client::<WorkspacesClient>()
                .rename(WorkspaceRename { id: "ws".into(), title: "Alpha".into() });
            self.save.start_in("save it", rename, |this: &mut Self, (), _, _| this.saved += 1, window, cx);
        }
    }

    impl Render for Panel {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            self.drawn = self.save.status(cx).clone();
            div()
        }
    }

    #[gpui_kit::test]
    fn one_change_goes_at_a_time_and_its_screen_draws_how_it_went(cx: &mut TestAppContext) {
        let (panel, mut calls, cx) = stand_in::open(cx, Panel::new);
        let failed = |why: &str| CommandStatus::Failed(why.into());

        for (answer, drawn, saved) in [
            (Err(Error::Timeout), failed("Tried to save it, but the hub didn't respond."), 0),
            (Ok(RenameOutcome::Missing), failed("Couldn't save it: The record no longer exists."), 0),
            (Ok(RenameOutcome::Renamed), CommandStatus::Idle, 1),
        ] {
            for _ in 0..2 {
                panel.update_in(cx, Panel::save);
                cx.run_until_parked();
            }
            assert_eq!(panel.read_with(cx, |panel, _| panel.drawn.clone()), CommandStatus::Waiting);
            let call = calls.try_recv().unwrap();
            assert!(calls.is_empty(), "the second press sent nothing");

            call.answer(answer);
            cx.run_until_parked();

            assert_eq!(panel.read_with(cx, |panel, _| (panel.drawn.clone(), panel.saved)), (drawn, saved));
        }
    }

    #[gpui_kit::test]
    fn a_change_answered_after_its_panel_closed_does_nothing_to_the_next_one(cx: &mut TestAppContext) {
        let (panel, mut calls, cx) = stand_in::open(cx, Panel::new);
        panel.update_in(cx, Panel::save);
        panel.update(cx, |panel, cx| {
            panel.save = CommandHandle::new(cx);
            cx.notify();
        });
        cx.run_until_parked();

        calls.try_recv().unwrap().answer(Ok(RenameOutcome::Renamed));
        cx.run_until_parked();

        assert_eq!(panel.read_with(cx, |panel, _| (panel.drawn.clone(), panel.saved)), (CommandStatus::Idle, 0));
    }
}
