//! A box that says how something stands, with an icon, a line of words, how far it has got, and what can be done
//! about it, as a button, such as the one under a setting, or the one the microphone opens while dictation isn't
//! ready. It's a status, so a screen reader says it as it changes.

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::progress::Progress;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, HighlightStyle, InteractiveElement as _, IntoElement, ParentElement as _, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, StyledText, TestSupportExt as _, div,
};
use look::{IconSizing as _, Shaped as _, Typeset as _};

/// How something stands, to be drawn as a box.
pub struct StatusBox {
    /// The box's, for tests and a screen reader to find it by.
    pub id: &'static str,
    pub icon: Lucide,
    pub tone: Tone,
    /// Said first, in the text's colour, such as "Ready.".
    pub lead: Option<SharedString>,
    /// The rest, quieter.
    pub detail: SharedString,
    /// How far it has got, from 0 to 1, as a bar under the words.
    pub progress: Option<f32>,
    pub action: Option<Action>,
}

/// What the icon's colour says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    /// Ready, or done.
    Done,
    /// Under way.
    Busy,
    /// Something went wrong, or can't be done here.
    Problem,
    /// Nothing's under way, and something's still kept.
    Quiet,
}

/// A button in the box.
pub struct Action {
    /// The button's, for tests to find it by.
    pub id: &'static str,
    pub label: &'static str,
    /// It can't be pressed just now.
    pub off: bool,
    pub act: fn(&mut App),
}

impl StatusBox {
    /// What a screen reader says of it: its words, as they read.
    fn said(&self) -> String {
        match &self.lead {
            Some(lead) if self.detail.is_empty() => lead.to_string(),
            Some(lead) => format!("{lead} {}", self.detail),
            None => self.detail.to_string(),
        }
    }

    /// Draws it for the reach the app draws for: on a desk, one paragraph with the button at its end, and in the hand,
    /// the lead on a line of its own, and the button under the box, as wide as it, where a thumb finds it.
    pub fn draw(self, cx: &App) -> AnyElement {
        match look::Reach::now() {
            look::Reach::Desk => self.on_a_desk(cx),
            look::Reach::Handheld => self.in_the_hand(cx),
        }
    }

    fn icon(&self, cx: &App) -> Icon {
        let colors = look::colors(cx);
        let color = match self.tone {
            Tone::Done => colors.done,
            Tone::Busy => colors.text,
            Tone::Problem => colors.warning,
            Tone::Quiet => colors.text_muted,
        };
        Icon::new(self.icon).sized(look::IconSize::Regular).text_color(color).flex_none()
    }

    /// How far it has got, as a bar a screen reader reads as what's said.
    fn bar(&self, said: &str, cx: &App) -> Option<Progress> {
        let color = look::colors(cx).text;
        self.progress.map(|done| {
            let bar = Progress::new(format!("{}-progress", self.id)).value(done * 100.).color(color);
            bar.accessibility_label(said.to_string())
        })
    }

    fn in_the_hand(self, cx: &App) -> AnyElement {
        let colors = look::colors(cx);
        let said = self.said();
        let lead = self.lead.clone().map(|lead| div().text_color(colors.text).child(lead));
        let detail = (!self.detail.is_empty()).then(|| div().text_color(colors.text_muted).child(self.detail.clone()));
        let words = v_flex().children(lead).children(detail);
        let says = v_flex().flex_1().min_w_0().gap(look::Space::Small).child(words).children(self.bar(&said, cx));
        let boxed = h_flex()
            .id(self.id)
            .role(Role::Status)
            .aria_label(said)
            .test_support()
            .w_full()
            .items_start()
            .gap(look::Space::Medium)
            .p(look::Space::Medium)
            .corners(look::Corner::Control)
            .bg(colors.inset)
            .child(self.icon(cx))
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
            .typeset(look::Type::Body)
            .child(boxed)
            .children(action)
            .into_any_element()
    }

    fn on_a_desk(self, cx: &App) -> AnyElement {
        let colors = look::colors(cx);
        let icon = self.icon(cx);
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
            .min_h_11()
            .justify_center()
            .gap(look::Space::Small)
            // Less at the end, where a button stands in the room.
            .pl(look::Space::Medium)
            .pr(look::Space::Small)
            .py(look::Space::Small)
            .corners(look::Corner::Card)
            .border(look::EDGE)
            .border_color(colors.edge)
            .bg(colors.inset)
            .typeset(look::Type::Body)
            .child(h_flex().w_full().gap(look::Space::Medium).child(line).children(action))
            .children(bar)
            .into_any_element()
    }
}
