use gpui_kit::Hsla;
use gpui_kit::assets::IconName;

use crate::colors::Colors;
use crate::named::named;

named! {
    /// What a banner says, which its colour and its icon follow.
    BannerKind {
        /// Something went wrong, such as a change the hub refused.
        Error,
        /// Something's wrong that may cost something later, such as setup that failed or agents that can't push.
        Warning,
        /// Something to know, which needs nothing done, such as setup that's running.
        Note,
    }
}

impl BannerKind {
    pub(super) fn tone(self, colors: &Colors) -> Hsla {
        match self {
            BannerKind::Error => colors.error,
            BannerKind::Warning => colors.warning,
            BannerKind::Note => colors.text_muted,
        }
    }

    pub(super) fn icon(self) -> IconName {
        match self {
            BannerKind::Error => IconName::CircleX,
            BannerKind::Warning => IconName::TriangleAlert,
            BannerKind::Note => IconName::Info,
        }
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn written(self) -> [String; 2] {
        let tone = match self {
            BannerKind::Error => "error",
            BannerKind::Warning => "warning",
            BannerKind::Note => "text_muted",
        };
        [format!("{self:?}"), tone.to_string()]
    }
}
