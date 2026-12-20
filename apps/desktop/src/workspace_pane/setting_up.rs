use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};

use client_core::conversation::{Needs, Part, Readiness};
use client_core::this_device::Choice;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::popover::Popover;
use gpui_kit::component::progress::Progress;
use gpui_kit::component::{Icon, Selectable, h_flex, v_flex};
use gpui_kit::{
    Anchor, AnyElement, App, Context, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    Styled as _, TestSupportExt as _, Window, div,
};
use look::Region;
use protocol::model::SessionId;

use super::WorkspacePane;
use crate::settings::change;

pub const CONVERSATION_TURN_ON: &str = "conversation-turn-on";
pub const CONVERSATION_NOT_NOW: &str = "conversation-not-now";
pub const CONVERSATION_RETRY: &str = "conversation-retry";
pub const CONVERSATION_CARD: &str = Region::ConversationCard.id();
pub const DICTATION_PROGRESS: &str = "conversation-dictation-progress";
pub const SPEECH_PROGRESS: &str = "conversation-speech-progress";

const SAYS: &str = "Talk with the agent and hear its replies. It needs dictation and speech, downloaded once, which \
                    run on this Mac, so nothing you say leaves it.";

pub(super) struct SettingUp {
    chat: SessionId,
    /// Held by the card while it's drawn, so the mode starts by itself only while the card shows.
    shown: Rc<()>,
    /// A number new to each card, so a card opened again doesn't keep what an earlier one held.
    number: usize,
}

static NEXT: AtomicUsize = AtomicUsize::new(0);

struct Shown(#[expect(dead_code, reason = "held only to be counted")] Rc<()>);

impl WorkspacePane {
    fn setting_up_here(&self) -> bool {
        self.setting_up.as_ref().is_some_and(|setting_up| Some(&setting_up.chat) == self.active.as_ref())
    }

    /// It opens only from the mode's button, or from Take over and Take back where conversation mode can be.
    /// Elsewhere, nothing happens.
    pub(super) fn set_up(&mut self, cx: &mut Context<Self>) {
        let Some(chat) = self.active.clone() else { return };
        let card_shows = self.showing() == super::Showing::Chat
            && match self.conversations.read(cx).get(&chat) {
                None => crate::conversing::offered(cx),
                Some(conversation) => !conversation.is_here() && crate::conversing::converses_here(cx),
            };
        if card_shows {
            self.setting_up =
                Some(SettingUp { chat, shown: Rc::new(()), number: NEXT.fetch_add(1, Ordering::Relaxed) });
            cx.notify();
        }
    }

    /// A card for another chat than the one showing has closed.
    pub(super) fn start_once_ready(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.setting_up.is_some() && !self.setting_up_here() {
            self.setting_up = None;
        }
        let shows = self.setting_up.as_ref().is_some_and(|setting_up| Rc::strong_count(&setting_up.shown) > 1);
        if shows && crate::conversing::needs(cx).ready() {
            self.setting_up = None;
            self.start_conversation(window, cx);
        }
        cx.notify();
    }

    pub(super) fn with_setup_card(
        &self,
        trigger: impl Selectable + IntoElement + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let pane = cx.entity().downgrade();
        Popover::new("conversation-setup")
            .anchor(Anchor::BottomRight)
            .appearance(false)
            .open(self.setting_up_here())
            .on_open_change(move |open, _, cx| {
                if !open {
                    let _ = pane.update(cx, |pane, cx| {
                        pane.setting_up = None;
                        cx.notify();
                    });
                }
            })
            .trigger(trigger)
            .content({
                let pane = cx.entity().downgrade();
                let shown = self.setting_up.as_ref().map(|setting_up| (setting_up.number, setting_up.shown.clone()));
                move |_, window, cx| {
                    if let Some((number, shown)) = &shown {
                        let key = ("conversation-card-shown", *number);
                        window.use_keyed_state(key, cx, |_, _| Shown(shown.clone()));
                    }
                    card(&crate::conversing::needs(cx), pane.clone(), cx)
                }
            })
            .into_any_element()
    }
}

fn card(needs: &Needs, pane: gpui_kit::WeakEntity<WorkspacePane>, cx: &mut App) -> AnyElement {
    let card = SetUpCard {
        region: Region::ConversationCard,
        heading: "Conversation mode",
        says: SAYS,
        parts: Part::ALL.map(|part| (part, needs.of(part).clone())).to_vec(),
        turn_on: needs.turn_on().map(|label| (label, needs.not_on())),
        retry: needs.failed(),
        ids: CardIds { turn_on: CONVERSATION_TURN_ON, retry: CONVERSATION_RETRY, not_now: CONVERSATION_NOT_NOW },
    };
    let not_now = move |cx: &mut App| {
        let _ = pane.update(cx, |pane, cx| {
            pane.setting_up = None;
            cx.notify();
        });
    };
    card.draw(not_now, cx)
}

/// A card that asks to get what something on this Mac needs ready: how each part stands, then Turn on, while any
/// isn't, Retry, after a download that failed, and Not now.
pub(crate) struct SetUpCard {
    pub(crate) region: Region,
    pub(crate) heading: &'static str,
    pub(crate) says: &'static str,
    pub(crate) parts: Vec<(Part, Readiness)>,
    /// Its words, and the parts it turns on.
    pub(crate) turn_on: Option<(String, Vec<Part>)>,
    pub(crate) retry: Option<Part>,
    pub(crate) ids: CardIds,
}

/// So a test finds each card's own buttons.
pub(crate) struct CardIds {
    pub(crate) turn_on: &'static str,
    pub(crate) retry: &'static str,
    pub(crate) not_now: &'static str,
}

impl SetUpCard {
    pub(crate) fn draw(self, not_now: impl Fn(&mut App) + 'static, cx: &mut App) -> AnyElement {
        let SetUpCard { region, heading, says, parts, turn_on, retry, ids } = self;
        let colors = look::colors(cx);
        let rows = parts.iter().map(|(part, readiness)| row(*part, readiness, cx));
        let turn_on = turn_on.map(|(label, parts)| {
            look::button(ids.turn_on, look::ButtonKind::Main, look::ControlSize::Regular, label)
                .on_click(move |_, _, cx| self::turn_on(&parts, cx))
        });
        let retry = retry.map(|part| {
            look::button(ids.retry, look::ButtonKind::Outlined, look::ControlSize::Regular, "Retry")
                .on_click(move |_, _, cx| self::retry(part, cx))
        });
        let not_now = look::button(ids.not_now, look::ButtonKind::Outlined, look::ControlSize::Regular, "Not now")
            .on_click(move |_, _, cx| not_now(cx));
        look::card(look::CardKind::Over, look::CardWidth::Regular)
            .region(region)
            .heading(look::card_heading(heading))
            .under_heading(div().text_color(colors.text_muted).child(says))
            .child(v_flex().w_full().gap(look::Space::Medium).children(rows))
            .child(h_flex().gap(look::Space::Small).children(turn_on).children(retry).child(not_now))
            .into_any_element()
    }
}

fn row(part: Part, readiness: &Readiness, cx: &App) -> AnyElement {
    let colors = look::colors(cx);
    let (icon, color) = match readiness {
        Readiness::Ready => (Lucide::CircleCheck, colors.done),
        Readiness::Failed(_) => (Lucide::TriangleAlert, colors.warning),
        Readiness::Downloading(_) => (Lucide::Download, colors.text),
        Readiness::Preparing => (Lucide::LoaderCircle, colors.text),
        Readiness::NotOn => (Lucide::CircleDashed, colors.text_faint),
    };
    let size = match part {
        Part::Dictation => client_ui::dictation_status::model_size(),
        Part::Speech => crate::conversing::size(),
    };
    let says = SharedString::from(readiness.says());
    let line = h_flex()
        .w_full()
        .gap(look::Space::Small)
        .child(Icon::new(icon).text_color(color).flex_none())
        .child(div().text_color(colors.text).child(part.name()))
        .child(div().text_color(colors.text_faint).child(size))
        .child(div().flex_1())
        .child(
            div()
                .text_color(if *readiness == Readiness::Ready { colors.done } else { colors.text_muted })
                .child(says.clone()),
        );
    let bar = match readiness {
        Readiness::Downloading(Some(done)) => {
            let id = match part {
                Part::Dictation => DICTATION_PROGRESS,
                Part::Speech => SPEECH_PROGRESS,
            };
            let bar =
                Progress::new(format!("{id}-bar")).value(done * 100.0).color(colors.text).accessibility_label(says);
            Some(div().id(id).test_support().w_full().child(bar))
        }
        _ => None,
    };
    v_flex().w_full().gap(look::Space::XSmall).child(line).children(bar).into_any_element()
}

/// Turns these parts on in Settings too.
pub(super) fn turn_on(parts: &[Part], cx: &mut App) {
    change(cx, |settings| {
        for part in parts {
            match part {
                Part::Dictation => settings.dictation = Choice::On,
                Part::Speech => settings.speech = Choice::On,
            }
        }
    });
}

pub(super) fn retry(part: Part, cx: &mut App) {
    match part {
        Part::Dictation => crate::dictating::retry(cx),
        Part::Speech => crate::conversing::retry(cx),
    }
}
