/// Prose folds spaces and tabs. A soft break also counts as a space unless it wraps East Asian text.
pub(super) fn append(out: &mut String, text: &str, trim_start: bool) {
    let mut space = false;
    let mut wrapped = false;
    let start = out.len();
    for c in text.chars() {
        if matches!(c, ' ' | '\t' | '\n' | '\r') {
            space = true;
            wrapped |= matches!(c, '\n' | '\r');
            continue;
        }
        if space {
            let between_wide = wrapped && wide(c) && out[start..].ends_with(wide);
            if !(between_wide || trim_start && start == out.len()) {
                out.push(' ');
            }
            space = false;
            wrapped = false;
        }
        out.push(c);
    }
    if space && !(trim_start && start == out.len()) {
        out.push(' ');
    }
}

/// The ranges gpui-kit's Markdown parser joins. Korean still uses spaces between words.
fn wide(c: char) -> bool {
    matches!(u32::from(c),
        0x2E80..=0x2FFF | 0x3000..=0x303E | 0x3041..=0x312F | 0x3190..=0x33FF
        | 0x3400..=0x4DBF | 0x4E00..=0xA4CF | 0xF900..=0xFAFF | 0xFE30..=0xFE4F
        | 0xFF01..=0xFF9F | 0xFFE0..=0xFFE6 | 0x1AFF0..=0x1B2FF | 0x20000..=0x3FFFD
    )
}
