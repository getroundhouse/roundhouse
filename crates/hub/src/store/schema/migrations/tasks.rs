use rusqlite::Transaction;

use crate::store::StoreError;

/// The kind every task listed before the hub kept kinds was, and which the hub read such a task as. Events are found
/// through the index of kinds, a session at a time, and only a list with a task that has no kind is written. What isn't
/// JSON, or isn't a list of objects, is left as it is.
pub(super) fn kinds_given(tx: &Transaction<'_>) -> Result<(), StoreError> {
    let events = format!(
        "UPDATE events SET body = json_set(body, '$.tasks', json({given}))
             WHERE session_id IN (SELECT id FROM sessions) AND kind = 'agent_tasks' AND {lacking}",
        given = given("body, '$.tasks'"),
        lacking = lacking("body", "body, '$.tasks'"),
    );
    let sessions = format!(
        "UPDATE sessions SET background_tasks = {given} WHERE {lacking}",
        given = given("background_tasks"),
        lacking = lacking("background_tasks", "background_tasks"),
    );
    tx.execute_batch(&format!("{events};\n{sessions};"))?;
    Ok(())
}

/// SQL for `list` with each task lacking a kind given `command`, as text, since what a subquery gives loses its being
/// JSON. Every task in it is an object, as [`lacking`] has it.
fn given(list: &str) -> String {
    format!(
        "(SELECT json_group_array(CASE
                WHEN json_type(task.value, '$.kind') IS NULL THEN json_set(task.value, '$.kind', 'command')
                ELSE json(task.value)
            END ORDER BY task.key)
            FROM json_each({list}) AS task)"
    )
}

/// A `CASE`, which SQLite reads in its order, where it may read the terms of an `AND` in any, so nothing reads as JSON
/// what isn't, which would fail the migration.
fn lacking(text: &str, list: &str) -> String {
    format!(
        "CASE
            WHEN json_valid({text}) IS NOT 1 THEN 0
            WHEN json_type({list}) IS NOT 'array' THEN 0
            WHEN EXISTS (SELECT 1 FROM json_each({list}) AS task WHERE task.type <> 'object') THEN 0
            ELSE EXISTS (SELECT 1 FROM json_each({list}) AS task WHERE json_type(task.value, '$.kind') IS NULL)
        END"
    )
}
