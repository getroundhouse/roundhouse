use protocol::find::transcript::{Term, TranscriptQuery, Typos};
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
    literal(&folded(query).chars().collect::<Vec<_>>())
}

fn literal(chars: &[char]) -> Option<String> {
    if chars.len() < 3 || chars.contains(&'\0') {
        return None;
    }
    // Bound the number of FTS terms for a long pasted query. Rust still verifies the entire string.
    let step = (chars.len() - 2).div_ceil(32);
    Some(chars.windows(3).step_by(step).map(quoted).collect::<Vec<_>>().join(" AND "))
}

fn quoted(chars: &[char]) -> String {
    let gram = chars.iter().collect::<String>().replace('"', "\"\"");
    format!("\"{gram}\"")
}

/// Require evidence of each word separately. Shorter terms still participate in the final check.
/// Only take a few words from a long paste to bound the size of SQLite's expression.
pub(super) fn candidates(query: &TranscriptQuery) -> Option<String> {
    let filters: Vec<_> = query.terms().iter().filter_map(filter).take(4).collect();
    (!filters.is_empty()).then(|| filters.join(" AND "))
}

fn filter(term: &Term) -> Option<String> {
    let chars = term.folded();
    let mut alternatives = Vec::new();
    match term.typos() {
        Typos::Literal => return literal(chars),
        Typos::Swap => {
            alternatives.push(literal(chars)?);
            swaps(chars, 0..chars.len() - 1, &mut alternatives);
        }
        Typos::SwapOrMissingLetter => {
            // Inserting a letter in a five-letter query leaves the first or last three intact.
            alternatives.extend([quoted(&chars[..3]), quoted(&chars[2..])]);
            swaps(chars, 1..3, &mut alternatives);
        }
        Typos::OneEdit => {
            // For six or more letters, dropping the trigrams touching one letter always
            // leaves at least one. This covers a substitution, insertion or deletion.
            // An edit outside the first nine letters can't invalidate that prefix.
            let prefix = &chars[..chars.len().min(9)];
            for at in 2..prefix.len() - 2 {
                let intact = prefix[..at].windows(3).chain(prefix[at + 1..].windows(3));
                alternatives.push(intact.map(quoted).collect::<Vec<_>>().join(" AND "));
            }
            // A swap can spoil four trigrams. Swaps at either end already leave
            // the opposite end intact, so only the inner ones need their own clauses.
            swaps(prefix, 2..prefix.len() - 3, &mut alternatives);
        }
    }
    Some(format!("({})", alternatives.join(" OR ")))
}

fn swaps(chars: &[char], positions: std::ops::Range<usize>, alternatives: &mut Vec<String>) {
    let mut swapped = chars.to_vec();
    for at in positions {
        swapped.swap(at, at + 1);
        alternatives.extend(literal(&swapped));
        swapped.swap(at, at + 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::OneValue;

    #[test]
    fn the_first_pass_requires_the_trigrams_of_each_word_as_typed() {
        let query = TranscriptQuery::new("MCP hub").unwrap().without_typos();
        assert_eq!(candidates(&query).as_deref(), Some(r#""mcp" AND "hub""#));
    }

    #[test]
    fn the_index_keeps_every_permitted_edit_at_every_position() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE VIRTUAL TABLE grams USING fts5(text, tokenize='trigram case_sensitive 1', detail=none)",
        )
        .unwrap();
        for word in ["abc", "abcd", "abcde", "abcdef", "abcdefg", "abcdefgh", "abcdefghi", "abcdefghijk"] {
            let query = TranscriptQuery::new(word).unwrap();
            let filter = candidates(&query).unwrap();
            let mut variants = vec![word.to_owned()];
            for at in 0..word.len() {
                if at + 1 < word.len() {
                    let mut swapped = word.as_bytes().to_vec();
                    swapped.swap(at, at + 1);
                    variants.push(String::from_utf8(swapped).unwrap());
                }
                if word.len() >= 6 {
                    for replacement in ["", "ø"] {
                        variants.push(format!("{}{replacement}{}", &word[..at], &word[at + 1..]));
                    }
                }
                if word.len() >= 5 {
                    variants.push(format!("{}ø{}", &word[..at], &word[at..]));
                }
            }
            conn.execute("DELETE FROM grams", []).unwrap();
            for variant in &variants {
                assert!(query.in_message(variant).is_some(), "{word} {variant}");
                conn.execute("INSERT INTO grams (text) VALUES (?1)", [variant]).unwrap();
            }
            let count = conn
                .query_row("SELECT count(*) FROM grams WHERE grams MATCH ?1", [&filter], OneValue::read::<usize>)
                .unwrap();
            assert_eq!(count, variants.len(), "{word} {filter}");
        }
    }
}
