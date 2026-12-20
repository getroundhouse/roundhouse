use gpui_kit::{App, Styled};

use crate::cards::CardKind;
use crate::colors::colors;
use crate::shape::EDGE;

pub trait Lined: Styled + Sized {
    #[must_use]
    fn line_under(self, cx: &App) -> Self {
        self.border_b(EDGE).border_color(colors(cx).edge)
    }

    #[must_use]
    fn line_over(self, cx: &App) -> Self {
        self.border_t(EDGE).border_color(colors(cx).edge)
    }

    #[must_use]
    fn line_left(self, cx: &App) -> Self {
        self.border_l(EDGE).border_color(colors(cx).edge)
    }

    #[must_use]
    fn line_right(self, cx: &App) -> Self {
        self.border_r(EDGE).border_color(colors(cx).edge)
    }

    #[must_use]
    fn line_over_on(self, kind: CardKind, cx: &App) -> Self {
        self.border_t(EDGE).border_color(kind.line(colors(cx)))
    }
}

impl<E: Styled> Lined for E {}
