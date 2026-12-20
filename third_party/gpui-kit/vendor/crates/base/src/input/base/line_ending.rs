// Changed in Roundhouse's copy of gpui-kit, as third_party/README.md lists.
use std::borrow::Cow;

/// How a line break typed or pasted into a multi-line input is written, so a
/// file edited keeps the line endings it has.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LineEnding {
    /// `\n`, as Unix writes a line break.
    #[default]
    Lf,
    /// `\r\n`, as Windows writes one.
    CrLf,
}

impl LineEnding {
    /// The ending of `text`'s first line, or [`LineEnding::Lf`] for a text
    /// with no line break.
    pub fn of(text: &str) -> Self {
        match text.find('\n') {
            Some(at) if text[..at].ends_with('\r') => Self::CrLf,
            Some(_) | None => Self::Lf,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Lf => "\n",
            Self::CrLf => "\r\n",
        }
    }

    /// `text` with each `\r\n` and `\n` in it written as this ending. A lone
    /// `\r` is left, as the input treats it as an ordinary character.
    pub(crate) fn written(self, text: &str) -> Cow<'_, str> {
        match self {
            Self::Lf if text.contains("\r\n") => Cow::Owned(text.replace("\r\n", "\n")),
            Self::CrLf
                if text
                    .match_indices('\n')
                    .any(|(at, _)| !text[..at].ends_with('\r')) =>
            {
                Cow::Owned(text.replace("\r\n", "\n").replace('\n', "\r\n"))
            }
            Self::Lf | Self::CrLf => Cow::Borrowed(text),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::LineEnding;

    #[test]
    fn a_text_s_ending_is_its_first_line_s() {
        assert_eq!(LineEnding::of("a\r\nb\nc"), LineEnding::CrLf);
        assert_eq!(LineEnding::of("a\nb\r\nc"), LineEnding::Lf);
        assert_eq!(LineEnding::of("a\rb"), LineEnding::Lf);
        assert_eq!(LineEnding::of("no break"), LineEnding::Lf);
    }

    #[test]
    fn every_line_break_is_written_as_the_ending() {
        let mixed = "a\r\nb\nc\rd\n";

        assert_eq!(LineEnding::CrLf.written(mixed), "a\r\nb\r\nc\rd\r\n");
        assert_eq!(LineEnding::Lf.written(mixed), "a\nb\nc\rd\n");
        assert!(matches!(
            LineEnding::CrLf.written("a\r\nb"),
            std::borrow::Cow::Borrowed(_)
        ));
    }
}
