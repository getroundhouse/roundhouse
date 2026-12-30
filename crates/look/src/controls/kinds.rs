use gpui_kit::component::button::{Button as KitButton, ButtonCustomVariant, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, Selectable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{App, Hsla, Styled};

use crate::colors::Colors;
use crate::named::named;
use crate::surfaces::line;
use crate::theme::{PRESSED, UNDER_POINTER};
use crate::{Typeset as _, Work, colors};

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
    pub(super) fn painted(self, kit: KitButton, work: Option<Work>, off: bool, waiting: bool, cx: &App) -> KitButton {
        let colors = colors(cx);
        let fill = match (self, work) {
            (Self::Removes, _) => Some(colors.error),
            (Self::Main, Some(work)) => work.hue(colors),
            _ => None,
        };
        if off && !waiting {
            return self.dimmed(kit, fill, cx);
        }
        match (fill, work) {
            // The kit draws a custom button's colour faintly, so the fill is set on the button itself, which hover and
            // press still change. Not while it's off, since the kit lays the button's own style over its greyed-out
            // one, which would keep the fill.
            (Some(fill), _) => {
                let (under_the_pointer, pressed) = filled_states(fill, colors);
                let style = ButtonCustomVariant::new(cx)
                    .color(fill)
                    .foreground(crate::surfaces(cx).on_light)
                    .hover(under_the_pointer)
                    .active(pressed);
                let active = kit.is_selected() || kit.is_open();
                kit.custom(style).when(!off, |kit| kit.bg(if active { pressed } else { fill }))
            }
            (None, _) if self == ButtonKind::Main && waiting => {
                kit.bg(colors.button).text_color(colors.text_muted).border_color(colors.control_edge)
            }
            (None, _) if self == ButtonKind::Main => {
                let s = crate::surfaces(cx);
                let style = ButtonCustomVariant::new(cx)
                    .color(s.main)
                    .foreground(s.on_main)
                    .hover(s.main_hover)
                    .active(s.main_pressed);
                let fill = if kit.is_selected() || kit.is_open() { s.main_pressed } else { s.main };
                let kit = kit.custom(style).bg(fill).text_color(s.on_main).emphasis();
                Styled::shadow(kit, vec![line(s.main_edge)])
            }
            (None, Some(work)) if self == ButtonKind::Outlined => {
                kit.border_color(work.edge(colors)).text_color(work.text(colors))
            }
            _ => kit,
        }
    }

    /// The words fade equally on every button. A filled button keeps only a tint of its colour.
    #[expect(clippy::disallowed_methods, reason = "the disabled state fades the text by half and the fill to 15%")]
    fn dimmed(self, kit: KitButton, fill: Option<Hsla>, cx: &App) -> KitButton {
        let colors = colors(cx);
        let kit = kit.text_color(colors.text_muted.opacity(0.5));
        match self {
            Self::Main | Self::Removes => {
                let tint = fill.unwrap_or(colors.main).opacity(0.15);
                kit.bg(tint).border_color(tint)
            }
            Self::Edged => kit.bg(cx.theme().input_background().opacity(0.5)),
            Self::Borderless | Self::Quiet | Self::Faint | Self::Outlined => kit,
        }
    }

    pub(crate) fn focused<B: Styled>(self, action: B, colors: &Colors) -> B {
        let mut edges = Vec::new();
        if self == Self::Removes {
            // Separate two warm colours with a dark hairline inside the focus outline.
            edges.push(gpui_kit::BoxShadow { spread_radius: crate::EDGE * 2.0, ..line(colors.inset) });
        }
        edges.push(line(colors.brand));
        action.border_color(colors.brand).shadow(edges)
    }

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
pub(crate) fn filled_states(fill: Hsla, colors: &Colors) -> (Hsla, Hsla) {
    (fill.blend(UNDER_POINTER.of(colors.text)), fill.blend(PRESSED.of(colors.pane)))
}
