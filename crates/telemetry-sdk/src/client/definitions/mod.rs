//! The signal types a client can export and a hub can describe.

mod attribute;
mod signals;

pub(super) use attribute::admits;
pub use attribute::{Attribute, Value};
pub use signals::{Definitions, Event, Metric, MetricKind, Span};
