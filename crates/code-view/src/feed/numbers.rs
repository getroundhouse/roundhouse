use std::fmt::Write as _;
use std::rc::Rc;

use gpui_kit::base::input::EditorLineNumberRenderer;
use gpui_kit::{App, Pixels, ShapedLine, SharedString, TextRun, TextStyle, Window, px};

use super::{Change, Feed};

/// About a digit's width in code's font, which each line number's lane leaves room for.
const DIGIT: Pixels = px(8.0);
/// Room before the widest number.
const BEFORE: look::Space = look::Space::XSmall;
/// Between the numbers and the code.
const GAP: look::Space = look::Space::Large;
/// Between two columns of numbers, and between the numbers and the sign, in code's spaces.
const BETWEEN_COLUMNS: &str = "  ";
const BEFORE_SIGN: &str = " ";

/// What the gutter shows beside each line.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Numbers {
    /// Each line's own number, from 1.
    #[default]
    Own,
    Given(Gutter),
}

/// Numbers the host gives each line, in columns, and a sign after them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Gutter {
    columns: Vec<Vec<Option<u32>>>,
    signs: Vec<Option<Change>>,
    /// The digits of the widest number, and at least three, so a short text's gutter is as wide as a longer one's.
    digits: usize,
    least: Pixels,
}

impl Gutter {
    /// `columns` of numbers, left to right, and `signs`, each with an entry for each line of the text. Each lane is as
    /// wide as `highest`, the highest number any of them could show, such as the file's last line's, so it doesn't
    /// widen as lines open, and texts shown side by side have lanes the same width. The numbers' lane is at least
    /// `least` wide, so what the host draws in the gutter fits.
    pub fn new(columns: Vec<Vec<Option<u32>>>, signs: Vec<Option<Change>>, highest: u32, least: Pixels) -> Self {
        Self { columns, signs, digits: highest.to_string().len().max(3), least }
    }

    /// How many digits each lane has room for.
    pub fn digits(&self) -> usize {
        self.digits
    }

    /// What's written beside line `line`, and where in it its sign is.
    fn label(&self, line: usize, covered: bool) -> (String, Option<(usize, Change)>) {
        let digits = self.digits;
        let mut label = String::new();
        for (ix, column) in self.columns.iter().enumerate() {
            if ix > 0 {
                label.push_str(BETWEEN_COLUMNS);
            }
            let number = column.get(line).copied().flatten().map_or_else(String::new, |number| number.to_string());
            _ = write!(label, "{number:>digits$}");
        }
        label.push_str(BEFORE_SIGN);
        // Last, so nothing comes after it in its run.
        let sign = self.signs.get(line).copied().flatten().filter(|_| !covered).map(|sign| (label.len(), sign));
        label.push(sign.map_or(' ', |(_, sign)| glyph(sign)));
        (label, sign)
    }

    fn characters(&self) -> usize {
        let columns = self.columns.len();
        columns * self.digits + columns.saturating_sub(1) * BETWEEN_COLUMNS.len() + BEFORE_SIGN.len() + 1
    }
}

fn glyph(sign: Change) -> char {
    match sign {
        Change::Added => '+',
        Change::Removed => '−',
    }
}

/// The gutter's labels for what the view shows, in the faint text's colour, right-aligned beside each line, the line
/// with the caret no different, and a sign in its change's colour.
pub(crate) struct Labels {
    pub(crate) feed: Rc<Feed>,
    pub(crate) side: usize,
    pub(crate) covered: Option<Covered>,
}

pub(crate) type Covered = Rc<dyn Fn(usize, usize, &App) -> bool>;

impl EditorLineNumberRenderer for Labels {
    #[expect(clippy::cast_precision_loss, reason = "a line number has a handful of digits")]
    fn measure_line_numbers(&self, digits: usize, body: &TextStyle, window: &Window) -> (Pixels, Pixels) {
        match &self.feed.numbers {
            Numbers::Own => (DIGIT * digits as f32 + BEFORE.size(), GAP.size()),
            Numbers::Given(gutter) => {
                let advance = advance(body, window);
                let lane = (advance * gutter.characters() as f32 + BEFORE.size()).max(gutter.least);
                // The sign's column is as wide as `GAP`, so the code starts as far from the numbers as without one.
                (lane, (GAP.size() - advance).max(px(0.0)))
            }
        }
    }

    fn shape_line_number(&self, number: usize, _: bool, body: &TextStyle, window: &Window, cx: &App) -> ShapedLine {
        let colors = look::colors(cx);
        let run = |len: usize, color| TextRun {
            len,
            font: body.font(),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let (label, runs) = match &self.feed.numbers {
            Numbers::Own => {
                let label = number.to_string();
                let runs = vec![run(label.len(), colors.text_faint)];
                (label, runs)
            }
            Numbers::Given(gutter) => {
                let row = number.saturating_sub(1);
                let covered = self.covered.as_ref().is_some_and(|covers| covers(self.side, row, cx));
                let (label, sign) = gutter.label(row, covered);
                let runs = match sign {
                    Some((at, sign)) => {
                        let tint = match sign {
                            Change::Added => colors.added,
                            Change::Removed => colors.removed,
                        };
                        let length = glyph(sign).len_utf8();
                        vec![run(at, colors.text_faint), run(length, tint)]
                    }
                    None => vec![run(label.len(), colors.text_faint)],
                };
                (label, runs)
            }
        };
        window.text_system().shape_line(
            SharedString::from(label),
            body.font_size.to_pixels(window.rem_size()),
            &runs,
            None,
        )
    }
}

/// A character's width in code's font, which every character of a label is.
fn advance(body: &TextStyle, window: &Window) -> Pixels {
    let size = body.font_size.to_pixels(window.rem_size());
    let font = window.text_system().resolve_font(&body.font());
    window.text_system().advance(font, size, '0').map_or(DIGIT, |advance| advance.width)
}
