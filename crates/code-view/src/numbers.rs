use gpui_kit::base::input::EditorLineNumberRenderer;
use gpui_kit::{App, Pixels, ShapedLine, SharedString, TextRun, TextStyle, Window};

/// About a digit's width in code's font, which each line number's lane leaves room for.
const DIGIT: Pixels = gpui_kit::px(8.);
/// Room before the widest number.
const BEFORE: look::Space = look::Space::XSmall;
/// Between the numbers and the code.
const GAP: look::Space = look::Space::Large;

/// Each line's number in the faint text's colour, right-aligned beside it, the line with the caret no different.
pub(crate) struct Numbers;

impl EditorLineNumberRenderer for Numbers {
    #[expect(clippy::cast_precision_loss, reason = "a line number has a handful of digits")]
    fn measure_line_numbers(&self, digits: usize, _: &TextStyle, _: &Window) -> (Pixels, Pixels) {
        (DIGIT * digits as f32 + BEFORE.size(), GAP.size())
    }

    fn shape_line_number(&self, number: usize, _: bool, body: &TextStyle, window: &Window, cx: &App) -> ShapedLine {
        let label: SharedString = number.to_string().into();
        let run = TextRun {
            len: label.len(),
            font: body.font(),
            color: look::colors(cx).text_faint,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        window.text_system().shape_line(label, body.font_size.to_pixels(window.rem_size()), &[run], None)
    }
}
