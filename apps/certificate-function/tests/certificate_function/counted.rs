use std::sync::Arc;

use certificate_function::AFTER_AN_ORDER_MS;
use parking_lot::Mutex;
use public_address::Answer;
use tracing::field::{Field, Visit};
use tracing::{Event, Subscriber};
use tracing_subscriber::layer::{Context, Layer, SubscriberExt as _};

use crate::stand_ins::{Hub, function, on};

/// Whether each certificate was a renewal, read from the log as the alarm in `infra/certificate-function.tf` does.
#[derive(Clone, Default)]
struct Counted(Arc<Mutex<Vec<(String, bool)>>>);

impl Counted {
    fn renewals(&self, hub: &Hub) -> Vec<bool> {
        let hub = hub.name().to_string();
        self.0.lock().iter().filter(|(counted, _)| *counted == hub).map(|(_, renewal)| *renewal).collect()
    }
}

impl<S: Subscriber> Layer<S> for Counted {
    fn on_event(&self, event: &Event<'_>, _: Context<'_, S>) {
        if event.metadata().name() == "certificate_function.issued" {
            let mut line = Line::default();
            event.record(&mut line);
            self.0.lock().push((line.hub, line.renewal.unwrap()));
        }
    }
}

#[derive(Default)]
struct Line {
    hub: String,
    renewal: Option<bool>,
}

impl Visit for Line {
    fn record_bool(&mut self, field: &Field, value: bool) {
        if field.name() == "renewal" {
            self.renewal = Some(value);
        }
    }

    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        if field.name() == "hub" {
            self.hub = format!("{value:?}");
        }
    }
}

#[tokio::test]
async fn a_certificate_is_counted_once_even_if_the_hub_never_collects_it() {
    let counted = Counted::default();
    // For the whole process, since tracing can miss events when only one thread has a subscriber.
    tracing::subscriber::set_global_default(tracing_subscriber::registry().with(counted.clone())).unwrap();
    let function = function();
    let mut hub = Hub::new(200);

    while function.authority.orders.lock().first().is_none_or(|order| order.finished_with.is_none()) {
        assert!(matches!(hub.asks(&function, on(b"request")).await, Answer::NotYet { .. }));
    }
    assert_eq!(counted.renewals(&hub), [false]);

    hub.asks_until_answered(&function, on(b"request")).await;
    hub.asks(&function, on(b"request")).await;
    assert_eq!(counted.renewals(&hub), [false]);

    hub.now_ms += AFTER_AN_ORDER_MS;
    hub.asks_until_answered(&function, on(b"renewal")).await;
    assert_eq!(counted.renewals(&hub), [false, true]);
}
