use std::ops::Deref;
use std::rc::Rc;

use client_core::{Hub, ListWatch};
use gpui_kit::{App, Context, ElementId, Task, Window};
use rrpc::{Apply, Client, Message, Read};

/// A list the hub keeps up to date, for one part of a screen that draws again at each change. It reads as the
/// [`ListWatch`] it holds. The hub stops sending the list once nothing on this device is following it.
pub struct SubscriptionHandle<S>(Rc<Following<S>>);

struct Following<S> {
    list: ListWatch<S>,
    _redraw: Task<()>,
}

/// Follows the list for as long as what's being drawn stays in sight. A view that scrolls or closes parts of itself,
/// or reads the list outside its drawing, holds a [`SubscriptionHandle::new`] instead.
pub fn use_subscription<C, S, U>(
    key: impl Into<ElementId>,
    hub: &Hub,
    call: impl Fn(C) -> Read<S, U> + Send + Sync + 'static,
    window: &mut Window,
    cx: &mut App,
) -> SubscriptionHandle<S>
where
    C: From<Client>,
    S: Message + Sync + Apply<U>,
    U: Message,
{
    window.use_keyed_state(key, cx, |_, cx| SubscriptionHandle::new(hub, call, cx)).read(cx).clone()
}

impl<S: Message + Sync> SubscriptionHandle<S> {
    /// Follows at once, and draws the view making it again at each change.
    pub fn new<C, U, V>(hub: &Hub, call: impl Fn(C) -> Read<S, U> + Send + Sync + 'static, cx: &mut Context<V>) -> Self
    where
        C: From<Client>,
        S: Apply<U>,
        U: Message,
        V: 'static,
    {
        let list = hub.watch(call);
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
    use std::sync::Arc;

    use client_core::stand_in_hub;
    use gpui_kit::{IntoElement, Render, TestAppContext, div};
    use protocol::client::projects::{ProjectList, ProjectsClient, Summary};
    use protocol::client::v7::ClientToHub;
    use protocol::model::Rev;
    use rrpc::{Delivery, Generation, Incoming, Link, Opening, Pending, Request, Result};
    use tokio::sync::mpsc;

    use super::*;
    use crate::stand_in;

    struct Connected;

    impl Generation for Connected {
        fn current(&self) -> bool {
            true
        }

        fn ended(&self) -> rrpc::Task<'_, ()> {
            Box::pin(std::future::pending())
        }
    }

    struct Changes(mpsc::UnboundedReceiver<ProjectList>);

    impl Incoming for Changes {
        fn generation(&self) -> Result<Arc<dyn Generation>> {
            Ok(Arc::new(Connected))
        }

        fn ready(&self) -> bool {
            true
        }

        fn next(&mut self) -> rrpc::Task<'_, Delivery> {
            Box::pin(async {
                let list = self.0.recv().await.ok_or(rrpc::Error::Disconnected)?;
                Ok(Delivery::Value(rrpc::encode(&list)?, list.through.get()))
            })
        }
    }

    /// Hands over each subscription it's asked for, for the test to send the lists.
    struct Followed(mpsc::UnboundedSender<mpsc::UnboundedSender<ProjectList>>);

    impl Link for Followed {
        fn enqueue(&self, _: Request) -> Result<Pending<Vec<u8>>> {
            panic!("unexpected call")
        }

        fn exchange(&self, _: Request) -> rrpc::Task<'_, Opening> {
            let (send, mut lists) = mpsc::unbounded_channel();
            self.0.send(send).unwrap();
            Box::pin(async move {
                let first = lists.recv().await.ok_or(rrpc::Error::Disconnected)?;
                let (initial, through) = (rrpc::encode(&first)?, first.through.get());
                Ok(Opening::Accepted { initial, through, next: Some(Box::new(Changes(lists))) })
            })
        }
    }

    fn named(name: &str, revision: u64) -> ProjectList {
        let project = Summary { id: "roundhouse".into(), name: name.into() };
        ProjectList { through: Rev::new(revision), projects: vec![project] }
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

    #[gpui_kit::test]
    fn each_change_is_drawn_until_the_last_reader_leaves(cx: &mut TestAppContext) {
        let (followed, mut subscriptions) = mpsc::unbounded_channel();
        let background = cx.background_executor.clone();
        let connection = stand_in_hub::reading_on(ClientToHub::client(Followed(followed)), move |work| {
            Box::new(background.spawn(work))
        });
        let hub = Hub::caught_up_on(&connection);
        let (panel, cx) = stand_in::window(cx, |cx| Panel {
            projects: Some(SubscriptionHandle::new(&hub, |api: ProjectsClient| api.summaries(), cx)),
            drawn: None,
        });
        let lists = subscriptions.try_recv().unwrap();
        assert_eq!(panel.read_with(cx, |panel, _| panel.drawn.clone()), None);

        for list in [named("Alpha", 1), named("Beta", 2)] {
            lists.send(list.clone()).unwrap();
            cx.run_until_parked();
            assert_eq!(panel.read_with(cx, |panel, _| panel.drawn.as_deref().cloned()), Some(list));
        }

        let other = panel.read_with(cx, |panel, _| panel.projects.clone());
        panel.update(cx, |panel, _| panel.projects = None);
        cx.run_until_parked();
        assert!(!lists.is_closed(), "another reader still follows it");
        drop(other);
        cx.run_until_parked();
        assert!(lists.is_closed());
        assert!(subscriptions.is_empty(), "every reader shared one subscription");
    }
}
