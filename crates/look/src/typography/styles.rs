use gpui_kit::component::ActiveTheme as _;
use gpui_kit::{
    AbsoluteLength, App, DefiniteLength, FontStyle, FontWeight, Pixels, Rems, SharedString, StrikethroughStyle, Styled,
    UnderlineStyle, Window, phi, px, rems,
};

use crate::dimensions::Reach;
use crate::named::named;

/// The kit's theme is given it, and the window measures the kinds that are in rems by it.
pub(crate) const REM: Pixels = px(16.0);
/// As big as makes the kit's own text, which is 0.875 rem as body text is at a desk, as big as body text is on a
/// handheld.
const HANDHELD_REM: Pixels = px(17.0 / 0.875);

pub(crate) fn rem(reach: Reach) -> Pixels {
    match reach {
        Reach::Desk => REM,
        Reach::Handheld => HANDHELD_REM,
    }
}

/// The kit's theme is given it too.
pub(crate) fn mono_size(reach: Reach) -> Pixels {
    Type::Code.set_at(reach).size.to_pixels(rem(reach))
}

/// Medium, never bold, which shouts in a dense layout.
pub(super) const EMPHASIS: FontWeight = MEDIUM_AS_FOUND;
/// A step past the app's own emphasis, so a line its writer meant to stand out does among the app's quieter titles.
pub const STRONG: FontWeight = FontWeight::SEMIBOLD;

/// As a share of the size of the text around it.
pub const INLINE_CODE: f32 = 0.875;
/// As shares of the size of the text they're in. They stand out by their weight, [`STRONG`], so they keep their places
/// against the text at any size.
pub const MARKDOWN_HEADINGS: [f32; 6] = [1.8, 4.0 / 3.0, 17.0 / 15.0, 1.0, 14.0 / 15.0, 13.0 / 15.0];
/// A rem is what sets the kit's text, so they grow with a handheld's rem as its text does.
pub const PARAGRAPH_GAP: Rems = rems(0.75);
/// As a share of the size of its text.
pub const LIST_ITEM_GAP: f32 = 0.25;

/// On a Mac, font-kit, which GPUI finds fonts with, reads the system font's Medium face as a little under 530 and finds
/// Regular for 500, so this asks for a little over 500, until #1951 fixes font-kit's table.
#[cfg(target_os = "macos")]
const MEDIUM_AS_FOUND: FontWeight = FontWeight(510.0);
#[cfg(not(target_os = "macos"))]
const MEDIUM_AS_FOUND: FontWeight = FontWeight::MEDIUM;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Font {
    /// Never named on what's set, and left to the window: on a Linux desktop without the font GPUI gives
    /// `.SystemUIFont`, text that named it would fall back to a family in its regular face, whatever weight it asked
    /// for.
    System,
    /// Never on what holds other text, since that would take it too. It's the family the kit's theme names, since one
    /// named here would be missing on some platforms, where a terminal's grid would be set in a proportional font.
    Code,
}

#[derive(Clone, Copy)]
pub(super) struct Set {
    pub(super) size: AbsoluteLength,
    /// `None` leaves it to what's around it.
    pub(super) weight: Option<FontWeight>,
    /// `None` leaves them to where it's set, such as a field or a diff, and code takes them from
    /// [`CodeLines`](super::CodeLines).
    pub(super) line: Option<DefiniteLength>,
}

impl Type {
    /// The same at every reach.
    pub(super) const fn font(self) -> Font {
        match self {
            Type::Code => Font::Code,
            Type::PageTitle | Type::Heading | Type::Body | Type::Detail | Type::Key | Type::KeyHeld => Font::System,
        }
    }

    pub(super) fn set(self, window: &Window) -> Set {
        self.set_at(Reach::of(window))
    }

    /// At a desk, every kind is in rems, so the kit's own text agrees, and none drifts from the rest if the rem
    /// changes. On a handheld, each is in pixels, as iOS's own kinds of text are, from their sizes. *Unconfirmed.*
    ///
    /// Body text on a handheld has lines of 25px: a little further apart than iOS's own 22, since a reply is read at
    /// length, and closer than the golden ratio's 27.5, which shows less of one.
    pub(super) fn set_at(self, reach: Reach) -> Set {
        let read = |size: AbsoluteLength| Set { size, weight: None, line: None };
        let on_a_key = |size: AbsoluteLength, key: AbsoluteLength| Set { line: Some(key.into()), ..read(size) };
        match reach {
            Reach::Desk => {
                let key = rems(0.625).into();
                match self {
                    Type::PageTitle => Set { weight: Some(EMPHASIS), ..read(rems(1.5).into()) },
                    Type::Heading => Set { weight: Some(EMPHASIS), ..read(rems(1.0).into()) },
                    Type::Body => read(rems(0.875).into()),
                    Type::Detail | Type::Code => read(rems(0.75).into()),
                    Type::Key => on_a_key(key, key),
                    Type::KeyHeld => on_a_key(rems(0.46875).into(), key),
                }
            }
            Reach::Handheld => {
                let key = px(12.0).into();
                match self {
                    Type::PageTitle => Set { weight: Some(EMPHASIS), ..read(px(28.0).into()) },
                    Type::Heading => Set { weight: Some(EMPHASIS), ..read(px(17.0).into()) },
                    Type::Body => Set { line: Some(px(25.0).into()), ..read(px(17.0).into()) },
                    Type::Detail => read(px(15.0).into()),
                    Type::Code => read(px(14.0).into()),
                    Type::Key => on_a_key(key, key),
                    Type::KeyHeld => on_a_key(px(9.0).into(), key),
                }
            }
        }
    }

    /// The font family it's set in, for code that names a font itself, such as [`LineText`](crate::LineText).
    pub fn family(self, cx: &App) -> SharedString {
        match self.font() {
            Font::System => cx.theme().font_family.clone(),
            Font::Code => cx.theme().mono_font_family.clone(),
        }
    }

    pub fn size(self, window: &Window) -> Pixels {
        self.set(window).size.to_pixels(window.rem_size())
    }

    /// Its line height, where it has one, or else the golden ratio of its size, as GPUI spaces text.
    pub fn default_lines(self, window: &Window) -> Pixels {
        let (set, rem) = (self.set(window), rem(Reach::of(window)));
        let size = set.size.to_pixels(rem);
        set.line.unwrap_or_else(phi).to_pixels(size.into(), rem)
    }

    /// In whole pixels, which the text system's rounding leaves as they are, so what's beside a line and as tall, such
    /// as a question's number, is as tall as the line on every screen.
    pub fn lines(self, share: f32, window: &Window) -> Pixels {
        (self.set(window).size.to_pixels(rem(Reach::of(window))) * share).round()
    }

    #[cfg(test)]
    pub(crate) fn size_at(self, reach: Reach, rem: Pixels) -> Pixels {
        self.set_at(reach).size.to_pixels(rem)
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn written(self) -> [String; 5] {
        let font = match self.font() {
            Font::System => "System",
            Font::Code => "Code",
        };
        let weights = [Reach::Desk, Reach::Handheld].map(|reach| self.set_at(reach).weight);
        assert!(weights[0] == weights[1], "{self:?} has a weight for each reach, and the table has room for one");
        let weight = match weights[0] {
            None => "As around it",
            Some(EMPHASIS) => "Medium",
            Some(weight) => panic!("{self:?} is {weight:?}, which the table has no word for"),
        };
        let size = |reach| format!("{}px", f32::from(self.set_at(reach).size.to_pixels(rem(reach))));
        [format!("{self:?}"), font.to_string(), size(Reach::Desk), weight.to_string(), size(Reach::Handheld)]
    }
}

/// For what's styled once for the whole app, with no window to ask, as the kit's tooltip is.
pub(crate) fn typeset_at<S: Styled>(element: S, kind: Type, reach: Reach) -> S {
    debug_assert!(kind.font() == Font::System, "{kind:?} is set with `typeset_code`, in the theme's font");
    sized(element, kind.set_at(reach))
}

fn sized<S: Styled>(element: S, set: Set) -> S {
    let element = element.text_size(set.size);
    let element = match set.line {
        Some(line) => element.line_height(line),
        None => element,
    };
    match set.weight {
        Some(weight) => element.font_weight(weight),
        None => element,
    }
}

pub trait Typeset: Styled + Sized {
    /// The system font is the window's, so it isn't named. Code is set with [`typeset_code`](Self::typeset_code), and a
    /// debug build refuses a `kind` of code here.
    #[must_use]
    fn typeset(self, kind: Type, window: &Window) -> Self {
        typeset_at(self, kind, Reach::of(window))
    }

    #[must_use]
    fn typeset_code(self, window: &Window, cx: &App) -> Self {
        sized(self, Type::Code.set(window)).font_family(Type::Code.family(cx))
    }

    #[must_use]
    fn emphasis(self) -> Self {
        self.font_weight(EMPHASIS)
    }

    /// Regular, upright, and with no line under or through it, each of which it would otherwise take from the text it's
    /// drawn among. GPUI clears a line only by making it no thickness.
    #[must_use]
    fn apart_from_its_text(mut self) -> Self {
        let text = self.text_style();
        text.font_weight = Some(FontWeight::NORMAL);
        text.font_style = Some(FontStyle::Normal);
        text.underline = Some(UnderlineStyle { thickness: px(0.0), ..UnderlineStyle::default() });
        text.strikethrough = Some(StrikethroughStyle { thickness: px(0.0), ..StrikethroughStyle::default() });
        self
    }
}

impl<E: Styled> Typeset for E {}

named! {
    /// A kind of text, by what it's for.
    Type {
        /// A page's name, the largest kind, since it says where you are.
        PageTitle,
        /// What an empty pane says is missing or went wrong.
        Heading,
        /// What to read: what the agent wrote, a prompt, a call's line, a row's name, and most of the rest.
        Body,
        /// Details beside or under what to read.
        Detail,
        /// Code, such as a command or a path.
        Code,
        /// What a key says, such as the `F` of Settings' `⌘ F`.
        Key,
        /// What's held with a key, smaller than the key that's pressed, as on the keys themselves.
        KeyHeld,
    }
}
