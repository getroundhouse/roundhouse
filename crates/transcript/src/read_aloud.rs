//! A finished turn's line has room beside its Copy for a button that reads its final message aloud. Only an app that
//! can speak fills it, so a transcript in one that can't has no such button.

use gpui_kit::{AnyElement, App, ElementId, Global, SharedString};
use protocol::model::{Seq, SessionId};

use crate::item_key::ItemKey;

/// A finished turn, by its chat and the event that ended it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TurnToRead {
    pub session: SessionId,
    pub ended: Seq,
}

impl TurnToRead {
    /// Named as the turn's Copy is, so a test finds either by the turn.
    pub fn button(&self) -> ElementId {
        ItemKey::Event(self.ended, 0).element("read-aloud")
    }
}

type Button = Box<dyn Fn(&TurnToRead, SharedString, &App) -> Option<AnyElement>>;

/// Draws the button for a turn, given the text it reads, or nothing, such as where speech is off.
pub struct ReadAloud(Button);

impl Global for ReadAloud {}

impl ReadAloud {
    pub fn set(button: impl Fn(&TurnToRead, SharedString, &App) -> Option<AnyElement> + 'static, cx: &mut App) {
        cx.set_global(Self(Box::new(button)));
    }

    pub(crate) fn button(turn: &TurnToRead, text: &str, cx: &App) -> Option<AnyElement> {
        (cx.try_global::<Self>()?.0)(turn, SharedString::from(text.to_string()), cx)
    }
}
