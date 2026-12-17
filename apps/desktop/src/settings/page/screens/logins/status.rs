use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex};
use gpui_kit::{App, Div, ParentElement as _, Styled as _, Window};
use look::{IconSize, IconSizing as _, Space};
use protocol::model::Account;

use super::Agents;
use super::words::{self, Standing};

pub(super) struct Status {
    pub(super) title: String,
    pub(super) note: Option<String>,
    pub(super) state: Standing,
}

impl Agents<'_> {
    pub(super) fn status(&self, a: &Account, cx: &App) -> Status {
        let state = words::standing(a.held_login.as_ref(), self.now_ms, cx);
        let (title, note) = match &state {
            Standing::Held(when) => ("Connected".into(), when.clone()),
            Standing::Disconnected => ("Disconnected".into(), None),
            Standing::Ended(when) => ("Expired".into(), Some(when.clone())),
            Standing::EndingSoon(when) => {
                let title = when.split_once(", on ").map_or(when.as_str(), |(title, _)| title);
                let date = a.held_login.and_then(|h| h.ends_at_ms).and_then(|at| look::date(at, cx));
                (title.into(), date.map(|date| format!("Token expires {date}")))
            }
        };
        Status { title, note, state }
    }
}

impl Status {
    pub(super) fn warning(&self, window: &Window, cx: &App) -> Option<Icon> {
        let colors = look::colors(cx);
        let ink = match self.state {
            Standing::EndingSoon(_) => colors.warning,
            Standing::Ended(_) => colors.error,
            Standing::Held(_) | Standing::Disconnected => return None,
        };
        Some(Icon::new(IconName::TriangleAlert).sized(IconSize::Regular, window).text_color(ink))
    }

    pub(super) fn list_label(&self, window: &Window, cx: &App) -> Div {
        self.label(self.warning(window, cx), cx)
    }

    pub(super) fn detail_label(&self, window: &Window, cx: &App) -> Div {
        let icon = match self.state {
            Standing::Held(_) => Some(
                Icon::new(IconName::CircleCheck).sized(IconSize::Regular, window).text_color(look::colors(cx).done),
            ),
            _ => self.warning(window, cx),
        };
        self.label(icon, cx)
    }

    fn label(&self, icon: Option<Icon>, cx: &App) -> Div {
        let c = look::colors(cx);
        let ink = match self.state {
            Standing::Held(_) => c.text,
            Standing::EndingSoon(_) => c.warning,
            Standing::Ended(_) => c.error,
            Standing::Disconnected => c.text_muted,
        };
        h_flex().gap(Space::Small).text_color(ink).children(icon).child(self.title.clone())
    }
}
