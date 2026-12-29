use protocol::link::Link;
use protocol::model::SessionId;
use serde_json::{Value, json};

use crate::{Attribute, Attributes, Block, Coverage, Entry, Group};

/// The clipboard adds the chat link that a transcript page carries in its header.
pub fn copied(chat: &SessionId, row: &Entry, time: impl Fn(i64) -> String) -> String {
    let mut result = event(row, time);
    result["chat"] = json!(Link::Session(chat.clone()).to_string());
    result.to_string()
}

pub fn event(row: &Entry, time: impl Fn(i64) -> String) -> Value {
    event_with_block_limit(row, usize::MAX, &time)
}

pub fn event_with_block_limit(row: &Entry, limit: usize, time: &impl Fn(i64) -> String) -> Value {
    let mut attributes = row.fact.attributes();
    for (_, field) in &mut attributes {
        if let Attribute::Blocks(slice) = field {
            *slice = &slice[..limit.min(slice.len())];
        }
    }
    let mut event = json!({
        "seq": row.seq,
        "at": time(row.at_ms),
        "source": row.fact.source().key(),
        "kind": row.fact.kind(),
        "category": row.fact.category().key(),
    });
    event["data"] = fields(attributes, time);
    if let Some(run) = row.run {
        event["run"] = json!(format!("r{run}"));
    }
    if row.subagent {
        event["subagent"] = json!(true);
    }
    if let Some(timing) = row.timing {
        event["occurred_at"] = json!(time(timing.occurred_at_ms));
        event["clock"] = json!(timing.clock);
        if timing.replayed {
            event["replayed"] = json!(true);
        }
    }
    if let Some(comparison) = row.derived {
        let mut derived = json!({
            "last_supply_seq":comparison.last_supply_seq,
            "supplied_at":time(comparison.supplied_at_ms),
            "expires_at":time(comparison.expires_at_ms),
            "recorded_minus_expiry_ms":comparison.recorded_minus_expiry_ms,
        });
        if let Some(interval) = comparison.refresh_interval_ms {
            derived["refresh_interval_ms"] = json!(interval);
        }
        event["derived"] = derived;
    }
    event
}

pub fn coverage(value: Coverage, time: &impl Fn(i64) -> String) -> Value {
    fields(Group::Coverage(&value).attributes(), time)
}

pub fn blocks(slice: &[Block], time: &impl Fn(i64) -> String) -> Value {
    Value::Array(slice.iter().map(|block| fields(block.attributes(), time)).collect())
}

fn fields(attributes: Attributes<'_>, time: &impl Fn(i64) -> String) -> Value {
    let mut data = serde_json::Map::new();
    for (key, attribute) in attributes {
        let value = match attribute {
            Attribute::Count(n) => json!(n),
            Attribute::Index(n) => json!(n),
            Attribute::Code(n) => json!(n),
            Attribute::Flag(flag) => json!(flag),
            Attribute::Time(ms) => json!(time(ms)),
            Attribute::Setting(id) => json!(id.as_str()),
            Attribute::Turns(turns) => json!(turns),
            Attribute::Choice(name) => json!(name),
            Attribute::Group(group) => fields(group.attributes(), time),
            Attribute::Blocks(list) => blocks(list, time),
        };
        data.insert(key.into(), value);
    }
    Value::Object(data)
}
