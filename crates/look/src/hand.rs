use gpui_kit::component::Disableable;
use gpui_kit::{CursorStyle, Styled};

/// The kit gives its buttons the arrow, as a Mac's buttons have, so each one asks for the hand here.
pub trait Hand: Styled + Sized {
    #[must_use]
    fn hand(self) -> Self {
        self.cursor_pointer()
    }

    /// Shows the hand only while `pressable`, for what's off without being greyed out, such as a button that's waiting.
    #[must_use]
    fn hand_while(self, pressable: bool) -> Self {
        if pressable { self.hand() } else { self }
    }

    /// What drags it closes the hand while it does, with the kit's `set_active_drag_cursor_style`.
    #[must_use]
    fn grab(self) -> Self {
        self.cursor(CursorStyle::OpenHand)
    }
}

impl<T: Styled> Hand for T {}

pub trait Off: Disableable + Styled + Sized {
    /// Set together, since the kit lays a button's own style over its disabled one, so a hand given to a button that's
    /// then turned off would stay.
    #[must_use]
    fn off_while(self, off: bool) -> Self {
        self.disabled(off).hand_while(!off)
    }
}

impl<T: Disableable + Styled> Off for T {}

#[cfg(test)]
mod tests {
    use gpui_kit::component::button::Button;
    use gpui_kit::{CursorStyle, div};

    use super::*;

    #[test]
    fn what_can_be_pressed_asks_for_the_hand() {
        assert_eq!(div().hand().style().mouse_cursor, Some(CursorStyle::PointingHand));
        assert_eq!(Button::new("on").off_while(false).style().mouse_cursor, Some(CursorStyle::PointingHand));
    }

    #[test]
    fn whats_off_is_left_the_cursor_the_kit_gives_it() {
        assert_eq!(Button::new("off").off_while(true).style().mouse_cursor, None);
        assert_eq!(Button::new("waiting").hand_while(false).style().mouse_cursor, None);
    }
}
