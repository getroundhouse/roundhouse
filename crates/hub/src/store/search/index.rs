use rusqlite::Connection;
use rusqlite::functions::FunctionFlags;

/// The trigger needs the same character mapping as the query on every connection that can write an event.
pub(in crate::store) fn register(conn: &Connection) -> rusqlite::Result<()> {
    conn.create_scalar_function(
        "transcript_lower",
        1,
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC | FunctionFlags::SQLITE_INNOCUOUS,
        |ctx| Ok(folded(ctx.get_raw(0).as_str()?)),
    )
}

/// Match Needle's per-character lowercase mapping even where SQLite folds Unicode differently.
fn folded(text: &str) -> String {
    text.chars().flat_map(char::to_lowercase).collect()
}

/// With detail=none FTS only knows which trigrams occur. A subset still admits every true match.
/// Quote each token so punctuation, spaces and FTS operators stay literal.
pub(super) fn terms(query: &str) -> Option<String> {
    let chars: Vec<_> = folded(query).chars().collect();
    if query.chars().take(3).count() < 3 || chars.contains(&'\0') {
        return None;
    }
    // Bound the number of FTS terms for a long pasted query. Rust still verifies the entire string.
    let step = (chars.len() - 2).div_ceil(32);
    let tokens: Vec<_> = chars
        .windows(3)
        .step_by(step)
        .map(|w| {
            let gram = w.iter().collect::<String>().replace('"', "\"\"");
            format!("\"{gram}\"")
        })
        .collect();
    Some(tokens.join(" AND "))
}
