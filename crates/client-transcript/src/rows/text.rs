//! Wherever a text is, it's known by [`crate::find::view_id`], from its first word to its record, so what it was parsed
//! as while it was written carries over to its record.

use gpui_kit::{AnyElement, ElementId, Window};
use protocol::event::{LinkedImage, SkippedImage};

use super::around::{BlockAround, TextHere};
use super::tools::Toggle;
use super::{InRow, Shared};
use crate::find::Part;
use crate::texts::{Among, Draws, Of, Place, TextAt, Written};

/// Draws `text` at the [`place`] its part gives it.
pub(super) fn written(toggle: &Toggle, part: Part, text: &str, area: Option<ElementId>, draws: Draws) -> AnyElement {
    let (id, find, shared) = ((toggle.key.clone(), part), toggle.find, toggle.shared);
    from_blocks(&Written { area, ..Written::found(place(toggle, part), &id, find, text) }, draws, shared)
}

/// Dimmed from its byte `unheard_from` on, if it was read out loud and not heard from there. It can't be copied whole
/// until all of it is here.
pub(super) fn reply(
    toggle: &Toggle,
    text: &str,
    images: &[LinkedImage],
    skipped: &[SkippedImage],
    drawing: &BlockAround,
    window: &Window,
) -> AnyElement {
    let (id, find, shared) = ((toggle.key.clone(), Part::Text), toggle.find, toggle.shared);
    let written =
        Written { dimmed_from: drawing.unheard_from, ..Written::found(place(toggle, Part::Text), &id, find, text) };
    let draws = shared.agent_text_with(Of::Event(toggle.seq), (images, skipped));
    let prose = from_blocks(&written, draws, shared);
    if drawing.text == TextHere::Start {
        return prose;
    }
    shared.selection.with_reply_menu(toggle.key.element("reply"), prose, text, window)
}

impl Shared {
    pub(super) fn agent_text(&self, of: Of) -> Draws {
        self.agent_text_with(of, (&[], &[]))
    }

    fn agent_text_with(&self, of: Of, images: (&[LinkedImage], &[SkippedImage])) -> Draws {
        Draws::agent(&self.linked, &self.references, of, images, self.selection.file_links.as_ref())
    }
}

/// Nested in a call's row, it's the next text that call nests, so a row makes its nested texts in the order it shows
/// them.
pub(in crate::rows) fn place(toggle: &Toggle, part: Part) -> Place {
    match toggle.in_row {
        InRow::Own(block) => Place::At(TextAt { of: Of::Event(toggle.seq), block, among: among(part) }),
        InRow::Nested(block) => Place::NextNested { seq: toggle.seq, block },
    }
}

/// A reply's text and a thought are all their blocks draw. A call's own text goes before what the call nests if the
/// call shows it first, as it does what went wrong and what a subagent was asked, and after otherwise.
fn among(part: Part) -> Among {
    if matches!(part, Part::Text | Part::Thinking) {
        Among::Only
    } else if matches!(part, Part::Error | Part::Asked) {
        Among::Before(part)
    } else {
        Among::After(part)
    }
}

pub(super) fn from_blocks(written: &Written<'_>, draws: Draws, shared: &Shared) -> AnyElement {
    shared.texts.draw(&shared.selection, written, draws)
}

#[cfg(test)]
mod tests {
    use super::{Among, Part, among};

    /// A call's texts go in the order it shows them: what went wrong, under its line, what a subagent was asked, what
    /// the call nests, and then what the call itself opens to, such as a command, what it printed, and a subagent's
    /// report.
    #[test]
    fn a_call_s_texts_go_in_the_order_it_shows_them() {
        let places = [
            among(Part::Error),
            among(Part::Asked),
            Among::Nested(0),
            Among::Nested(usize::MAX),
            among(Part::Command),
            among(Part::Output),
            among(Part::Report),
        ];

        assert!(places.is_sorted(), "{places:?}");
        assert!(among(Part::Question) < among(Part::Answered), "and what was answered to a question goes after it");
        assert_eq!(among(Part::Text), Among::Only, "and a reply's is its block's only text");
    }
}
