use gpui_kit::base::actions::{SelectDown, SelectLeft, SelectRight, SelectUp};
use gpui_kit::base::input::{SelectToNextWordEnd, SelectToPreviousWordStart};
use gpui_kit::{Action, App, Div, InteractiveElement as _, Window};
use unicode_segmentation::UnicodeSegmentation as _;

use super::super::places::in_a_word;
use super::super::{End, Selection};
use super::lines::Run;
use super::sight::ToDo;
use crate::stops::Within;
use crate::texts::{Leaves, Of, TextAt, TextKey};

/// Back is left or up, and on is right or down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Back,
    On,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Step {
    /// As a person sees one.
    Character(Way),
    Word(Way),
    Line(Way),
    /// To the start of the first text at this place, or after it in what draws it.
    Start(TextAt),
}

/// Each thing is for the end it was for, so once anything else moves that end, it's left behind, and nothing else has
/// to let go of it.
#[derive(Default)]
pub(in crate::selection) struct Keyed {
    pub(super) run: Option<Run>,
    pub(super) to_do: Option<ToDo>,
    /// The end being brought into view, once a key has moved it.
    pub(super) revealing: Option<End>,
}

#[derive(Debug, PartialEq)]
pub(super) enum Tried {
    /// In a run of moves up and down if it was one.
    Moved(End, Option<Run>),
    Past(Way),
    NotDrawn,
    /// What it goes to isn't drawn, in what this says.
    Elsewhere(Of),
    Nowhere,
}

impl Selection {
    /// Gives `view` the moving keys' actions, which are the actions a text box takes to move the end of what's selected
    /// in it.
    pub(in crate::selection) fn with_moving_keys(&self, view: Div) -> Div {
        (view.on_action(self.moving::<SelectLeft>(Step::Character(Way::Back))))
            .on_action(self.moving::<SelectRight>(Step::Character(Way::On)))
            .on_action(self.moving::<SelectToPreviousWordStart>(Step::Word(Way::Back)))
            .on_action(self.moving::<SelectToNextWordEnd>(Step::Word(Way::On)))
            .on_action(self.moving::<SelectUp>(Step::Line(Way::Back)))
            .on_action(self.moving::<SelectDown>(Step::Line(Way::On)))
    }

    /// If anything's selected, or a press has left a place to start from, for a view to say where a step from it goes.
    pub(crate) fn far_end(&self) -> Option<(TextAt, Within)> {
        let far = self.inner.borrow().ends.as_ref()?.1.clone();
        let within = if far.leaf == 0 && far.byte == 0 { Within::Start } else { Within::Into };
        Some((self.texts.place_of(&far.text)?, within))
    }

    /// Moves the end of what's selected that moved last to the start of the first text at `at`, or after it in what
    /// draws it, once that's drawn.
    pub(crate) fn move_to_start_of(&self, at: TextAt, window: &mut Window, cx: &mut App) {
        self.step(Step::Start(at), window, cx);
    }

    fn moving<A: Action>(&self, step: Step) -> impl Fn(&A, &mut Window, &mut App) + 'static {
        let selection = self.clone();
        move |_, window, cx| selection.step(step, window, cx)
    }

    /// Moves the end of what's selected that moved last by `step`, where there's an end to move. Otherwise it leaves
    /// the key to whatever else takes it. A move that has to wait for what's drawn goes on once it has been, as `sight`
    /// says.
    pub(super) fn step(&self, step: Step, window: &mut Window, cx: &mut App) {
        let ends = self.inner.borrow().ends.clone();
        let Some((anchor, far)) = ends.and_then(|(anchor, far)| Some((anchor, self.in_its_text(&far)?))) else {
            cx.propagate();
            return;
        };
        let mut selecting = self.inner.borrow_mut();
        // A key held down repeats while what it moved to waits for what scrolls the texts to scroll, and goes on with
        // that.
        if selecting.keyed.to_do.as_ref().is_some_and(|to_do| to_do.waits_to(&far, step)) {
            return;
        }
        // As a place in what its text shows now, so a move that waits finds it where it is.
        selecting.set(Some((anchor, far.clone())));
        selecting.drag = None;
        selecting.keyed.to_do = Some(ToDo::moving(far, step));
        drop(selecting);
        // What's left to do, what scrolls the texts does as the next frame starts.
        self.go_on_by_keys();
        window.refresh();
    }

    /// `past` says whether what scrolls the texts has scrolled past those drawn when it was first tried, which can
    /// leave the end undrawn.
    pub(super) fn try_move(&self, end: &End, step: Step, past: bool) -> Tried {
        let Some(leaves) = self.texts.leaves_of(&end.text) else { return Tried::Nowhere };
        let Some(text) = leaves.leaf(end.leaf) else { return Tried::Nowhere };
        let (way, beside) = match step {
            Step::Character(way) => (way, character_beside(text, end.byte, way)),
            Step::Word(way) => (way, word_beside(text, end.byte, way)),
            Step::Line(way) => return self.line_beside(end, way, past),
            Step::Start(at) => {
                return match self.texts.first_at(at) {
                    Some(text) => Tried::Moved(End { text, leaf: 0, byte: 0 }, None),
                    None => Tried::Elsewhere(at.of),
                };
            }
        };
        if let Some(byte) = beside {
            return Tried::Moved(End { byte, ..end.clone() }, None);
        }
        let (edge, leaves) = match self.across_the_edge(end, &leaves, way, past) {
            Ok(edge) => edge,
            Err(tried) => return tried,
        };
        // From the edge of a paragraph, or of any other leaf, a word goes to the start of the last word of the one
        // before or the end of the first word of the one after, or that leaf's edge if it has none, as in any text.
        let word = matches!(step, Step::Word(_)).then(|| word_beside(leaves.leaf(edge.leaf)?, edge.byte, way));
        Tried::Moved(word.flatten().map_or(edge.clone(), |byte| End { byte, ..edge }), None)
    }

    /// Into another text, it goes only from a text that's drawn to one that's drawn, since the rows between two drawn
    /// are drawn too, so it doesn't pass a text in a row never drawn, which isn't held.
    fn across_the_edge(&self, end: &End, leaves: &Leaves, way: Way, past: bool) -> Result<(End, Leaves), Tried> {
        let last = leaves.last_leaf().ok_or(Tried::Nowhere)?;
        let in_this = match way {
            Way::Back => end.leaf.checked_sub(1),
            Way::On => (end.leaf < last).then_some(end.leaf + 1),
        };
        let (text, leaf, leaves) = if let Some(leaf) = in_this {
            (end.text.clone(), leaf, leaves.clone())
        } else {
            let drawn = |text: &TextKey| self.inner.borrow().drawn.iter().any(|drawn| drawn.text == *text);
            if !past && !drawn(&end.text) {
                return Err(Tried::NotDrawn);
            }
            let at = self.texts.place_of(&end.text).ok_or(Tried::Nowhere)?;
            let (text, leaves) = self.texts.beside(at, way).filter(|(text, _)| drawn(text)).ok_or(Tried::Past(way))?;
            let leaf = match way {
                Way::Back => leaves.last_leaf().ok_or(Tried::Nowhere)?,
                Way::On => 0,
            };
            (text, leaf, leaves)
        };
        let byte = match way {
            Way::Back => leaves.leaf(leaf).map_or(0, str::len),
            Way::On => 0,
        };
        Ok((End { text, leaf, byte }, leaves))
    }

    pub(super) fn moved_to(&self, end: End, run: Option<Run>) {
        {
            let mut selecting = self.inner.borrow_mut();
            let Some((anchor, _)) = selecting.ends.clone() else { return };
            selecting.set(Some((anchor, end.clone())));
            selecting.keyed.run = run;
        }
        self.bring_into_view(end);
    }

    /// A text can show less than it did when the end was put there, once it's parsed again, and an end can be past its
    /// text's end, as selecting everything puts it.
    fn in_its_text(&self, end: &End) -> Option<End> {
        let leaves = self.texts.leaves_of(&end.text)?;
        let last = leaves.last_leaf()?;
        let (leaf, byte) = if end.leaf > last { (last, usize::MAX) } else { (end.leaf, end.byte) };
        let text = leaves.leaf(leaf)?;
        let byte = text.floor_char_boundary(byte.min(text.len()));
        Some(End { text: end.text.clone(), leaf, byte })
    }
}

/// A character being what a person sees as one, such as a letter with its accent.
pub(super) fn character_beside(text: &str, byte: usize, way: Way) -> Option<usize> {
    match way {
        Way::Back => text[..byte].graphemes(true).next_back().map(|before| byte - before.len()),
        Way::On => text[byte..].graphemes(true).next().map(|after| byte + after.len()),
    }
}

/// Past what isn't in a word between. A place in a word goes to that word's start or end, and with no word that way,
/// it's the text's edge.
pub(super) fn word_beside(text: &str, byte: usize, way: Way) -> Option<usize> {
    let moved = match way {
        Way::Back => {
            let before = &text[..byte];
            let gap = before.chars().rev().take_while(|c| !in_a_word(*c)).map(char::len_utf8).sum::<usize>();
            let word = before[..byte - gap].chars().rev().take_while(|c| in_a_word(*c)).map(char::len_utf8);
            byte - gap - word.sum::<usize>()
        }
        Way::On => {
            let after = &text[byte..];
            let gap = after.chars().take_while(|c| !in_a_word(*c)).map(char::len_utf8).sum::<usize>();
            let word = after[gap..].chars().take_while(|c| in_a_word(*c)).map(char::len_utf8);
            byte + gap + word.sum::<usize>()
        }
    };
    (moved != byte).then_some(moved)
}
