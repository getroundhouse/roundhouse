//! The catalog is only worth reading if the database agrees with it, so each table, type, signal and example is run
//! against the schema the hub creates, with the helpers an agent's SQL uses.

use duckdb::Connection;
use serde_json::Value;

use super::catalog;

fn database() -> Connection {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch(include_str!("../schema.sql")).unwrap();
    db.execute_batch(include_str!("../query/helpers.sql")).unwrap();
    db
}

fn full_tables() -> Vec<Value> {
    let names: Vec<_> = catalog(None, None).unwrap().iter().map(|t| t["name"].as_str().unwrap().to_string()).collect();
    names.iter().map(|name| catalog(Some(name), None).unwrap().remove(0)).collect()
}

fn items<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value[key].as_array().map_or(&[][..], Vec::as_slice)
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap()
}

#[test]
fn each_tables_columns_and_types_are_the_ones_the_database_has() {
    let db = database();
    for table in full_tables() {
        let name = text(&table, "name");
        let mut query = db.prepare("SELECT name, type FROM pragma_table_info(?) ORDER BY cid").unwrap();
        let actual: Vec<(String, String)> = query
            .query_map([name], |row| Ok((row.get("name")?, row.get("type")?)))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        let described: Vec<_> = items(&table, "columns")
            .iter()
            .map(|c| (text(c, "name").to_string(), text(c, "type").to_string()))
            .collect();
        assert_eq!(described, actual, "{name}");
    }
}

#[tokio::test]
async fn every_example_runs_on_the_restricted_reader() {
    let store = crate::Store::default();
    let caller = "agent".into();
    for table in full_tables() {
        for sql in items(&table, "examples") {
            let sql = sql.as_str().unwrap();
            store.query(&caller, sql.into(), vec![]).await.unwrap_or_else(|e| panic!("{e:?}\n{sql}"));
        }
    }
}

#[test]
fn every_predicate_selects_rows_and_every_attribute_expression_has_the_type_it_names() {
    let db = database();
    for table in full_tables() {
        let name = text(&table, "name");
        for signal in items(&table, "signals") {
            let predicate = text(signal, "predicate");
            let count = format!("SELECT count(*) FROM {name} WHERE {predicate}");
            let none: i64 =
                db.query_row(&count, [], |row| row.get("count_star()")).unwrap_or_else(|e| panic!("{e}\n{count}"));
            assert_eq!(none, 0);
            for attribute in items(signal, "attributes") {
                let (sql, expected) = (text(attribute, "sql"), text(attribute, "type"));
                let describe =
                    format!("SELECT column_type FROM (DESCRIBE SELECT {sql} AS value FROM {name} WHERE {predicate})");
                let actual: String = db
                    .query_row(&describe, [], |row| row.get("column_type"))
                    .unwrap_or_else(|e| panic!("{e}\n{describe}"));
                assert_eq!(actual, expected, "{name} {sql}");
            }
        }
    }
}
