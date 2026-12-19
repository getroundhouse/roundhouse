//! Each text is known by the item it's part of and which of its texts it is, the same way whether it's drawn or only
//! counted, so a match found while counting is the one drawn.

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

use gpui_kit::{ElementId, HighlightStyle, Hsla};
#[cfg(test)]
use protocol::find::Needle;

use super::Pattern;
use crate::item_key::ItemKey;
use crate::reveal::Reveal;
use crate::texts::Leaf;

/// Ordered as declared, which orders the texts a call draws itself on either side of what it nests, in
/// `crate::texts`, so those are declared in the order it draws them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Part {
    Prompt,
    Text,
    Thinking,
    /// When it's the agent's words, such as what it said a command is for.
    Title,
    Pill,
    /// The name over the lines a call opens to, such as a file's path.
    Label,
    Command,
    Input,
    Output,
    McpText(u32),
    Original,
    Structured,
    /// All of what went wrong, under a call's line.
    Error,
    /// What the person said as they denied a call.
    Said,
    File,
    Notice,
    /// Its matches are marked but not counted, and never the one shown, since what it sums up is counted, and shown
    /// open.
    Summary,
    Asked,
    /// A subagent's report, when its own words don't say it.
    Report,
    Advice,
    Ask,
    Answer,
    Findings,
    Found,
    Link(u32),
    FoundPath(u32),
    FoundLines(u32),
    GoalBlocked,
    GoalMet,
    TurnError,
    FailedRequest,
    /// What the agent last printed before it stopped unexpectedly.
    Exit,
    Question,
    QuestionContext,
    /// What was answered to the question, after `Question`, since a call's texts go in the order of their parts.
    Answered,
    AnswerNote,
    WithdrawalReason,
}

impl Part {
    pub(crate) fn nth(nth: fn(u32) -> Self, index: usize) -> Self {
        nth(u32::try_from(index).unwrap_or(u32::MAX))
    }

    /// Where it's drawn in a part with its own ID, so it keeps its place when it scrolls.
    pub(crate) fn element(self, key: &ItemKey) -> ElementId {
        key.element(&self.name())
    }

    pub(crate) fn name(self) -> Cow<'static, str> {
        Cow::Borrowed(match self {
            Part::Prompt | Part::Asked => "prompt",
            Part::Text => "text",
            Part::Thinking => "thinking-text",
            Part::Title => "title",
            Part::Pill => "pill",
            Part::Label => "label",
            Part::Command => "command",
            Part::Input => "input",
            Part::Output | Part::McpText(0) => "output",
            Part::Original => "original",
            Part::McpText(n) => return Cow::Owned(format!("mcp-text-{n}")),
            Part::Structured => "structured",
            Part::Error => "error",
            Part::Said => "said",
            Part::File => "file",
            Part::Notice => "notice",
            Part::Summary | Part::Findings => "summary",
            Part::Report => "report",
            Part::Advice => "advice",
            Part::Ask => "ask",
            Part::Answer => "answer",
            Part::Found => "found",
            Part::Link(n) => return Cow::Owned(format!("link-{n}")),
            Part::FoundPath(n) => return Cow::Owned(format!("found-path-{n}")),
            Part::FoundLines(n) => return Cow::Owned(format!("found-lines-{n}")),
            Part::GoalBlocked => "goal-blocked",
            Part::GoalMet => "goal-met",
            Part::TurnError => "turn-error",
            Part::FailedRequest => "failed-request",
            Part::Exit => "exit",
            Part::Question => "question",
            Part::QuestionContext => "question-context",
            Part::Answered => "answered",
            Part::AnswerNote => "answer-note",
            Part::WithdrawalReason => "withdrawal-reason",
        })
    }
}

pub(crate) type TextId = (ItemKey, Part);

/// The element `crate::texts` knows a text by. A prompt, the agent's words and its thinking are only their element, and
/// prose in a block is an element inside the part.
pub(crate) fn view_id((key, part): &TextId) -> ElementId {
    if matches!(part, Part::Prompt | Part::Text | Part::Thinking) {
        part.element(key)
    } else if *part == Part::Report {
        key.element("text")
    } else {
        key.element(&format!("{}-text", part.name()))
    }
}

/// A match: the text it's in, and which of the matches there it is, counting from 0.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Spot {
    pub(crate) text: TextId,
    pub(crate) nth: usize,
}

/// A new one is made whenever what's looked for or the match being shown changes, so a row drawn with one is drawn as
/// it was then.
#[derive(Default)]
pub(crate) struct FindLook {
    needle: Option<Box<dyn Pattern>>,
    pub(crate) here: Option<Spot>,
    /// A palette jump marks only the chosen text. Find in chat marks every matching text.
    pub(crate) only_here: bool,
    found: RefCell<Seen>,
    reveal: Reveal,
    colors: MatchColors,
}

#[derive(Clone, Copy, Debug, Default)]
struct MatchColors {
    found: Hsla,
    here: Hsla,
}

/// The matches found in each text, with how long the text was, since a text such as a call's lines can change once its
/// result comes.
type Seen = HashMap<TextId, (usize, Rc<[Range<usize>]>)>;

impl FindLook {
    pub(crate) fn new(
        needle: Option<impl Pattern + 'static>,
        here: Option<Spot>,
        reveal: Reveal,
        colors: &look::Colors,
    ) -> Self {
        let colors = MatchColors { found: colors.found(), here: colors.found_here() };
        let needle = needle.map(|p| Box::new(p) as Box<dyn Pattern>);
        Self { needle, here, only_here: false, found: RefCell::default(), reveal, colors }
    }

    fn nth_here(&self, id: &TextId) -> Option<usize> {
        self.here.as_ref().filter(|here| here.text == *id).map(|here| here.nth)
    }

    fn looks_in(&self, id: &TextId) -> bool {
        self.needle.is_some() && (!self.only_here || self.nth_here(id).is_some())
    }

    pub(crate) fn marks(&self, id: &TextId, text: &str) -> Marks {
        self.marks_of(id, || Cow::Borrowed(text))
    }

    #[cfg(any(test, feature = "testing"))]
    pub(crate) fn drawn(&self) -> Vec<(TextId, usize)> {
        self.found.borrow().iter().map(|(id, (_, ranges))| (id.clone(), ranges.len())).collect()
    }

    /// Marks what's found in the text `id`, making the text only while something's being found.
    pub(crate) fn marks_of<'t>(&self, id: &TextId, text: impl FnOnce() -> Cow<'t, str>) -> Marks {
        if !self.looks_in(id) {
            return Marks::default();
        }
        let text = text();
        self.marks_found(id, text.len(), |needle| needle.highlights(&text).into())
    }

    /// No match runs from one leaf into the next. They're counted as one text, as find counts them, each leaf a line
    /// after the one before.
    pub(crate) fn marks_in_leaves(&self, id: &TextId, leaves: &[Leaf]) -> Vec<Marks> {
        if !self.looks_in(id) {
            return Vec::new();
        }
        let shown = |leaf: &Leaf| leaf.shows().len();
        let starts: Vec<usize> =
            (leaves.iter()).scan(0, |at, leaf| Some(std::mem::replace(at, *at + shown(leaf) + 1))).collect();
        let len = starts.last().zip(leaves.last()).map_or(0, |(start, leaf)| start + shown(leaf));
        let all = self.marks_found(id, len, |needle| {
            (leaves.iter().zip(&starts))
                .flat_map(|(leaf, start)| {
                    leaf.found(|said| needle.highlights(said))
                        .into_iter()
                        .map(move |at| at.start + start..at.end + start)
                })
                .collect()
        });
        leaves.iter().zip(&starts).map(|(leaf, start)| all.within(*start, start + shown(leaf))).collect()
    }

    /// Worked out once for each length it's drawn at.
    fn marks_found(&self, id: &TextId, len: usize, find: impl FnOnce(&dyn Pattern) -> Rc<[Range<usize>]>) -> Marks {
        let Some(needle) = &self.needle else { return Marks::default() };
        let mut found = self.found.borrow_mut();
        let ranges = match found.get(id) {
            Some((was, ranges)) if *was == len => ranges.clone(),
            Some(_) | None => {
                let ranges = find(needle.as_ref());
                found.insert(id.clone(), (len, ranges.clone()));
                ranges
            }
        };
        let here = self.nth_here(id).filter(|nth| *nth < ranges.len());
        Marks { ranges, here, reveal: here.map(|_| self.reveal.clone()), colors: self.colors }
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Marks {
    ranges: Rc<[Range<usize>]>,
    here: Option<usize>,
    reveal: Option<Reveal>,
    colors: MatchColors,
}

impl Marks {
    pub(crate) fn is_empty(&self) -> bool {
        self.ranges.is_empty()
    }

    pub(crate) fn here(&self) -> Option<Range<usize>> {
        self.here.and_then(|nth| self.ranges.get(nth)).cloned()
    }

    pub(crate) fn reveal(&self) -> Option<&Reveal> {
        self.reveal.as_ref().filter(|_| self.here.is_some())
    }

    pub(crate) fn backgrounds(&self) -> impl Iterator<Item = (Range<usize>, Hsla)> + '_ {
        self.ranges.iter().enumerate().map(|(nth, range)| {
            (range.clone(), if Some(nth) == self.here { self.colors.here } else { self.colors.found })
        })
    }

    /// These marks moved on by `by` bytes, for the text drawn after `by` bytes of something else, such as a prompt.
    pub(crate) fn moved(&self, by: usize) -> Marks {
        let ranges = self.ranges.iter().map(|range| range.start + by..range.end + by).collect();
        Marks { ranges, here: self.here, reveal: self.reveal.clone(), colors: self.colors }
    }

    /// A match that runs past either end is cut at it.
    pub(crate) fn within(&self, start: usize, end: usize) -> Marks {
        let inside = |range: &Range<usize>| range.start < end && range.end > start;
        let first = self.ranges.iter().position(inside).unwrap_or(0);
        let ranges: Rc<[Range<usize>]> = self
            .ranges
            .iter()
            .filter(|range| inside(range))
            .map(|range| range.start.max(start) - start..range.end.min(end) - start)
            .collect();
        let here = self.here.filter(|nth| self.ranges.get(*nth).is_some_and(inside)).map(|nth| nth - first);
        Marks { ranges, here, reveal: self.reveal.clone(), colors: self.colors }
    }

    pub(crate) fn over(
        &self,
        styles: &[(Range<usize>, HighlightStyle)],
        len: usize,
    ) -> Vec<(Range<usize>, HighlightStyle)> {
        if self.is_empty() {
            return styles.to_vec();
        }
        behind(styles, &self.backgrounds().collect::<Vec<_>>(), len)
    }
}

/// GPUI wants the pieces in order and not overlapping, so they're cut where any of them starts or ends, and where
/// backgrounds overlap the last one shows.
pub(crate) fn behind(
    styles: &[(Range<usize>, HighlightStyle)],
    backgrounds: &[(Range<usize>, Hsla)],
    len: usize,
) -> Vec<(Range<usize>, HighlightStyle)> {
    let mut cuts = vec![0, len];
    cuts.extend(styles.iter().flat_map(|(range, _)| [range.start, range.end]));
    cuts.extend(backgrounds.iter().flat_map(|(range, _)| [range.start, range.end]));
    cuts.retain(|cut| *cut <= len);
    cuts.sort_unstable();
    cuts.dedup();
    cuts.windows(2)
        .filter_map(|pair| {
            let piece = pair[0]..pair[1];
            let inside = |range: &Range<usize>| range.start <= piece.start && piece.end <= range.end;
            let style = styles.iter().find(|(range, _)| inside(range)).map(|(_, style)| *style);
            let background = backgrounds.iter().rev().find(|(range, _)| inside(range)).map(|(_, color)| *color);
            if style.is_none() && background.is_none() {
                return None;
            }
            let mut style = style.unwrap_or_default();
            if background.is_some() {
                style.background_color = background;
            }
            Some((piece, style))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use protocol::model::Seq;

    use super::*;

    fn look(query: &str, here: Option<usize>) -> (FindLook, TextId) {
        let id = (ItemKey::Event(Seq::new(1), 0), Part::Output);
        let here = here.map(|nth| Spot { text: id.clone(), nth });
        let colors = look::Colors::dark();
        (FindLook::new(Some(Needle::new(query).unwrap()), here, Reveal::default(), &colors), id)
    }

    #[test]
    fn a_text_s_marks_say_where_each_match_is_and_which_is_shown() {
        let (look, id) = look("ab", Some(1));

        let marks = look.marks(&id, "ab xab ab");

        assert_eq!(&*marks.ranges, [0..2, 4..6, 7..9]);
        assert_eq!(marks.here(), Some(4..6));
        assert_eq!(
            look.marks(&(ItemKey::Event(Seq::new(2), 0), Part::Output), "ab").here(),
            None,
            "another text's isn't"
        );
    }

    #[test]
    fn a_palette_jump_marks_only_the_text_it_goes_to() {
        let (mut look, id) = look("ab", Some(0));
        let other = (ItemKey::Event(Seq::new(2), 0), Part::Output);
        assert!(!look.marks(&other, "ab").is_empty());

        look.only_here = true;

        assert_eq!(look.marks(&id, "ab").here(), Some(0..2));
        assert!(look.marks(&other, "ab").is_empty());
    }

    #[test]
    fn a_line_s_marks_are_those_in_it_moved_to_its_start() {
        let (look, id) = look("ab", Some(1));
        let marks = look.marks(&id, "ab\nab ab");

        let second = marks.within(3, 8);

        assert_eq!(&*second.ranges, [0..2, 3..5]);
        assert_eq!(second.here(), Some(0..2), "the match shown is the first on the second line");
        assert_eq!(marks.within(0, 2).here(), None);
    }

    #[test]
    fn matches_lie_over_code_s_colours_cut_where_either_changes() {
        let (look, id) = look("cde", None);
        let marks = look.marks(&id, "abcdef");
        let red = HighlightStyle { color: Some(gpui_kit::red()), ..HighlightStyle::default() };

        let pieces = marks.over(&[(1..4, red)], 6);

        let ranges: Vec<Range<usize>> = pieces.iter().map(|(range, _)| range.clone()).collect();
        assert_eq!(ranges, [1..2, 2..4, 4..5], "nothing past either");
        assert_eq!(pieces[1].1.color, red.color, "the match keeps the code's colour");
        assert!(pieces[1].1.background_color.is_some() && pieces[2].1.background_color.is_some());
        assert_eq!(pieces[2].1.color, None, "and goes on past it");
        assert!(pieces[0].1.background_color.is_none());
    }
}
