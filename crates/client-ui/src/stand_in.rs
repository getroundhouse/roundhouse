//! A hub that leaves each call waiting until the test answers it, and a view that asks it.

use std::time::Instant;

use client_core::{Hub, stand_in_hub};
use gpui_kit::{
    AppContext as _, Context, Entity, IntoElement, Render, StyleRefinement, Styled as _, TestAppContext,
    VisualTestContext, Window,
};
use protocol::client::v7::ClientToHub;
use rrpc::{Error, Link, Message, Opening, Pending, Request, Result, Task};
use tokio::sync::{mpsc, oneshot};

pub(crate) struct Call(oneshot::Sender<Result<Vec<u8>>>);

impl Call {
    pub(crate) fn answer(self, answer: Result<impl Message>) {
        self.0.send(answer.and_then(rrpc::encode)).unwrap();
    }

    pub(crate) fn is_cancelled(&self) -> bool {
        self.0.is_closed()
    }
}

struct Asked(mpsc::UnboundedSender<Call>);

impl Link for Asked {
    fn enqueue(&self, _: Request) -> Result<Pending<Vec<u8>>> {
        let (answer, answered) = oneshot::channel();
        self.0.send(Call(answer)).unwrap();
        let reply = async move { answered.await.map_err(|_| Error::Disconnected)? };
        Ok(Pending::new(Instant::now(), Box::pin(reply)))
    }

    fn exchange(&self, _: Request) -> Task<'_, Opening> {
        panic!("unexpected subscription")
    }
}

/// GPUI draws a cached view again only when that view is told to.
struct Cached<V>(Entity<V>);

impl<V: Render> Render for Cached<V> {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.0.clone().cached(StyleRefinement::default().size_full())
    }
}

pub(crate) fn connection() -> (client_core::Connection, mpsc::UnboundedReceiver<Call>) {
    let (asked, calls) = mpsc::unbounded_channel();
    (stand_in_hub::sending_to(ClientToHub::client(Asked(asked))), calls)
}

/// A window on the view `make` makes, and the calls it makes to its hub.
pub(crate) fn open<V: Render>(
    cx: &mut TestAppContext,
    make: impl FnOnce(&Hub, &mut Context<V>) -> V,
) -> (Entity<V>, mpsc::UnboundedReceiver<Call>, &mut VisualTestContext) {
    let (connection, calls) = connection();
    let hub = Hub::caught_up_on(&connection);
    let (view, cx) = window(cx, |cx| make(&hub, cx));
    (view, calls, cx)
}

pub(crate) fn window<V: Render>(
    cx: &mut TestAppContext,
    make: impl FnOnce(&mut Context<V>) -> V,
) -> (Entity<V>, &mut VisualTestContext) {
    cx.update(gpui_kit::init);
    let (page, cx) = cx.add_window_view(|_, cx| Cached(cx.new(make)));
    let view = page.read_with(cx, |page, _| page.0.clone());
    cx.run_until_parked();
    (view, cx)
}
