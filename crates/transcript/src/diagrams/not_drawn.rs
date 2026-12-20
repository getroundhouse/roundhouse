//! Why a diagram is its code, said under it, so a mistake isn't taken for a diagram the agent meant as code.

use merman::RenderError;

use super::drawing::DEADLINE;

/// The renderer's own words for a mistake start by naming its parser, such as `flowchart-v2`, which says nothing to
/// the person.
const PARSERS_NAME: &str = "Diagram parse error (";

const UNSUPPORTED: &str = "merman.parse.unsupported_diagram";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum NotDrawn {
    /// What the renderer says is wrong, on the line of the diagram it says, when it says one.
    Mistake {
        line: Option<usize>,
        words: String,
    },
    /// A kind of diagram this doesn't draw, as Mermaid names it.
    Kind(String),
    TooLong,
    TooSlow,
    /// Nothing says why, such as when the renderer panicked.
    Unsaid,
}

impl NotDrawn {
    pub(super) fn of(error: &RenderError, text: &str) -> Self {
        let RenderError::Parse(diagnostic) = error else {
            return if matches!(error, RenderError::Cancelled(_)) { Self::TooSlow } else { Self::Unsaid };
        };
        let details = diagnostic.terminal_diagnostic_details();
        match details.diagram_type {
            Some(kind) if details.code == UNSUPPORTED => Self::Kind(kind),
            _ => {
                let before = details.span.and_then(|span| text.get(..span.start));
                let line = before.map(|before| before.matches('\n').count() + 1);
                Self::Mistake { line, words: own_words(&diagnostic.terminal_safe_message()) }
            }
        }
    }

    /// What the line under the code says after `Not drawn`, which is nothing when nothing says why.
    pub(crate) fn said(&self) -> String {
        match self {
            Self::Mistake { line: Some(line), words } => format!("Line {line}: {words}"),
            Self::Mistake { line: None, words } => words.clone(),
            Self::Kind(kind) => format!("Roundhouse doesn't draw {kind} diagrams"),
            Self::TooLong => "Too long to draw".to_string(),
            Self::TooSlow => format!("Took over {} seconds to draw", DEADLINE.as_secs()),
            Self::Unsaid => String::new(),
        }
    }
}

fn own_words(message: &str) -> String {
    let named = message.strip_prefix(PARSERS_NAME).and_then(|named| named.split_once("): "));
    named.map_or(message, |(_, words)| words).to_string()
}
