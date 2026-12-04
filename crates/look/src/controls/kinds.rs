use gpui_kit::Hsla;
use gpui_kit::component::button::{Button as KitButton, ButtonVariants as _};

use crate::colors::Colors;
use crate::named::named;
use crate::theme::{PRESSED, UNDER_POINTER};

named! {
    /// What a button is for, which says how it's drawn.
    ButtonKind {
        /// An area's one main action, such as Create PR or Send, so nothing competes with the one obvious next step.
        Main,
        /// An ordinary button, such as the one that hides the sidebar.
        Borderless,
        /// A borderless button whose words and icon are muted, among what it's beside, such as a row's own buttons.
        Quiet,
        /// A borderless button whose words and icon are faint, such as the sidebar's Add project.
        Faint,
        /// One that opens something, such as the pull request or a menu of choices.
        Outlined,
        /// An answer that isn't the main one, such as a dialog's Not now.
        Edged,
        /// The answer that removes or forgets what can't be had back from where it's asked, such as Disconnect.
        Removes,
    }
}

impl ButtonKind {
    /// Draws the kit's button as this kind, but for its words' colour, which [`Self::words`] gives.
    pub(super) fn drawn(self, button: KitButton) -> KitButton {
        match self {
            // Its fill is the error colour, which the button sets, as it does a pull request's colour.
            ButtonKind::Main | ButtonKind::Removes => button.primary(),
            ButtonKind::Borderless | ButtonKind::Quiet | ButtonKind::Faint => button.ghost(),
            ButtonKind::Outlined => button.outline(),
            ButtonKind::Edged => button,
        }
    }

    /// `None` where it's the kit's colour for the kind.
    pub(super) fn words(self, colors: &Colors) -> Option<Hsla> {
        match self {
            ButtonKind::Quiet => Some(colors.text_muted),
            ButtonKind::Faint => Some(colors.text_faint),
            ButtonKind::Main
            | ButtonKind::Borderless
            | ButtonKind::Outlined
            | ButtonKind::Edged
            | ButtonKind::Removes => None,
        }
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn written(self) -> [String; 1] {
        [format!("{self:?}")]
    }
}

/// Under the pointer and pressed: lighter, and darker, as the main action is.
pub(super) fn filled_states(fill: Hsla, colors: &Colors) -> (Hsla, Hsla) {
    (fill.blend(UNDER_POINTER.of(colors.text)), fill.blend(PRESSED.of(colors.pane)))
}
