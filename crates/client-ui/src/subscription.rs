use std::ops::Deref;
use std::rc::Rc;
use std::sync::Arc;

use client_core::ListWatch;
use gpui_kit::{App, Context, ElementId, Task, Window};
use rrpc::{Apply, Message, Read};

/// The key identifies the control. Changing the read replaces the subscription.
/// For a list kept outside the drawing, use [`SubscriptionHandle::new`].
pub fn use_subscription<S, U>(
    key: impl Into<ElementId>,
    read: Read<S, U>,
    window: &mut Window,
    cx: &mut App,
) -> SubscriptionHandle<S>
where
    S: Message + Sync + Apply<U>,
    U: Message,
{
    let watch = window.use_keyed_state(key, cx, |_, cx| SubscriptionHandle::new(read.clone(), cx));
    if !watch.read(cx).accepts(&read) {
        watch.update(cx, |watch, cx| *watch = SubscriptionHandle::new(read, cx));
    }
    watch.read(cx).clone()
}

/// A list the hub keeps up to date, for one part of a screen that draws again at each change. It reads as the
/// [`ListWatch`] it holds. The hub stops sending the list once nothing on this device is following it.
pub struct SubscriptionHandle<S>(Rc<Following<S>>);

struct Following<S> {
    list: ListWatch<S>,
    _redraw: Task<()>,
}

impl<S: Message + Sync> SubscriptionHandle<S> {
    /// Follows at once, and draws the view making it again at each change.
    pub fn new<U: Message, V: 'static>(read: Read<S, U>, cx: &mut Context<V>) -> Self
    where
        S: Apply<U>,
    {
        let list = ListWatch::new(read);
        let changed = list.changed().clone();
        let redraw = cx.spawn(async move |this, cx| {
            while changed.recv_async().await.is_ok() {
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        });
        Self(Rc::new(Following { list, _redraw: redraw }))
    }
}

/// Hands the view what [`ListWatch::fresh`] says at once and after each change, until the task is dropped.
pub fn follow_list<S: 'static, V: 'static>(
    list: ListWatch<S>,
    cx: &mut Context<V>,
    mut changed: impl FnMut(&mut V, rrpc::Result<Option<Arc<S>>>, &mut Context<V>) + 'static,
) -> Task<()> {
    cx.spawn(async move |this, cx| {
        while this.update(cx, |view, cx| changed(view, list.fresh(), cx)).is_ok()
            && list.changed().recv_async().await.is_ok()
        {}
    })
}

impl<S> Clone for SubscriptionHandle<S> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<S> Deref for SubscriptionHandle<S> {
    type Target = ListWatch<S>;

    fn deref(&self) -> &ListWatch<S> {
        &self.0.list
    }
}

#[cfg(test)]
mod tests {
    use client_core::Hub;
    use client_core::stand_in_hub::{self, Feed};
    use gpui_kit::{IntoElement, Render, TestAppContext, div};
    use protocol::client::projects::{ProjectList, ProjectsClient, Summary};
    use protocol::client::v7::ClientToHub;
    use protocol::model::Rev;
    use rrpc::{Delivery, Link, Opening, Pending, Request, Result};

    use super::*;
    use crate::stand_in;

    type Lists = flume::Sender<Result<Delivery>>;

    /// Hands over each subscription it's asked for, for the test to send the lists.
    struct Followed(flume::Sender<Lists>);

    impl Link for Followed {
        fn enqueue(&self, _: Request) -> Result<Pending<Vec<u8>>> {
            panic!("unexpected call")
        }

        fn exchange(&self, _: Request) -> rrpc::Task<'_, Opening> {
            let (send, lists) = flume::unbounded();
            self.0.send(send).unwrap();
            Box::pin(async move {
                let Delivery::Value(initial, through) =
                    lists.recv_async().await.map_err(|_| rrpc::Error::Disconnected)??
                else {
                    return Err(rrpc::Error::Malformed);
                };
                Ok(Opening::Accepted { initial, through, next: Some(Box::new(Feed(lists))) })
            })
        }
    }

    fn named(name: &str, revision: u64) -> ProjectList {
        let project = Summary { id: "roundhouse".into(), name: name.into(), aws: None };
        ProjectList { through: Rev::new(revision), projects: vec![project] }
    }

    fn sent(lists: &Lists, list: &ProjectList) {
        lists.send(Ok(Delivery::Value(rrpc::encode(list).unwrap(), list.through.get()))).unwrap();
    }

    struct Panel {
        projects: Option<SubscriptionHandle<ProjectList>>,
        drawn: Option<Arc<ProjectList>>,
    }

    impl Render for Panel {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            self.drawn = self.projects.as_ref().and_then(|projects| projects.fresh().unwrap());
            div()
        }
    }

    fn connected(cx: &TestAppContext) -> (Hub, flume::Receiver<Lists>) {
        let (followed, subscriptions) = flume::unbounded();
        let background = cx.background_executor.clone();
        let connection = stand_in_hub::reading_on(ClientToHub::client(Followed(followed)), move |work| {
            Box::new(background.spawn(work))
        });
        (Hub::caught_up_on(&connection), subscriptions)
    }

    #[gpui_kit::test]
    fn each_change_is_drawn_until_the_last_reader_leaves(cx: &mut TestAppContext) {
        let (hub, subscriptions) = connected(cx);
        let (panel, cx) = stand_in::window(cx, |cx| Panel {
            projects: Some(SubscriptionHandle::new(hub.client::<ProjectsClient>().summaries(), cx)),
            drawn: None,
        });
        let lists = subscriptions.try_recv().unwrap();
        assert_eq!(panel.read_with(cx, |panel, _| panel.drawn.clone()), None);

        for list in [named("Alpha", 1), named("Beta", 2)] {
            sent(&lists, &list);
            cx.run_until_parked();
            assert_eq!(panel.read_with(cx, |panel, _| panel.drawn.as_deref().cloned()), Some(list));
        }

        let other = panel.read_with(cx, |panel, _| panel.projects.clone());
        panel.update(cx, |panel, _| panel.projects = None);
        cx.run_until_parked();
        assert!(!lists.is_disconnected(), "another reader still follows it");
        drop(other);
        cx.run_until_parked();
        assert!(lists.is_disconnected());
        assert!(subscriptions.is_empty(), "every reader shared one subscription");
    }

    struct Projects {
        api: ProjectsClient,
        drawn: Result<Option<Arc<ProjectList>>>,
    }

    struct Progress {
        api: ProjectsClient,
        id: &'static str,
    }

    impl Render for Progress {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let _progress = use_subscription("progress", self.api.progress(self.id.into()), window, cx);
            div()
        }
    }

    #[gpui_kit::test]
    fn changing_the_request_replaces_a_pending_watch_at_the_same_key(cx: &mut TestAppContext) {
        let (hub, reads) = connected(cx);
        let (panel, cx) = stand_in::window(cx, |_| Progress { api: hub.client(), id: "first" });
        let first = reads.try_recv().unwrap();
        let mut select = |id| {
            panel.update(cx, |panel, cx| {
                panel.id = id;
                cx.notify();
            });
            cx.run_until_parked();
        };
        select("first");
        assert!(reads.is_empty() && !first.is_disconnected());
        select("second");
        assert!(first.is_disconnected());
        let second = reads.try_recv().unwrap();
        assert!(!second.is_disconnected() && reads.is_empty());
    }

    impl Render for Projects {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            self.drawn = use_subscription("projects", self.api.summaries(), window, cx).fresh();
            div()
        }
    }

    #[gpui_kit::test]
    fn the_same_key_switches_sessions_and_rejects_a_retired_client(cx: &mut TestAppContext) {
        let (first, earlier) = connected(cx);
        let (second, later) = connected(cx);
        let (panel, cx) = stand_in::window(cx, |_| Projects { api: first.client(), drawn: Ok(None) });
        let drawn = |panel: &Projects, _: &App| panel.drawn.clone();
        let alpha = named("Alpha", 2);
        let beta = named("Beta", 1);
        let old = earlier.try_recv().unwrap();
        sent(&old, &alpha);
        cx.run_until_parked();
        assert_eq!(panel.read_with(cx, drawn), Ok(Some(Arc::new(alpha))));

        panel.update(cx, |panel, cx| {
            panel.api = second.client();
            cx.notify();
        });
        cx.run_until_parked();
        assert_eq!(panel.read_with(cx, drawn), Ok(None));
        let new = later.try_recv().unwrap();
        sent(&new, &beta);
        cx.run_until_parked();
        assert_eq!(panel.read_with(cx, drawn), Ok(Some(Arc::new(beta))));

        assert!(old.is_disconnected());
        let retired = first.client();
        let (legacy, _) = stand_in_hub::pipe(|_| stand_in_hub::Does::Nothing);
        first.carry_on_to(&legacy);
        panel.update(cx, |panel, cx| {
            panel.api = retired;
            cx.notify();
        });
        cx.run_until_parked();
        assert_eq!(panel.read_with(cx, drawn), Err(rrpc::Error::Unauthorized));
    }
}
