//! Page Up and Page Down scroll the chat from the composer, or a question in its place, which have little use for
//! them, so the chat can be read back while a prompt is written.

use client_transcript::{StepBack, StepOn, Steps as _, Transcript, Way};
use gpui_kit::{Context, Div, InteractiveElement as _, Window};

use super::WorkspacePane;
use crate::{BackToComposer, ChatPageDown, ChatPageUp};

pub(crate) const CHAT_KEY_CONTEXT: &str = "Chat";

impl WorkspacePane {
    pub(super) fn with_chat_keys(chat: Div, cx: &mut Context<Self>) -> Div {
        chat.key_context(CHAT_KEY_CONTEXT)
            .on_action(cx.listener(|pane, _: &ChatPageUp, _, cx| {
                if let Some(transcript) = pane.transcript() {
                    transcript.update(cx, |t, cx| t.page_up(cx));
                }
            }))
            .on_action(cx.listener(|pane, _: &ChatPageDown, _, cx| {
                if let Some(transcript) = pane.transcript() {
                    transcript.update(cx, |t, cx| t.page_down(cx));
                }
            }))
            .on_action(cx.listener(|pane, _: &StepBack, _, cx| {
                if let Some(transcript) = pane.transcript() {
                    transcript.update(cx, |transcript, cx| transcript.step(Way::Back, cx));
                }
            }))
            .on_action(cx.listener(|pane, _: &StepOn, _, cx| {
                if let Some(transcript) = pane.transcript() {
                    transcript.update(cx, |transcript, cx| transcript.step(Way::On, cx));
                }
            }))
            .on_action(cx.listener(|pane, _: &BackToComposer, window, cx| pane.back_to_composer(window, cx)))
    }

    /// Puts focus back in the composer, or closes Find's bar if it's open over the chat, which does that too.
    fn back_to_composer(&self, window: &mut Window, cx: &mut Context<Self>) {
        match self.transcript().filter(|transcript| transcript.read(cx).is_finding()) {
            Some(finding) => finding.update(cx, Transcript::close_find),
            None => self.focus_composer(window, cx),
        }
    }
}
