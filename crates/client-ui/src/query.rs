use client_core::{Data, Hub};
use gpui_kit::{App, AppContext as _, Context, ElementId, Entity, Task, Window};
use rrpc::{Client, Message, PendingQuery, Query};

/// Something one part of a screen reads from the hub. Once every clone has gone, a read still going is cancelled.
pub struct QueryHandle<T: 'static>(Entity<Reading<T>>);

struct Reading<T> {
    data: Data<T>,
    send: Box<dyn Fn() -> PendingQuery<T>>,
    /// The read under way. Dropping it cancels the query.
    task: Option<Task<()>>,
}

/// Reads as it's first drawn, and keeps the answer for as long as what's being drawn stays in sight. A view that
/// scrolls or closes parts of itself holds a [`QueryHandle::new`] instead.
pub fn use_query<C, T>(
    key: impl Into<ElementId>,
    hub: &Hub,
    call: impl Fn(C) -> Query<T> + 'static,
    window: &mut Window,
    cx: &mut App,
) -> QueryHandle<T>
where
    C: From<Client>,
    T: Message,
{
    QueryHandle(window.use_keyed_state(key, cx, |_, cx| Reading::new(hub, call, cx)))
}

impl<T: Message> QueryHandle<T> {
    /// Reads at once, and draws the view making it again at each change.
    pub fn new<C, V>(hub: &Hub, call: impl Fn(C) -> Query<T> + 'static, cx: &mut Context<V>) -> Self
    where
        C: From<Client>,
        V: 'static,
    {
        let reading = cx.new(|cx| Reading::new(hub, call, cx));
        cx.observe(&reading, |_, _, cx| cx.notify()).detach();
        Self(reading)
    }

    pub fn read<'a>(&self, cx: &'a App) -> &'a Data<T> {
        &self.0.read(cx).data
    }

    pub fn is_reading(&self, cx: &App) -> bool {
        self.0.read(cx).task.is_some()
    }

    /// Does nothing while it's still being read. What came last stays until the new answer does.
    pub fn refresh(&self, cx: &mut App) {
        self.0.update(cx, |reading, cx| {
            if reading.task.is_none() {
                reading.start(cx);
                cx.notify();
            }
        });
    }

    /// Takes a newer value that came another way, such as in the answer to a change.
    pub fn set(&self, value: T, cx: &mut App) {
        self.0.update(cx, |reading, cx| {
            (reading.data, reading.task) = (Data::Ready(value), None);
            cx.notify();
        });
    }
}

impl<T> Clone for QueryHandle<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T: Message> Reading<T> {
    fn new<C: From<Client>>(hub: &Hub, call: impl Fn(C) -> Query<T> + 'static, cx: &mut Context<Self>) -> Self {
        let hub = hub.clone();
        let mut reading = Self { data: Data::Waiting, send: Box::new(move || hub.send(&call)), task: None };
        reading.start(cx);
        reading
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        let reply = (self.send)();
        self.task = Some(cx.spawn(async move |this, cx| {
            let answer = reply.await;
            let _ = this.update(cx, |this, cx| {
                (this.data, this.task) = (answer.into(), None);
                cx.notify();
            });
        }));
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{IntoElement, Render, TestAppContext, VisualTestContext, div};
    use protocol::client::github_accounts::GithubLoginsClient;
    use protocol::model::GhLogin;
    use rrpc::Error;

    use super::*;
    use crate::stand_in;

    struct Panel {
        login: Option<QueryHandle<GhLogin>>,
        drawn: (Data<GhLogin>, bool),
    }

    impl Panel {
        fn new(hub: &Hub, cx: &mut Context<Self>) -> Self {
            let login = QueryHandle::new(hub, |api: GithubLoginsClient| api.gh_login(), cx);
            Self { login: Some(login), drawn: (Data::Waiting, false) }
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
}
