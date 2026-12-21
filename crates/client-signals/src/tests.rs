use std::collections::HashSet;

use telemetry_sdk::client::definitions::Value;

use super::SIGNALS;

#[test]
fn names_are_unique_and_every_carried_event_has_a_definition() {
    let names = |all: Vec<&str>| all.len() == all.iter().collect::<HashSet<_>>().len();
    assert!(names(SIGNALS.events.iter().map(|e| e.name.as_str()).collect()));
    assert!(names(SIGNALS.spans.iter().map(|s| s.name.as_str()).collect()));
    assert!(names(SIGNALS.metrics.iter().map(|m| m.name.as_str()).collect()));
    for span in &SIGNALS.spans {
        for name in &span.events {
            assert!(SIGNALS.event(name).is_some(), "missing event {name} on {}", span.name);
        }
    }
    for attributes in SIGNALS.events.iter().map(|e| &e.attributes).chain(SIGNALS.spans.iter().map(|s| &s.attributes)) {
        assert!(names(attributes.iter().map(|a| a.name.as_str()).collect()));
        for attribute in attributes {
            match &attribute.value {
                Value::OneOf(values) => assert!(!values.is_empty()),
                Value::IntOneOf(values) => assert!(!values.is_empty()),
                Value::Bool | Value::Int | Value::Uuid => {}
            }
        }
    }
}
