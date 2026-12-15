//! A log block's height comes from its line count, and only the lines on screen get shaped, so a 2 MB result costs a
//! line table and about 50 lines of text.

use std::borrow::Cow;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::{
    App, AvailableSpace, Bounds, Element, ElementId, GlobalElementId, Hsla, IndentAdjustment, InspectorElementId,
    LayoutId, LineFragment, Pixels, SharedString, Size, Style, TextAlign, TextRun, Window, font, point, px, relative,
    size,
};

use crate::find::Marks;
use crate::reveal::Wanted;

fn line_height(window: &Window) -> Pixels {
    look::CodeLines::Chat.height(window)
}

/// Keeps one very long line from costing more than the screen can show.
const MAX_LINE_BYTES: usize = 2000;
pub(crate) const TAB: &str = "    ";

#[derive(Clone)]
pub(crate) struct LogText {
    pub text: SharedString,
    /// The byte offset each line starts at.
    pub lines: Arc<Vec<u32>>,
}

#[expect(clippy::cast_precision_loss, reason = "a position on screen, which only drifts past 16 million lines")]
fn line_top(line: usize, window: &Window) -> Pixels {
    line_height(window) * line as f32
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "dropping the fraction is the point, and `as` turns anything negative into 0"
)]
fn line_at(lines: f32) -> usize {
    lines as usize
}

/// Borrowed when no line is that long, which is almost always.
pub(crate) fn shown(text: &str) -> Cow<'_, str> {
    if text.split('\n').all(|line| line.len() <= MAX_LINE_BYTES) {
        return Cow::Borrowed(text);
    }
    Cow::Owned(text.split('\n').map(cut).collect::<Vec<_>>().join("\n"))
}

fn cut(line: &str) -> &str {
    let mut end = line.len().min(MAX_LINE_BYTES);
    while !line.is_char_boundary(end) {
        end -= 1;
    }
    &line[..end]
}

/// Where `offset` in `text` is once each tab before it is drawn as [`TAB`].
pub(crate) fn tabbed(text: &str, offset: usize) -> usize {
    let tabs = text.char_indices().take_while(|(at, _)| *at < offset).filter(|(_, c)| *c == '\t').count();
    offset + tabs * (TAB.len() - 1)
}

impl LogText {
    pub(crate) fn new(text: &str) -> Self {
        let mut lines = vec![0u32];
        lines.extend(
            text.bytes()
                .enumerate()
                .filter(|(_, b)| *b == b'\n')
                .map(|(i, _)| u32::try_from(i + 1).unwrap_or(u32::MAX)),
        );
        Self { text: SharedString::from(text.to_string()), lines: Arc::new(lines) }
    }

    /// A compact JSON value can occupy just one line. Keep soft breaks as offsets into the original so Find
    /// can still match across a break.
    fn wrapped(&self, width: Pixels, family: SharedString, window: &Window) -> Self {
        let mut wrapper = window.text_system().line_wrapper(font(family), look::Type::Code.size(window));
        let mut lines = Vec::new();
        for (i, start) in self.lines.iter().copied().enumerate() {
            lines.push(start);
            let (_, end) = self.span(i);
            let line = &self.text[start as usize..end];
            let fragments = [LineFragment::text(line)];
            let breaks = wrapper.wrap_line(&fragments, width, IndentAdjustment::NoIndent);
            lines.extend(breaks.map(|at| start.saturating_add(u32::try_from(at.ix).unwrap_or(u32::MAX))));
        }
        Self { text: self.text.clone(), lines: Arc::new(lines) }
    }

    fn span(&self, index: usize) -> (usize, usize) {
        let start = self.lines[index] as usize;
        let end = self.lines.get(index + 1).map_or(self.text.len(), |next| *next as usize);
        let line = &self.text[start..end];
        (start, start + line.strip_suffix('\n').unwrap_or(line).len())
    }

    #[cfg(test)]
    fn line(&self, index: usize) -> &str {
        let (start, end) = self.span(index);
        &self.text[start..end]
    }
}

/// A long result can stay on screen for many frames while it scrolls. Keep the breaks with its element.
#[derive(Clone, Default)]
pub(crate) struct Wrapping(Rc<RefCell<Option<Wrapped>>>);

struct Wrapped {
    width: Pixels,
    family: SharedString,
    log: LogText,
}

impl Wrapping {
    fn at(&self, width: Pixels, family: &SharedString, raw: &LogText, window: &Window) -> LogText {
        if let Some(last) = self.0.borrow().as_ref()
            && last.width == width
            && last.family == *family
            && last.log.text == raw.text
        {
            return last.log.clone();
        }
        let log = raw.wrapped(width, family.clone(), window);
        self.0.replace(Some(Wrapped { width, family: family.clone(), log: log.clone() }));
        log
    }
}

pub(crate) struct LogBlock {
    pub log: LogText,
    pub wrap: bool,
    pub color: Hsla,
    pub font: SharedString,
    pub marks: Marks,
    pub area: Option<ElementId>,
}

impl Element for LogBlock {
    type PrepaintState = ();
    type RequestLayoutState = Option<Wrapping>;

    fn id(&self) -> Option<ElementId> {
        self.wrap.then(|| ElementId::from("wrapped-output"))
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        if let Some(id) = id {
            let measured = window.with_element_state(id, |state: Option<Wrapping>, _| {
                let wrapping = state.unwrap_or_default();
                (wrapping.clone(), wrapping)
            });
            let (last, log, family) = (measured.clone(), self.log.clone(), self.font.clone());
            let mut style = Style::default();
            style.size.width = relative(1.0).into();
            let layout = window.request_measured_layout(style, move |known, available, window, _| {
                let width = known.width.unwrap_or(match available.width {
                    AvailableSpace::Definite(width) => width,
                    AvailableSpace::MinContent | AvailableSpace::MaxContent => Pixels::MAX,
                });
                let wrapped = last.at(width, &family, &log, window);
                size(width, line_top(wrapped.lines.len(), window))
            });
            return (layout, Some(measured));
        }
        let height = line_top(self.log.lines.len(), window);
        let style = Style { size: Size { width: relative(1.0).into(), height: height.into() }, ..Default::default() };
        (window.request_layout(style, None, cx), None)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        measured: &mut Self::RequestLayoutState,
        window: &mut Window,
        _: &mut App,
    ) {
        if let Some(measured) = measured {
            self.log = measured.at(bounds.size.width, &self.font, &self.log, window);
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.say_where_the_match_is(bounds, window);
        let clip = window.content_mask().bounds;
        let top = (clip.top() - bounds.top()).max(px(0.0));
        let bottom = (clip.bottom() - bounds.top()).max(px(0.0));
        let first = line_at(top / line_height(window));
        let last = line_at((bottom / line_height(window)).ceil()).min(self.log.lines.len());
        let font = font(self.font.clone());
        let font_size = if self.wrap { look::Type::Code.size(window) } else { px(12.0) };
        for line in first..last {
            let (start, end) = self.log.span(line);
            let raw = &self.log.text[start..end];
            let text: SharedString = raw.replace('\t', TAB).into();
            if text.is_empty() {
                continue;
            }
            let run = TextRun {
                len: text.len(),
                font: font.clone(),
                color: self.color,
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let shaped = window.text_system().shape_line(text, font_size, &[run], None);
            let origin = point(bounds.left(), bounds.top() + line_top(line, window));
            for (range, color) in self.marks.within(start, end).backgrounds() {
                let (from, to) =
                    (shaped.x_for_index(tabbed(raw, range.start)), shaped.x_for_index(tabbed(raw, range.end)));
                let quad = Bounds::new(point(origin.x + from, origin.y), size(to - from, line_height(window)));
                window.paint_quad(gpui_kit::fill(quad, color));
            }
            let _ = shaped.paint(origin, line_height(window), TextAlign::Left, None, window, cx);
        }
    }
}

impl LogBlock {
    /// Its line may be far from what's on screen, and isn't shaped, so it says where the line starts.
    fn say_where_the_match_is(&self, bounds: Bounds<Pixels>, window: &Window) {
        let (Some(here), Some(reveal)) = (self.marks.here(), self.marks.reveal()) else { return };
        let line = self.log.lines.partition_point(|start| *start as usize <= here.start).saturating_sub(1);
        let at = Bounds::new(
            point(bounds.left(), bounds.top() + line_top(line, window)),
            size(px(1.0), line_height(window)),
        );
        reveal.drawn_at(Wanted::Match, at, self.area.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::{LogText, MAX_LINE_BYTES, shown, tabbed};

    #[test]
    fn lines_are_found_without_copying_the_text() {
        let log = LogText::new("one\ntwo\n\nfour");
        assert_eq!(log.lines.len(), 4);
        assert_eq!(log.line(0), "one");
        assert_eq!(log.line(1), "two");
        assert_eq!(log.line(2), "");
        assert_eq!(log.line(3), "four");
    }

    #[test]
    fn a_very_long_line_is_cut_on_a_character_boundary() {
        let text = "é".repeat(MAX_LINE_BYTES);
        let log = LogText::new(&shown(&text));
        let line = log.line(0);
        assert!(line.len() <= MAX_LINE_BYTES);
        assert!(line.ends_with('é'));
        assert_eq!(shown(&format!("{text}\nnext")), format!("{line}\nnext"), "what's shown is what's drawn");
    }

    #[test]
    fn a_trailing_newline_is_an_empty_last_line() {
        let log = LogText::new("one\n");
        assert_eq!(log.lines.len(), 2);
        assert_eq!(log.line(1), "");
    }

    #[test]
    fn a_tab_pushes_what_follows_it_along() {
        assert_eq!(tabbed("\ta\tb", 1), 4);
        assert_eq!(tabbed("\ta\tb", 3), 9);
        assert_eq!(tabbed("ab", 2), 2);
    }
}
