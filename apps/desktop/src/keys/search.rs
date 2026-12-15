use super::catalog::{Entry, Section};

#[derive(Clone, Copy)]
pub(crate) enum Row {
    Heading(usize),
    Shortcut(usize, usize),
    Note(&'static str),
}

pub(crate) fn results(sections: &[Section], query: &str) -> Vec<Row> {
    let query = query.trim().to_lowercase();
    let keys = tokens(&query);
    let mut rows = Vec::new();
    for (i, section) in sections.iter().enumerate() {
        let all = section.title.to_lowercase().contains(&query)
            || section.aliases.iter().any(|name| name.starts_with(&query));
        let mut found =
            section.rows.iter().enumerate().filter(|(_, entry)| all || matches(entry, &query, &keys)).peekable();
        if found.peek().is_none() {
            continue;
        }
        rows.push(Row::Heading(i));
        rows.extend(found.map(|(j, _)| Row::Shortcut(i, j)));
        if all && let Some(note) = section.note {
            rows.push(Row::Note(note));
        }
    }
    rows
}

fn matches(entry: &Entry, query: &str, keys: &[String]) -> bool {
    entry.name.to_lowercase().contains(query)
        || entry.keys.iter().any(|binding| {
            let parts = tokens(binding);
            parts == keys || (keys.len() == 1 && parts.contains(&keys[0]))
        })
}

/// Match words, platform symbols and the guide's spelling in any modifier order. Keep a final + or - as a key.
fn tokens(text: &str) -> Vec<String> {
    let text = text
        .replace('⌃', " ctrl ")
        .replace('⌥', " alt ")
        .replace('⇧', " shift ")
        .replace('⌘', " cmd ")
        .replace('↑', " up ")
        .replace('↓', " down ")
        .replace('→', " right ")
        .replace('←', " left ")
        .replace('⏎', " enter ")
        .replace('⌫', " backspace ")
        .replace('`', " backtick ")
        .replace("page up", "pageup")
        .replace("page down", "pagedown");
    let mut parts = Vec::new();
    if text.ends_with(['+', '-']) {
        parts.push(text[text.len() - 1..].to_owned());
    }
    for part in text.split([' ', '-', '+']).filter(|s| !s.is_empty()) {
        let token = match part {
            "command" => "cmd",
            "control" => "ctrl",
            "option" | "opt" => "alt",
            "esc" => "escape",
            "return" => "enter",
            "grave" => "backtick",
            "period" => ".",
            "comma" => ",",
            other => other,
        };
        parts.push(token.to_owned());
    }
    parts.sort_unstable();
    parts
}
