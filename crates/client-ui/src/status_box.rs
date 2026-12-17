//! It's a status, so a screen reader says it as it changes.

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::progress::Progress;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, HighlightStyle, InteractiveElement as _, IntoElement, ParentElement as _, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, StyledText, TestSupportExt as _, Window, div,
};
use look::{IconSizing as _, Shaped as _, Typeset as _};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    Settings,
    Popup,
}

pub struct StatusBox {
    pub id: &'static str,
    pub icon: Lucide,
    pub tone: Tone,
    /// Said first, in the text's colour, such as "Ready.".
    pub lead: Option<SharedString>,
    /// The rest, quieter.
    pub detail: SharedString,
    /// From 0 to 1, as a bar under the words.
    pub progress: Option<f32>,
    pub action: Option<Action>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Done,
    Busy,
    /// In amber: something to see to.
    Problem,
    /// In red: what was turned on or asked for didn't happen.
    Failed,
    /// Nothing's under way, and something's still kept.
    Quiet,
}

pub struct Action {
    pub id: &'static str,
    pub label: &'static str,
    /// It can't be pressed just now.
    pub off: bool,
    pub act: fn(&mut App),
}

impl StatusBox {
    fn said(&self) -> String {
        match &self.lead {
            Some(lead) if self.detail.is_empty() => lead.to_string(),
            Some(lead) => format!("{lead} {}", self.detail),
            None => self.detail.to_string(),
        }
    }

    pub fn draw(self, window: &Window, cx: &App) -> AnyElement {
        self.placed(Place::Settings, window, cx)
    }

    /// A popup or sheet dedicated to the status already groups its contents.
    pub fn in_popup(self, window: &Window, cx: &App) -> AnyElement {
        self.placed(Place::Popup, window, cx)
    }

    fn placed(self, place: Place, window: &Window, cx: &App) -> AnyElement {
        match look::Reach::of(window) {
            look::Reach::Desk => self.on_a_desk(place, window, cx),
            look::Reach::Handheld => self.in_the_hand(place, window, cx),
        }
    }

    fn icon(&self, window: &Window, cx: &App) -> Icon {
        let colors = look::colors(cx);
        let color = match self.tone {
            Tone::Done => colors.done,
            Tone::Busy => colors.text,
            Tone::Problem => colors.warning,
            Tone::Failed => colors.error,
            Tone::Quiet => colors.text_muted,
        };
        Icon::new(self.icon).sized(look::IconSize::Regular, window).text_color(color).flex_none()
    }

    fn bar(&self, said: &str, cx: &App) -> Option<Progress> {
        let color = look::colors(cx).text;
        self.progress.map(|done| {
            let bar = Progress::new(format!("{}-progress", self.id)).value(done * 100.0).color(color);
            bar.accessibility_label(said.to_string())
        })
    }

    fn in_the_hand(self, place: Place, window: &Window, cx: &App) -> AnyElement {
        let colors = look::colors(cx);
        let said = self.said();
        let lead = self.lead.clone().map(|lead| div().text_color(colors.text).child(lead));
        let detail = (!self.detail.is_empty()).then(|| div().text_color(colors.text_muted).child(self.detail.clone()));
        let words = v_flex().children(lead).children(detail);
        let says = v_flex().flex_1().min_w_0().gap(look::Space::Small).child(words).children(self.bar(&said, cx));
        let status = h_flex()
            .id(self.id)
            .role(Role::Status)
            .aria_label(said)
            .test_support()
            .w_full()
            .items_start()
            .gap(look::Space::Medium)
            .when(place == Place::Settings, |row| {
                row.p(look::Space::Medium).corners(look::Corner::Control).bg(colors.inset)
            })
            .child(self.icon(window, cx))
            .child(says);
        let action = self.action.map(|action| {
            let act = action.act;
            look::button(action.id, look::ButtonKind::Outlined, look::ControlSize::Large, action.label)
                .full_width()
                .off(action.off)
                .on_click(move |_, _, cx| act(cx))
        });
        v_flex()
            .w_full()
            .gap(look::Space::Medium)
            .typeset(look::Type::Body, window)
            .child(status)
            .children(action)
            .into_any_element()
    }

    fn on_a_desk(self, place: Place, window: &Window, cx: &App) -> AnyElement {
        let colors = look::colors(cx);
        let icon = self.icon(window, cx);
        let said = self.said();
        // One paragraph, so the detail wraps on from the lead, which only its colour sets apart.
        let lead = self.lead.as_ref().map_or(0, |lead| lead.len());
        let lead =
            (lead > 0).then(|| (0..lead, HighlightStyle { color: Some(colors.text), ..HighlightStyle::default() }));
        let words = StyledText::new(SharedString::from(said.clone())).with_highlights(lead);
        let line = h_flex()
            .w_full()
            .gap(look::Space::Small)
            .child(icon)
            .child(div().flex_1().min_w_0().text_color(colors.text_muted).child(words));
        let bar = self.bar(&said, cx);
        let action = self.action.map(|action| {
            let act = action.act;
            look::button(action.id, look::ButtonKind::Outlined, look::ControlSize::Small, action.label)
                .off(action.off)
                .on_click(move |_, _, cx| act(cx))
        });
        v_flex()
            .id(self.id)
            .role(Role::Status)
            .aria_label(said)
            .test_support()
            .w_full()
            .gap(look::Space::Small)
            .when(place == Place::Settings, |row| {
                row.min_h_11()
                    .justify_center()
                    // Less at the end, where a button stands in the room.
                    .pl(look::Space::Medium)
                    .pr(look::Space::Small)
                    .py(look::Space::Small)
                    .corners(look::Corner::Card)
                    .border(look::EDGE)
                    .border_color(look::surfaces(cx).status_edge)
                    .bg(colors.inset)
            })
            .typeset(look::Type::Body, window)
            .child(h_flex().w_full().gap(look::Space::Medium).child(line).children(action))
            .children(bar)
            .into_any_element()
    }
}
