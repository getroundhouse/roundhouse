use gpui_kit::Hsla;

use super::contrast::Contrast;
use super::made::Made;
use super::palette::{Colors, DARK};
use super::ramp::Stop;

/// A role of [`Colors`] with its name and how it's made, for the board and the spec's table that show every one.
#[derive(Clone, Copy, Debug)]
pub struct NamedColor {
    pub group: &'static str,
    pub name: &'static str,
    pub color: Hsla,
    pub(super) made: Made,
}

impl NamedColor {
    /// `#rrggbbaa` if it isn't opaque.
    pub fn hex(&self) -> String {
        crate::theme::hex(self.color)
    }

    /// The contrast on the pane it's lightened to reach, if it's made as text is.
    pub fn text_contrast(&self) -> Option<f64> {
        if let Made::Text(Contrast(contrast)) = self.made { Some(contrast) } else { None }
    }

    /// The contrast on the pane the brand is paled toward the text to reach, if it's a tint of the brand.
    pub fn tint_contrast(&self) -> Option<f64> {
        if let Made::Tint(Contrast(contrast)) = self.made { Some(contrast) } else { None }
    }

    /// The share of the brand washed over the pane, from 0 to 1, if it's a wash.
    pub fn wash(&self) -> Option<f64> {
        if let Made::Wash(share) = self.made { Some(share) } else { None }
    }
}

/// One stop of the greys, whether or not a role is it.
#[derive(Clone, Debug)]
pub struct Grey {
    pub color: Hsla,
    /// In the order [`Colors::roles`] gives them.
    pub roles: Vec<&'static str>,
}

impl Grey {
    pub fn hex(&self) -> String {
        crate::theme::hex(self.color)
    }
}

impl Colors {
    /// Every stop of the greys from the darkest, with the roles that are it.
    pub fn greys(&self) -> Vec<Grey> {
        let roles = self.roles();
        let grey = |stop: u8| Grey {
            color: DARK.greys.grey(Stop(stop)).into(),
            roles: roles.iter().filter(|role| role.made == Made::Grey(Stop(stop))).map(|role| role.name).collect(),
        };
        (0..DARK.greys.stops).map(grey).collect()
    }
}
