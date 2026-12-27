use std::borrow::Cow;

/// Each run of whitespace, line breaks included, is one space, with none at either end, and control characters and
/// those [`hides`] are gone. It stops at the limit, so a long text costs no more than its start.
pub fn one_line(text: &str, most: usize) -> String {
    let mut line = String::new();
    let (mut chars, mut gap) = (0, false);
    for c in text.chars() {
        if c.is_whitespace() {
            gap = chars > 0;
            continue;
        }
        if c.is_control() || hides(c) {
            continue;
        }
        let needs = if gap { 2 } else { 1 };
        if chars + needs > most {
            break;
        }
        if gap {
            line.push(' ');
            gap = false;
        }
        line.push(c);
        chars += needs;
    }
    line
}

/// The first line of `text` with anything on it, tidied as [`one_line`] tidies it, and cut at a word with `…` if it's
/// longer than `most` characters. `None` if no line has anything on it.
pub fn first_line(text: &str, most: usize) -> Option<String> {
    let line = text.split(breaks_line).map(|line| one_line(line, usize::MAX)).find(|line| !line.is_empty())?;
    let (start, cut) = start_of(&line, most);
    if !cut {
        return Some(line);
    }
    let shortened = start.rsplit_once(' ').map_or(start, |(start, _)| start);
    Some(format!("{}…", shortened.trim_end()))
}

/// The start of `text`, at most `most` whole characters, and whether that's less than all of it.
pub fn start_of(text: &str, most: usize) -> (&str, bool) {
    match text.char_indices().nth(most) {
        Some((end, _)) => (&text[..end], true),
        None => (text, false),
    }
}

/// `text` with each character that shows as nothing or reorders the rest spelled out, for what a person approves
/// exactly as it is.
pub fn nothing_hidden(text: &str) -> Cow<'_, str> {
    let hidden = |c: char| (c.is_control() && !matches!(c, '\n' | '\t')) || hides(c);
    if !text.contains(hidden) {
        return Cow::Borrowed(text);
    }
    let mut shown = String::with_capacity(text.len());
    for c in text.chars() {
        if hidden(c) { shown.extend(c.escape_unicode()) } else { shown.push(c) }
    }
    Cow::Owned(shown)
}

/// Characters that show as nothing or reorder what follows them: bidirectional controls, which can make a row read
/// backwards, and zero-width spaces, which can make a title look empty. Joiners stay, since emoji and some scripts
/// need them.
pub(super) fn hides(c: char) -> bool {
    matches!(
        c,
        '\u{061C}' | '\u{200B}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2064}'
            | '\u{2066}'..='\u{2069}' | '\u{FEFF}'
    )
}

/// Everything Unicode counts as a line break, not only `\n`, so a lone `\r` or a line separator can't hide a second
/// line.
pub(super) fn breaks_line(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{0B}' | '\u{0C}' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

#[cfg(test)]
mod tests {
    use super::nothing_hidden;

    #[test]
    fn what_a_person_approves_shows_every_character_it_has() {
        assert_eq!(nothing_hidden("ls\n\tpwd é"), "ls\n\tpwd é");
        assert_eq!(nothing_hidden("ls \u{202E}fr- mr\r"), "ls \\u{202e}fr- mr\\u{d}");
    }
}
