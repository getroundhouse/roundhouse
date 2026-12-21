use std::collections::{HashMap, HashSet};

use client_signals::SIGNALS;
use serde_json::Value;

use super::catalog;

fn all(table: Option<&str>, search: Option<&str>) -> Vec<Value> {
    catalog(table, search).unwrap()
}

fn array<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value[key].as_array().map_or(&[][..], Vec::as_slice)
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or_default()
}

fn named<'a>(items: &'a [Value], name: &str) -> &'a Value {
    items.iter().find(|item| text(item, "name") == name).unwrap_or_else(|| panic!("no {name}"))
}

fn names(items: &[Value]) -> Vec<&str> {
    items.iter().map(|item| text(item, "name")).collect()
}

#[test]
fn the_directory_lists_every_table_the_schema_creates_without_their_detail() {
    let schema: HashSet<_> = include_str!("../schema.sql")
        .lines()
        .filter_map(|line| line.strip_prefix("CREATE TABLE IF NOT EXISTS "))
        .filter_map(|rest| rest.split_whitespace().next())
        .collect();

    let directory = all(None, None);

    assert_eq!(names(&directory).into_iter().collect::<HashSet<_>>(), schema);
    assert_eq!(directory.len(), schema.len());
    for table in &directory {
        for detail in ["columns", "signals", "joins", "examples"] {
            assert!(table.get(detail).is_none(), "{} lists {detail}", text(table, "name"));
        }
    }
}

#[test]
fn one_table_comes_back_in_full_and_an_unknown_one_is_refused() {
    let tables = all(Some("client_logs"), None);

    assert_eq!(names(&tables), ["client_logs"]);
    for detail in ["columns", "signals", "joins", "examples"] {
        assert!(!array(&tables[0], detail).is_empty(), "client_logs has no {detail}");
    }
    assert!(catalog(Some("client_log"), None).is_none());
    assert!(catalog(Some("CLIENT_LOGS"), Some("device")).is_none());
}

#[test]
fn searching_for_recognition_finds_the_stall_flag_and_the_recognition_spans() {
    let logs = all(Some("client_logs"), Some("recognition"));

    let stalled = named(array(&logs[0], "signals"), "dictation.stalled");
    let flag = named(array(stalled, "attributes"), "recognition");
    assert_eq!(text(flag, "sql"), "attributes.get_bool('recognition')");
    assert_eq!(text(flag, "type"), "BOOLEAN");
    assert_eq!(text(stalled, "predicate"), "event_name = 'dictation.stalled'");
    assert!(array(&logs[0], "joins").iter().any(|join| text(join, "table") == "client_spans"));
    assert!(array(&logs[0], "examples").iter().any(|sql| sql.as_str().unwrap().contains("get_bool('recognition')")));

    let everywhere = all(None, Some("recognition"));
    let spans = array(named(&everywhere, "client_spans"), "signals");
    assert!(names(spans).contains(&"recognition.live") && names(spans).contains(&"recognition.finalize"));
}

#[test]
fn a_search_ignores_case_matches_the_text_literally_and_can_find_nothing() {
    assert_eq!(all(None, Some("RECOGNITION")), all(None, Some("recognition")));
    assert!(all(None, Some("dictation.stall.")).is_empty());
    assert!(all(None, Some("no such telemetry")).is_empty());
    assert!(all(Some("client_metrics"), Some("recognition.live")).is_empty());
    assert_eq!(names(&all(Some("client_batches"), Some("device"))), ["client_batches"]);
}

#[test]
fn a_matching_signal_keeps_every_attribute_and_another_keeps_only_the_ones_that_match() {
    let progress = |search| {
        let tables = all(Some("client_logs"), Some(search));
        array(named(array(&tables[0], "signals"), "dictation.progress"), "attributes").len()
    };

    let defined = SIGNALS.event("dictation.progress").unwrap().attributes.len();

    assert_eq!(progress("dictation.progress"), defined);
    assert_eq!(progress("audio_age_ms"), 1);
}

#[test]
fn a_column_match_keeps_the_column_and_leaves_the_signals_out() {
    let tables = all(Some("client_logs"), Some("trace_id"));

    assert_eq!(names(array(&tables[0], "columns")), ["trace_id"]);
    assert!(tables[0].get("signals").is_none());
}

#[test]
fn every_declared_signal_is_listed_in_the_tables_that_store_it() {
    let full = |name| all(Some(name), None).remove(0);
    let (logs, spans, span_events) = (full("client_logs"), full("client_spans"), full("client_span_events"));
    let (metrics, summaries) = (full("client_metrics"), full("client_metric_summaries"));

    assert_eq!(array(&logs, "signals").len(), SIGNALS.events.len());
    for event in &SIGNALS.events {
        let signal = named(array(&logs, "signals"), &event.name);
        assert_eq!(array(signal, "attributes").len(), event.attributes.len(), "{}", event.name);
        assert_eq!(text(signal, "kind"), "event");
    }
    assert_eq!(array(&spans, "signals").len(), SIGNALS.spans.len());
    for span in &SIGNALS.spans {
        let signal = named(array(&spans, "signals"), &span.name);
        assert_eq!(array(signal, "attributes").len(), span.attributes.len(), "{}", span.name);
        for event in &span.events {
            assert_eq!(text(named(array(&span_events, "signals"), event), "kind"), "span_event");
        }
    }
    for table in [&metrics, &summaries] {
        assert_eq!(array(table, "signals").len(), SIGNALS.metrics.len());
        for metric in &SIGNALS.metrics {
            let signal = named(array(table, "signals"), &metric.name);
            assert_eq!(text(signal, "unit"), metric.unit);
            assert!(["gauge", "histogram"].contains(&text(signal, "metric_kind")));
        }
    }
}

#[test]
fn every_table_follows_the_output_schema_and_its_joins_and_clocks_name_real_columns() {
    let tables: Vec<_> = all(None, None).iter().map(|header| all(Some(text(header, "name")), None).remove(0)).collect();
    let columns: HashMap<_, HashSet<_>> =
        tables.iter().map(|t| (text(t, "name"), names(array(t, "columns")).into_iter().collect())).collect();

    for table in &tables {
        let name = text(table, "name");
        let own = &columns[name];
        let keys = ["name", "description", "time_column", "receipt_column", "retention", "coverage"];
        let detail = ["columns", "signals", "joins", "examples"];
        only(table, &[&keys[..], &detail[..]].concat(), &["name", "description", "retention", "coverage"]);
        for clock in ["time_column", "receipt_column"] {
            assert!(table.get(clock).is_none() || own.contains(text(table, clock)), "{name}.{clock}");
        }
        assert_eq!(array(table, "columns").len(), own.len(), "{name} repeats a column");
        array(table, "columns").iter().for_each(check_column);
        array(table, "signals").iter().for_each(check_signal);
        for join in array(table, "joins") {
            only(join, &["table", "keys", "description"], &["table", "description"]);
            let other = &columns[text(join, "table")];
            for key in array(join, "keys").iter().map(|key| key.as_str().unwrap()) {
                assert!(own.contains(key) && other.contains(key), "{name} joins {} on {key}", text(join, "table"));
            }
        }
    }
}

fn check_column(column: &Value) {
    only(column, &["name", "type", "description", "unit"], &["name", "type", "description"]);
}

fn check_signal(signal: &Value) {
    let allowed = ["kind", "name", "description", "predicate", "unit", "metric_kind", "attributes"];
    only(signal, &allowed, &["kind", "name", "description", "predicate"]);
    assert!(["event", "span", "span_event", "metric"].contains(&text(signal, "kind")));
    for attribute in array(signal, "attributes") {
        only(attribute, &["name", "type", "description", "unit", "sql"], &["name", "type", "description", "sql"]);
    }
}

fn only(value: &Value, allowed: &[&str], required: &[&str]) {
    let object = value.as_object().unwrap();
    assert!(object.keys().all(|key| allowed.contains(&key.as_str())), "{value}");
    assert!(required.iter().all(|key| !text(value, key).is_empty()), "{value}");
}
