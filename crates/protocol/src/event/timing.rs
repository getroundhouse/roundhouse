use serde::{Deserialize, Serialize};
#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum EventClock {
    #[n(1)]
    Hub,
    #[n(2)]
    Worker,
    #[serde(other)]
    #[n(3)]
    Unknown,
}

/// The first observation, on the reporting machine's clock. Only the hub sequence orders events.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct EventTiming {
    #[n(1)]
    pub occurred_at_ms: i64,
    #[n(2)]
    pub clock: EventClock,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[n(3)]
    pub replayed: bool,
}

impl EventTiming {
    pub fn hub(occurred_at_ms: i64) -> Self {
        Self { occurred_at_ms, clock: EventClock::Hub, replayed: false }
    }
}
