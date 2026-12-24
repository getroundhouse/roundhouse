use client_core::Data;
use gpui_kit::{App, AppContext as _, Context, ElementId, Entity, Task, Window};
use rrpc::{Message, Query};

/// Something one part of a screen reads from the hub. Dropping the last handle cancels a pending read.
pub struct QueryHandle<T: 'static>(Entity<State<T>>);

struct State<T> {
    query: Query<T>,
    data: Data<T>,
    task: Option<QueryTask>,
}

pub type QueryTask = rrpc::QueryTask<Task<()>>;

/// Replace a view's read immediately. Decode off the UI thread and deliver only to the current view.
pub fn replace_query<V: 'static, T: Message>(
    task: &mut Option<QueryTask>,
    query: &mut Query<T>,
    cx: &mut Context<V>,
    receive: impl FnOnce(&mut V, rrpc::Result<T>, &mut Context<V>) + 'static,
) {
    query.replace(task, |result| {
        let outcome = cx.background_spawn(result);
        cx.spawn(async move |this, cx| {
            let answer = outcome.await;
            let _ = this.update(cx, |view, cx| receive(view, answer, cx));
        })
    });
}

/// The key identifies the control. A different query or connection starts a fresh read.
pub fn use_query<T: Message>(
    key: impl Into<ElementId>,
    query: Query<T>,
    window: &mut Window,
    cx: &mut App,
) -> QueryHandle<T> {
    let state = window.use_keyed_state(key, cx, |_, cx| State::new(query.clone(), cx));
    if !state.read(cx).query.same_request(&query) {
        state.update(cx, |state, cx| {
            state.query = query;
            state.data = Data::Waiting;
            state.start(cx);
        });
    }
    let handle = QueryHandle(state);
    handle.refresh_if_needed(cx);
    handle
}

impl<T: Message> QueryHandle<T> {
    /// Reads at once, and draws the view making it again at each change.
    pub fn new<V: 'static>(query: Query<T>, cx: &mut Context<V>) -> Self {
        let state = cx.new(|cx| State::new(query, cx));
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        Self(state)
    }

    pub fn read<'a>(&self, cx: &'a App) -> &'a Data<T> {
        let state = self.0.read(cx);
        if state.query.current() { &state.data } else { &Data::Failed(rrpc::Error::Disconnected) }
    }

    pub fn is_reading(&self, cx: &App) -> bool {
        self.0.read(cx).task.is_some()
    }

    /// Call while drawing a retained handle to read once on each new connection.
    pub fn refresh_if_needed(&self, cx: &mut App) {
        if self.0.read(cx).query.needs_refresh() {
            self.refresh(cx);
        }
    }

    /// On the same connection, what came last stays until the new answer does.
    pub fn refresh(&self, cx: &mut App) {
        let state = self.0.read(cx);
        if !state.query.current() || state.task.is_none() {
            self.refresh_after_change(cx);
        }
    }

    /// A read already under way could have started before the edit took effect.
    pub fn refresh_after_change(&self, cx: &mut App) {
        self.0.update(cx, |state, cx| {
            state.start(cx);
            cx.notify();
        });
    }

    /// Seed a dialog with a folder check supplied by the test.
    #[cfg(any(test, feature = "testing"))]
    pub fn set(&self, value: T, cx: &mut App) {
        self.0.update(cx, |state, cx| {
            state.task = None;
            state.data = Data::Ready(value);
            cx.notify();
        });
    }
}

impl<T> Clone for QueryHandle<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T: Message> State<T> {
    fn new(query: Query<T>, cx: &mut Context<Self>) -> Self {
        let mut state = Self { query, data: Data::Waiting, task: None };
        state.start(cx);
        state
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        if !self.query.current() {
            self.data = Data::Waiting;
        }
        replace_query(&mut self.task, &mut self.query, cx, |state, answer, cx| {
            state.task = None;
            if state.query.current() {
                state.data = answer.into();
            }
            cx.notify();
        });
    }
}

#[cfg(test)]
mod tests {
    use client_core::{CommandStatus, Hub};
    use gpui_kit::{IntoElement, Render, TestAppContext, VisualTestContext, div};
    use protocol::client::github_accounts::{ConnectGh, GithubLoginsClient};
    use protocol::client::providers::{ProvidersClient, TestOutcome};
    use protocol::model::GhLogin;
    use rrpc::Error;

    use super::*;
    use crate::{CommandHandle, stand_in, use_command};

    struct Panel {
        _hub: Hub,
        login: Option<QueryHandle<GhLogin>>,
        drawn: (Data<GhLogin>, bool),
    }

    impl Panel {
        fn new(hub: &Hub, cx: &mut Context<Self>) -> Self {
            let login = QueryHandle::new(hub.client::<GithubLoginsClient>().gh_login(), cx);
            Self { _hub: hub.clone(), login: Some(login), drawn: (Data::Waiting, false) }
        }

        fn refresh(&mut self, cx: &mut Context<Self>) {
            self.login.as_ref().unwrap().refresh(cx);
        }
    }

    impl Render for Panel {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            self.drawn = self.login.as_ref().map_or_default(|login| (login.read(cx).clone(), login.is_reading(cx)));
            div()
        }
    }

    fn drawn(panel: &Entity<Panel>, cx: &mut VisualTestContext) -> (Data<GhLogin>, bool) {
        cx.run_until_parked();
        panel.read_with(cx, |panel, _| panel.drawn.clone())
    }

    #[gpui_kit::test]
    fn its_read_as_its_made_and_what_came_last_stays_while_its_read_again(cx: &mut TestAppContext) {
        let (panel, mut calls, cx) = stand_in::open(cx, Panel::new);
        let mut last = Data::Waiting;

        for answer in [Err(Error::Timeout), Ok(GhLogin::LoggedOut), Err(Error::Disconnected), Ok(GhLogin::NotInstalled)]
        {
            assert_eq!(drawn(&panel, cx), (last, true));
            panel.update(cx, Panel::refresh);
            let call = calls.try_recv().unwrap();
            assert!(calls.is_empty(), "it was already being read");

            call.answer(answer.clone());

            last = answer.into();
            assert_eq!(drawn(&panel, cx), (last.clone(), false));
            panel.update(cx, Panel::refresh);
        }
    }

    #[gpui_kit::test]
    fn a_newer_value_replaces_the_one_being_read(cx: &mut TestAppContext) {
        let (panel, mut calls, cx) = stand_in::open(cx, Panel::new);
        let reading = calls.try_recv().unwrap();

        panel.update(cx, |panel, cx| panel.login.as_ref().unwrap().set(GhLogin::LoggedOut, cx));

        assert_eq!(drawn(&panel, cx), (Data::Ready(GhLogin::LoggedOut), false));
        assert!(reading.is_cancelled());
    }

    #[gpui_kit::test]
    fn closing_the_panel_cancels_the_read(cx: &mut TestAppContext) {
        let (panel, mut calls, cx) = stand_in::open(cx, Panel::new);
        let reading = calls.try_recv().unwrap();
        assert!(!reading.is_cancelled());

        panel.update(cx, |panel, _| panel.login = None);
        cx.run_until_parked();

        assert!(reading.is_cancelled());
    }

    struct Provider {
        hub: Hub,
        name: &'static str,
        shown: Data<TestOutcome>,
    }

    impl Render for Provider {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let api: ProvidersClient = self.hub.client();
            self.shown = use_query("test", api.test(self.name.into()), window, cx).read(cx).clone();
            div()
        }
    }

    #[gpui_kit::test]
    fn the_same_control_never_shows_another_providers_answer(cx: &mut TestAppContext) {
        let (panel, mut calls, cx) =
            stand_in::open(cx, |hub, _| Provider { hub: hub.clone(), name: "first", shown: Data::Waiting });
        let shown = |panel: &Provider, _: &App| panel.shown.clone();
        calls.try_recv().unwrap().answer(Ok(TestOutcome::Reachable));
        cx.run_until_parked();
        assert_eq!(panel.read_with(cx, shown), Data::Ready(TestOutcome::Reachable));
        assert!(calls.is_empty());

        let mut select = |name| {
            panel.update(cx, |panel, cx| {
                panel.name = name;
                cx.notify();
            });
            cx.run_until_parked();
            assert_eq!(panel.read_with(cx, shown), Data::Waiting);
        };
        select("second");
        let second = calls.try_recv().unwrap();
        select("second");
        assert!(!second.is_cancelled() && calls.is_empty());
        select("third");
        assert!(second.is_cancelled());
        calls.try_recv().unwrap().answer(Ok(TestOutcome::Missing));
        cx.run_until_parked();
        assert_eq!(panel.read_with(cx, shown), Data::Ready(TestOutcome::Missing));
        assert!(calls.is_empty());
    }

    struct Picker {
        hub: Hub,
        api: GithubLoginsClient,
        shown: Option<(QueryHandle<GhLogin>, CommandHandle)>,
    }

    impl Picker {
        fn new(hub: &Hub, _: &mut Context<Self>) -> Self {
            Self { hub: hub.clone(), api: hub.client(), shown: None }
        }

        fn status(&self, cx: &App) -> (Data<GhLogin>, CommandStatus) {
            let (login, save) = self.shown.as_ref().unwrap();
            (login.read(cx).clone(), save.status(cx).clone())
        }
    }

    impl Render for Picker {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let login = use_query("login", self.api.gh_login(), window, cx);
            let save = use_command("save", window, cx);
            self.shown = Some((login, save));
            div()
        }
    }

    #[gpui_kit::test]
    fn a_reply_buffered_before_reconnecting_cannot_supply_the_new_picker(cx: &mut TestAppContext) {
        let (panel, mut calls, cx) = stand_in::open(cx, Picker::new);
        let (next, mut later) = stand_in::connection();
        panel.update(cx, |picker, cx| {
            calls.try_recv().unwrap().answer(Ok(GhLogin::NotInstalled));
            picker.hub.carry_on_to(&next);
            cx.notify();
        });
        cx.run_until_parked();
        assert_eq!(panel.read_with(cx, Picker::status), (Data::Waiting, CommandStatus::Idle));

        later.try_recv().unwrap().answer(Ok(GhLogin::LoggedOut));
        cx.run_until_parked();
        assert_eq!(panel.read_with(cx, Picker::status), (Data::Ready(GhLogin::LoggedOut), CommandStatus::Idle));
        assert!(calls.is_empty() && later.is_empty());
    }

    #[gpui_kit::test]
    fn changing_sessions_at_the_same_key_cancels_the_first_read(cx: &mut TestAppContext) {
        let (panel, mut calls, cx) = stand_in::open(cx, Picker::new);
        let first = calls.try_recv().unwrap();
        let (other, mut later) = stand_in::connection();
        panel.update(cx, |picker, cx| {
            picker.hub = Hub::caught_up_on(&other);
            picker.api = picker.hub.client();
            cx.notify();
        });
        cx.run_until_parked();
        assert!(first.is_cancelled());
        later.try_recv().unwrap().answer(Ok(GhLogin::LoggedOut));
        cx.run_until_parked();
        assert_eq!(panel.read_with(cx, Picker::status), (Data::Ready(GhLogin::LoggedOut), CommandStatus::Idle));
        assert!(calls.is_empty() && later.is_empty());
    }

    #[gpui_kit::test]
    fn a_menu_choice_uses_the_current_connection_and_its_refusal_is_shown(cx: &mut TestAppContext) {
        let (panel, mut calls, cx) = stand_in::open(cx, Picker::new);
        calls.try_recv().unwrap().answer(Ok(GhLogin::LoggedOut));
        cx.run_until_parked();
        let (next, mut later) = stand_in::connection();
        let save = panel.update(cx, |picker, cx| {
            let (login, save) = picker.shown.clone().unwrap();
            login.set(GhLogin::NotInstalled, cx);
            picker.hub.carry_on_to(&next);
            save.start("use this login", picker.api.connect_gh(), cx);
            save
        });
        let command = later.try_recv().unwrap();
        assert!(calls.is_empty());
        cx.run_until_parked();
        later.try_recv().unwrap().answer(Ok(GhLogin::LoggedOut));
        cx.run_until_parked();
        assert_eq!(panel.read_with(cx, Picker::status), (Data::Ready(GhLogin::LoggedOut), CommandStatus::Waiting));
        panel.update(cx, |picker, cx| save.start("use this login", picker.api.connect_gh(), cx));
        assert!(later.is_empty());
        command.answer(Ok(ConnectGh::Invalid("Try again".into())));
        cx.run_until_parked();
        assert!(panel.read_with(cx, Picker::status).1.failure().is_some());
    }

    #[gpui_kit::test]
    fn a_successful_edit_restarts_a_query_already_under_way(cx: &mut TestAppContext) {
        let (panel, mut calls, cx) = stand_in::open(cx, Picker::new);
        let earlier = calls.try_recv().unwrap();
        panel.update(cx, |picker, cx| {
            let (login, save) = picker.shown.clone().unwrap();
            save.start_then(
                "use this login",
                picker.api.connect_gh(),
                move |(), cx| login.refresh_after_change(cx),
                cx,
            );
        });
        calls.try_recv().unwrap().answer(Ok(ConnectGh::Connected));
        cx.run_until_parked();
        assert!(earlier.is_cancelled());
        calls.try_recv().unwrap().answer(Ok(GhLogin::LoggedOut));
        cx.run_until_parked();
        assert_eq!(panel.read_with(cx, Picker::status), (Data::Ready(GhLogin::LoggedOut), CommandStatus::Idle));
    }
}
