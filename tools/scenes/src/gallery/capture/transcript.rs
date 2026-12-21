use std::collections::BTreeMap;
use std::sync::Arc;

use client_core::Hub;
use gpui_kit::PlatformTextSystem;
use protocol::client::reader::{Document, Matches, Order};
use test_hub::TestHub;

use super::{open, selected_pane};
use crate::gallery::screens::FOCUS;
use crate::gallery::steps::Step;
pub(crate) struct FoundBothWays {
    pub(crate) query: String,
    pub(crate) drawn: BTreeMap<String, usize>,
    pub(crate) counted: BTreeMap<String, usize>,
}

pub(crate) fn found_both_ways(
    hub: fn() -> TestHub,
    queries: &[&str],
    text_system: &Arc<dyn PlatformTextSystem>,
) -> Vec<FoundBothWays> {
    // What a text has of a query is the same however wide the window is.
    let (_dir, mut app) = open(Some(hub), &[], false, text_system);
    app.step(&Step::Select(FOCUS));
    let transcript = app.cx.update(|cx| selected_pane(app.view.read(cx)).and_then(|pane| pane.read(cx).transcript()));
    let transcript = transcript.expect("the chat");
    app.wait("the saved transcript", |_, cx| transcript.read(cx).log().complete());
    let (hub, document) = app.cx.update(|cx| {
        let view = transcript.read(cx);
        assert!(view.log().holds_every_event(), "sample should fit in one window");
        let chat = view.session_id().clone();
        (app.view.read(cx).hub().clone(), Document { chat, child: None })
    });
    let found = queries
        .iter()
        .map(|query| {
            let from_hub = destinations(&hub, &document, query);
            let local = app.cx.update(|cx| transcript.read(cx).found_by_item(query));
            assert_eq!(from_hub, local, "Find destinations for {query:?}");
            let (drawn, counted) = app
                .cx
                .update_window(app.handle, |_, window, cx| {
                    transcript.update(cx, |t, cx| t.found_both_ways(query, window, cx))
                })
                .unwrap();
            FoundBothWays { query: (*query).to_string(), drawn, counted }
        })
        .collect();
    app.close();
    found
}

pub(crate) fn copied_whole(
    hub: fn() -> TestHub,
    calls: &[&'static str],
    text_system: &Arc<dyn PlatformTextSystem>,
) -> String {
    let (_dir, mut app) = open(Some(hub), &[], false, text_system);
    app.step(&Step::Select(FOCUS));
    for label in calls {
        app.step(&Step::Open(label));
    }
    let transcript = app.cx.update(|cx| selected_pane(app.view.read(cx)).and_then(|pane| pane.read(cx).transcript()));
    let copied = app.cx.update(|cx| transcript.expect("the chat").read(cx).all_as_copied());
    app.close();
    copied
}

fn destinations(hub: &Hub, document: &Document, query: &str) -> BTreeMap<Order, usize> {
    let mut counts = BTreeMap::new();
    let result = hub.find_transcript(document.clone(), query.into()).wait().unwrap();
    let Matches::Found { hits, .. } = result else { panic!("{result:?}") };
    for hit in hits {
        *counts.entry(hit.order).or_default() += usize::try_from(hit.count).unwrap();
    }
    counts
}
