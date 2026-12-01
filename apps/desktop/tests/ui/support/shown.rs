#![cfg(test)]

use gpui_kit::AppContext as _;
use gpui_kit::base::test_support::{TextSnapshot, snapshots, texts};
use gpui_kit::test::ElementSnapshot;

use super::Ui;

/// Characters of each text, so a long line, such as an agent's reply, doesn't hide the rest.
const EACH_AT_MOST: usize = 80;
/// Bytes of them all, so a failure's message stays a few lines of a CI log.
const ALL_AT_MOST: usize = 4096;
const BETWEEN: &str = " | ";

impl Ui<'_> {
    /// The texts the kit painted, then the labels the window gives assistive apps, since the kit notes nothing else of
    /// what the app draws as plain text. It draws the whole window first, since the kit notes only what a frame paints.
    pub(crate) fn texts_shown(&mut self) -> String {
        let shown = self.cx.update_window(self.handle, |_, window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
            let painted = texts(window).into_iter().filter(TextSnapshot::visible).map(|text| text.text().to_string());
            let mut elements: Vec<_> = snapshots(window).into_iter().filter(ElementSnapshot::visible).collect();
            elements.sort_by(|a, b| {
                let (a, b) = (a.bounds().origin, b.bounds().origin);
                a.y.cmp(&b.y).then(a.x.cmp(&b.x))
            });
            let labelled = elements.iter().filter_map(|element| {
                let label = element.label()?;
                Some(match element.value().filter(|value| !value.is_empty()) {
                    Some(value) => format!("{label}: {value}"),
                    None => label.to_string(),
                })
            });
            painted.chain(labelled).collect::<Vec<_>>()
        });
        let shown = joined(shown.unwrap_or_default());
        if shown.is_empty() { "the window shows nothing".to_string() } else { format!("the window shows {shown}") }
    }
}

fn joined(texts: Vec<String>) -> String {
    let mut joined = String::new();
    for text in texts {
        let line = cut_short(&text.split_whitespace().collect::<Vec<_>>().join(" "));
        if line.is_empty() {
            continue;
        }
        if joined.len() + BETWEEN.len() + line.len() > ALL_AT_MOST {
            joined.push_str(BETWEEN);
            joined.push('…');
            break;
        }
        if !joined.is_empty() {
            joined.push_str(BETWEEN);
        }
        joined.push_str(&line);
    }
    joined
}

fn cut_short(line: &str) -> String {
    match line.char_indices().nth(EACH_AT_MOST) {
        Some((at, _)) => format!("{}…", &line[..at]),
        None => line.to_string(),
    }
}
