//! Under touch, a tap on what a card is for shows it, and a tap anywhere but the card puts it away. Unlike the kit's
//! card, something opened from it, such as a menu, can hold it open, and one can show on the keyboard's focus too.

use std::rc::Rc;
use std::time::Duration;

use gpui_kit::base::motion::{Presence, PresenceSample, Transition};
use gpui_kit::base::{POPUP_PRIORITY, Popup, Positioner, StyledExt as _, v_flex};
use gpui_kit::{
    Anchor, AnyElement, App, ClickEvent, Div, ElementId, Entity, FocusHandle, InteractiveElement as _, IntoElement,
    MouseButton, MouseDownEvent, ParentElement as _, RenderOnce, Role, SharedString, StatefulInteractiveElement as _,
    StyleRefinement, Styled as _, TestSupportExt as _, Window, deferred, div,
};

use super::keys::{KEY_CONTEXT, TabBack, TabOn};
use super::shown::{HoldOpen, Shown};
use crate::{Input, Space, motion};

const CLOSES_AFTER: Duration = Duration::ZERO;
/// How long a card with a button waits to close, so the pointer can cross the gap to the button.
const CROSSING: Duration = Duration::from_millis(300);

/// The content draws the card. Its anchor says where it opens if it fits.
pub fn hover_card(id: impl Into<ElementId>) -> HoverCard {
    HoverCard::new(id, motion::REST, CLOSES_AFTER)
}

pub fn hover_card_with_a_button(id: impl Into<ElementId>) -> HoverCard {
    HoverCard::new(id, motion::REST, CROSSING)
}

type Content = Box<dyn FnOnce(&HoldOpen, &mut Window, &mut App) -> AnyElement>;
pub(super) type OpenChange = Rc<dyn Fn(&bool, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct HoverCard {
    id: ElementId,
    anchor: Anchor,
    positioner: Option<Positioner>,
    trigger: Option<AnyElement>,
    trigger_style: StyleRefinement,
    content: Option<Content>,
    open_delay: Duration,
    close_delay: Duration,
    on_open_change: Option<OpenChange>,
    on_focus: Option<Focusable>,
    fades: bool,
    dismissible: bool,
}

/// What assistive apps read out as what the card is for takes the focus.
struct Focusable {
    role: Role,
    label: SharedString,
    said: SharedString,
}

impl HoverCard {
    pub(super) fn new(id: impl Into<ElementId>, open_delay: Duration, close_delay: Duration) -> Self {
        Self {
            id: id.into(),
            anchor: Anchor::TopCenter,
            positioner: None,
            trigger: None,
            trigger_style: StyleRefinement::default(),
            content: None,
            open_delay,
            close_delay,
            on_open_change: None,
            on_focus: None,
            fades: false,
            dismissible: false,
        }
    }

    #[must_use]
    pub fn anchor(mut self, anchor: impl Into<Anchor>) -> Self {
        self.anchor = anchor.into();
        self
    }

    /// Positions a hover preview independently of its trigger. Touch and dismissible cards use the trigger
    /// to tell which presses are outside it and keep the usual popup placement.
    #[must_use]
    pub fn positioned_by(mut self, positioner: Positioner) -> Self {
        self.positioner = Some(positioner);
        self
    }

    #[must_use]
    pub fn fades(mut self) -> Self {
        self.fades = true;
        self
    }

    #[must_use]
    pub fn trigger(mut self, trigger: impl IntoElement) -> Self {
        self.trigger = Some(trigger.into_any_element());
        self
    }

    #[must_use]
    pub fn trigger_style(mut self, style: StyleRefinement) -> Self {
        self.trigger_style = style;
        self
    }

    /// Escape and a press outside can dismiss a card whose buttons have focus.
    #[must_use]
    pub fn dismissible(mut self) -> Self {
        self.dismissible = true;
        self
    }

    /// Made each time it's drawn open, and given a [`HoldOpen`] for whatever in it opens something the card has to stay
    /// open for.
    #[must_use]
    pub fn content<E: IntoElement>(
        mut self,
        content: impl FnOnce(&HoldOpen, &mut Window, &mut App) -> E + 'static,
    ) -> Self {
        self.content = Some(Box::new(move |hold, window, cx| content(hold, window, cx).into_any_element()));
        self
    }

    /// Lets what the card is for take the focus, which makes that one of Tab's stops, and the card shows at once, since
    /// the focus was moved there on purpose. What it's for is said to assistive apps as `role`, named `label`, with
    /// what the card says as `said`, since they can't see it.
    #[must_use]
    pub fn on_focus(mut self, role: Role, label: impl Into<SharedString>, said: impl Into<SharedString>) -> Self {
        self.on_focus = Some(Focusable { role, label: label.into(), said: said.into() });
        self
    }

    #[must_use]
    pub fn on_open_change(mut self, changed: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_open_change = Some(Rc::new(changed));
        self
    }
}

impl RenderOnce for HoverCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (open_delay, close_delay, on_open_change) = (self.open_delay, self.close_delay, self.on_open_change);
        let shown = window.use_keyed_state(self.id.clone(), cx, |_, _| Shown::default());
        let focuses = self.on_focus.is_some();
        let (open, opening, focus, trigger_at) = shown.update(cx, |shown, cx| {
            (shown.open_delay, shown.close_delay, shown.on_open_change) = (open_delay, close_delay, on_open_change);
            (shown.open, shown.opening, focuses.then(|| shown.focus(window, cx)), shown.trigger_at.clone())
        });
        let in_card = focus.as_ref().map(|focus| focus.card.clone());
        let touch = Input::of(window) == Input::Touch;
        let dismissible = self.dismissible && open;
        let trigger = trigger(&shown, self.trigger, dismissible, window);
        let trigger = match (focus, self.on_focus) {
            (Some(focus), Some(said)) => trigger
                .role(said.role)
                .aria_label(said.label)
                .aria_description(said.said)
                .test_support()
                .track_focus(&focus.trigger)
                .key_context(KEY_CONTEXT)
                .on_action(window.listener_for(&shown, |shown, _: &TabOn, window, cx| shown.tab_on(window, cx)))
                .into_any_element(),
            _ => trigger.into_any_element(),
        };
        let presence = self.fades.then(|| {
            let duration = if open { motion::OPENS } else { motion::CLOSES };
            Presence::new(self.id.clone(), open).transition(Transition::new(duration)).sample(window, cx)
        });
        let showing = presence.map_or(open, PresenceSample::should_render);
        let card = self.content.filter(|_| showing).map(|content| {
            let hold = HoldOpen { shown: shown.downgrade(), opening };
            around_content(&shown, in_card, dismissible, window)
                .opacity(presence.map_or(1.0, |frame| frame.progress))
                .child(content(&hold, window, cx))
        });
        if let Some(positioner) = self.positioner.filter(|_| !touch && !self.dismissible) {
            let placed = card.map(|card| deferred(positioner.occlude().child(card)).with_priority(POPUP_PRIORITY));
            return div()
                .id(self.id)
                .refine_style(&self.trigger_style)
                .child(trigger)
                .children(placed)
                .into_any_element();
        }
        let popup = Popup::new(self.id, trigger)
            .refine_style(&self.trigger_style)
            .anchor(self.anchor)
            .offset(Space::XSmall.size())
            .flip();
        let popup =
            if dismissible || touch { popup.on_position(move |_, bounds| trigger_at.set(Some(bounds))) } else { popup };
        match card {
            Some(card) => popup.content(card),
            None => popup,
        }
        .into_any_element()
    }
}

fn trigger(
    shown: &Entity<Shown>,
    content: Option<AnyElement>,
    dismissible: bool,
    window: &Window,
) -> gpui_kit::Stateful<Div> {
    // As big as the box `trigger_style` lays out, so what it's for can fill that, as a tab fills its bar's height.
    let trigger = div().id("trigger").size_full().children(content);
    let trigger = if Input::of(window) == Input::Touch {
        trigger.on_click(window.listener_for(shown, |shown, _: &ClickEvent, window, cx| shown.tapped(window, cx)))
    } else {
        trigger.on_hover(window.listener_for(shown, |shown, on: &bool, window, cx| shown.on_trigger(*on, window, cx)))
    };
    if dismissible { trigger.capture_key_down(window.listener_for(shown, Shown::escape)) } else { trigger }
}

/// What holds a card's content, in front of what's under it, so the pointer on the card isn't on that too.
fn around_content(
    shown: &Entity<Shown>,
    in_card: Option<FocusHandle>,
    dismissible: bool,
    window: &mut Window,
) -> gpui_kit::Stateful<Div> {
    let on_card = window.listener_for(shown, |shown, on: &bool, window, cx| shown.on_card(*on, window, cx));
    // A trigger can sit in a row whose text stays on one line.
    let mut around = v_flex().id("content").whitespace_normal().occlude().tab_group().on_hover(on_card);
    if dismissible {
        around = around.capture_key_down(window.listener_for(shown, Shown::escape));
    }
    if dismissible || Input::of(window) == Input::Touch {
        around = around.on_mouse_down_out(window.listener_for(shown, |shown, event: &MouseDownEvent, window, cx| {
            shown.pressed_off_the_card(event.position, window, cx);
        }));
    }
    if let Some(focus) = in_card {
        around = around
            .track_focus(&focus)
            .key_context(KEY_CONTEXT)
            // A press on the card leaves the focus where it is, as one on a button does.
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_action(window.listener_for(shown, |shown, _: &TabOn, window, cx| shown.tab_on(window, cx)))
            .on_action(window.listener_for(shown, |shown, _: &TabBack, window, cx| shown.tab_back(window, cx)));
    }
    around
}
