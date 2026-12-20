//! A finished turn's Read aloud, on this Mac: one final message at a time, read with speech's voice, which the button
//! beside the turn's Copy starts and stops. Until speech is ready, the button opens a card that asks to turn it on,
//! and the message is read once it's ready. Nothing is told to the hub, so the chat doesn't change.

use client_core::conversation::{Part, Readiness};
use client_transcript::{ReadAloud, TurnToRead};
use conversation::{Aloud, Conversations};
use gpui_kit::component::popover::Popover;
use gpui_kit::{Anchor, AnyElement, App, Entity, Global, IntoElement, SharedString, Subscription, WeakEntity};
use look::Region;

use crate::workspace_pane::{CardIds, SetUpCard};

pub const READ_ALOUD_CARD: &str = Region::ReadAloudCard.id();
pub const READ_ALOUD_TURN_ON: &str = "read-aloud-turn-on";
pub const READ_ALOUD_RETRY: &str = "read-aloud-retry";
pub const READ_ALOUD_NOT_NOW: &str = "read-aloud-not-now";

const SAYS: &str = "Hear the agent's final message read out. It needs speech, downloaded once, which runs on this Mac.";

struct ReadingAloud {
    aloud: Aloud<TurnToRead>,
    /// The turn whose card is open, with what it reads once speech is ready.
    asking: Option<(TurnToRead, SharedString)>,
    /// Each hub's conversations, so this voice and a conversation's never speak at once.
    conversations: Vec<WeakEntity<Conversations>>,
    /// Whether what the voice says is being taken in, which starts with the voice.
    listening: bool,
    /// As [`crate::conversing::speech_offered`] last said, so the buttons come and go as Speech is chosen.
    offered: bool,
    _following: [Subscription; 2],
}

impl Global for ReadingAloud {}

/// Once speech's voices are set up, as the app starts.
pub(crate) fn start(cx: &mut App) {
    let following =
        [crate::conversing::observe_speech(cx, speech_changed), crate::settings::observe_in_app(cx, settings_changed)];
    let (aloud, offered) = (Aloud::default(), crate::conversing::speech_offered(cx));
    let conversations = Vec::new();
    cx.set_global(ReadingAloud {
        aloud,
        asking: None,
        conversations,
        listening: false,
        offered,
        _following: following,
    });
    ReadAloud::set(button, cx);
}

/// A conversation's voice starting stops this one, as pressing Read aloud stops a conversation's.
pub(crate) fn follow(conversations: &Entity<Conversations>, cx: &mut App) {
    if cx.has_global::<ReadingAloud>() {
        let held = &mut cx.global_mut::<ReadingAloud>().conversations;
        held.retain(|conversations| conversations.upgrade().is_some());
        held.push(conversations.downgrade());
    }
}

/// What the conversations here are reading changed.
pub(crate) fn conversations_changed(conversations: &Entity<Conversations>, cx: &mut App) {
    if conversations.read(cx).speaking_here() {
        stop(cx);
    }
}

fn button(turn: &TurnToRead, text: SharedString, cx: &App) -> Option<AnyElement> {
    let reading = cx.try_global::<ReadingAloud>()?;
    if !crate::conversing::speech_offered(cx) || reading.conversation_here(turn, cx) {
        return None;
    }
    let now = reading.aloud.reading() == Some(turn);
    let asking = reading.asking.as_ref().is_some_and(|(asked, _)| asked == turn);
    let pressed = turn.clone();
    let trigger = look::read_aloud_button(turn.button(), now, cx)
        .on_click(move |_, _, cx| press(pressed.clone(), text.clone(), cx));
    let card = Popover::new(SharedString::from(format!("read-aloud-card/{}", turn.ended)))
        .anchor(Anchor::BottomLeft)
        .appearance(false)
        .open(asking)
        .on_open_change(|open, _, cx| {
            if !open {
                close_the_card(cx);
            }
        })
        .trigger(trigger)
        .content(|_, _, cx| card(cx));
    Some(look::in_the_cutout(card, cx).into_any_element())
}

impl ReadingAloud {
    /// Its replies are read out already.
    fn conversation_here(&self, turn: &TurnToRead, cx: &App) -> bool {
        let here = |conversations: &WeakEntity<Conversations>| {
            let conversations = conversations.upgrade()?;
            Some(conversations.read(cx).get(&turn.session)?.is_here())
        };
        self.conversations.iter().any(|conversations| here(conversations) == Some(true))
    }
}

fn press(turn: TurnToRead, text: SharedString, cx: &mut App) {
    if cx.global::<ReadingAloud>().aloud.reading() == Some(&turn) {
        stop(cx);
    } else if !read(turn.clone(), &text, cx) {
        cx.global_mut::<ReadingAloud>().asking = Some((turn, text));
        cx.refresh_windows();
    }
}

/// Reads nothing, and says so, until speech is ready.
fn read(turn: TurnToRead, text: &str, cx: &mut App) -> bool {
    let Some(voices) = crate::conversing::voices(cx).cloned() else { return false };
    let reading = cx.global_mut::<ReadingAloud>();
    if !reading.aloud.read(&voices, turn, text) {
        return false;
    }
    reading.asking = None;
    if !reading.listening
        && let Some(updates) = reading.aloud.updates()
    {
        reading.listening = true;
        cx.spawn(async move |cx| {
            while let Ok(update) = updates.recv_async().await {
                cx.update(|cx| {
                    let Some(voices) = crate::conversing::voices(cx).cloned() else { return };
                    if cx.global_mut::<ReadingAloud>().aloud.heard(&voices, update) {
                        cx.refresh_windows();
                    }
                });
            }
        })
        .detach();
    }
    for conversations in
        cx.global::<ReadingAloud>().conversations.iter().filter_map(WeakEntity::upgrade).collect::<Vec<_>>()
    {
        conversations.read(cx).stop_voices_here();
    }
    cx.refresh_windows();
    true
}

fn stop(cx: &mut App) {
    let reading = cx.global_mut::<ReadingAloud>();
    if reading.aloud.reading().is_some() {
        reading.aloud.stop();
        cx.refresh_windows();
    }
}

/// Reads what the card asked for once speech is ready, and stops reading once it's turned off.
fn speech_changed(cx: &mut App) {
    if crate::conversing::speech(cx) != Readiness::Ready {
        stop(cx);
        return;
    }
    if let Some((turn, text)) = cx.global::<ReadingAloud>().asking.clone() {
        read(turn, &text, cx);
    }
}

/// Speech turned off from asking first changes no voice, so it's heard here.
fn settings_changed(cx: &mut App) {
    let offered = crate::conversing::speech_offered(cx);
    let reading = cx.global_mut::<ReadingAloud>();
    if std::mem::replace(&mut reading.offered, offered) != offered {
        reading.asking = None;
        cx.refresh_windows();
    }
}

fn close_the_card(cx: &mut App) {
    if cx.global_mut::<ReadingAloud>().asking.take().is_some() {
        cx.refresh_windows();
    }
}

fn card(cx: &mut App) -> AnyElement {
    let speech = crate::conversing::speech(cx);
    let card = SetUpCard {
        region: Region::ReadAloudCard,
        heading: "Read aloud",
        says: SAYS,
        turn_on: (speech == Readiness::NotOn).then(|| ("Turn on speech".to_string(), vec![Part::Speech])),
        retry: matches!(speech, Readiness::Failed(_)).then_some(Part::Speech),
        parts: vec![(Part::Speech, speech)],
        ids: CardIds { turn_on: READ_ALOUD_TURN_ON, retry: READ_ALOUD_RETRY, not_now: READ_ALOUD_NOT_NOW },
    };
    card.draw(close_the_card, cx)
}
