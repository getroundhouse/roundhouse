use gpui_kit::{App, Context, Window};
use protocol::client::chat_controls::ChatStatus;
use protocol::model::ChatId;
use protocol::prompt::Prompt;

use super::WorkspacePane;

/// A chat being talked to, from the start of dictation until what was said has settled.
pub(super) struct Talking {
    pub(super) chat: ChatId,
    /// What the composer held as talking began, which isn't part of what they say, and is put back once it's sent.
    pub(super) before: String,
    /// What was typed since, which waits to go in until what's said has, so it isn't said too.
    pub(super) typed: String,
    release: Release,
}

/// The view can go straight from working to stopped between two frames. Someone who starts talking after
/// that Stop can send normally.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Release {
    Send,
    Resume,
    Keep,
}

impl Release {
    fn start(status: &ChatStatus) -> Self {
        match status {
            ChatStatus::Stopped => Self::Resume,
            ChatStatus::Stopping(_) => Self::Keep,
            _ => Self::Send,
        }
    }

    fn seeing(self, status: &ChatStatus) -> Self {
        match (self, status) {
            (Self::Keep, _) | (Self::Send, ChatStatus::Stopped) => Self::Keep,
            _ => Self::start(status),
        }
    }
}

impl Talking {
    pub(super) fn keeps_draft(&self) -> bool {
        self.release == Release::Keep
    }
}

impl WorkspacePane {
    /// What the composer held as dictation began isn't part of what they say.
    pub(super) fn start_talking(&mut self, cx: &mut Context<Self>) {
        if self.dictation_chat != self.active || !self.conversation_is_here(cx) {
            return;
        }
        let Some(chat) = self.active.clone() else { return };
        self.conversations.update(cx, |conversations, _| conversations.talk(&chat));
        let release = self.controls().map_or(Release::Send, |s| Release::start(&s.activity.status));
        self.talking = Some(Talking { chat, before: self.composer.text(cx), typed: String::new(), release });
    }

    pub(super) fn keep_speech_on_stop(&mut self, chat: &ChatId) {
        if self.talking.is_none() || self.active.as_ref() != Some(chat) {
            return;
        }
        let Some(selected) = self.reads.open.as_ref() else { return };
        if let Some(talking) = self.talking.as_mut().filter(|t| &t.chat == chat) {
            talking.release = talking.release.seeing(&selected.controls.activity.status);
        }
    }

    /// Puts back what the composer held before, and then what was typed meanwhile. Returns whether it was said in
    /// conversation mode, rather than dictated.
    pub(super) fn send_said(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        // Another chat shows now, whose composer holds its own words: nothing of them was said.
        if self.talking.as_ref().is_some_and(|talking| self.active.as_ref() != Some(&talking.chat)) {
            self.let_go_unsaid(cx);
            return false;
        }
        let Some(Talking { chat, before, typed, release }) = self.talking.take() else { return false };
        let now = self.composer.text(cx);
        let said = said_since(&before, &now).trim().to_string();
        let transcript = self.transcript().filter(|_| release != Release::Keep && !said.is_empty());
        let sent = transcript.zip(self.controls()).is_some_and(|(t, chat)| {
            let prompt = Prompt::new(said.clone()).said_out_loud().with_selection(chat.composer_selection());
            t.update(cx, |t, cx| t.send_prompt_with(prompt, cx))
        });
        // After it's sent, so an end asked for meanwhile comes after it.
        self.conversations.update(cx, |conversations, _| conversations.let_go(&chat, sent));
        if sent {
            self.sent_from_composer(said, true, cx);
            self.composer.restore(before, 0, window, cx);
        }
        self.keep_typed(true, cx);
        if !typed.is_empty() {
            self.composer.input.update(cx, |composer, cx| composer.insert(typed, window, cx));
        }
        true
    }

    /// Lets go of the chat being talked to with nothing sent, so an end asked for meanwhile goes to the hub and the
    /// voice reads again.
    pub(super) fn let_go_unsaid(&mut self, cx: &mut App) {
        let Some(Talking { chat, .. }) = self.talking.take() else { return };
        self.conversations.update(cx, |conversations, _| conversations.let_go(&chat, false));
    }
}

/// Wherever the composer's cursor put it.
pub(super) fn said_since<'a>(before: &str, now: &'a str) -> &'a str {
    let same =
        |a: &mut dyn Iterator<Item = (char, char)>| a.take_while(|(x, y)| x == y).map(|(c, _)| c.len_utf8()).sum();
    let start: usize = same(&mut before.chars().zip(now.chars()));
    let room = before.len().min(now.len()) - start;
    let end: usize = same(&mut before.chars().rev().zip(now.chars().rev())).min(room);
    &now[start..now.len() - end]
}

#[cfg(test)]
mod tests {
    use super::{ChatStatus, Release, said_since};

    #[test]
    fn a_stop_seen_only_when_finished_keeps_speech_already_under_way() {
        let while_working = Release::Send.seeing(&ChatStatus::Stopped);
        assert!(while_working.seeing(&ChatStatus::Idle) == Release::Keep);
        let after_stop = Release::start(&ChatStatus::Stopped).seeing(&ChatStatus::Stopped);
        assert!(after_stop == Release::Resume);
        assert!(after_stop.seeing(&ChatStatus::Working).seeing(&ChatStatus::Stopped) == Release::Keep);
    }

    #[test]
    fn what_was_said_is_only_what_went_in() {
        assert_eq!(said_since("", "what's the status"), "what's the status");
        assert_eq!(said_since("draft", "draft what's the status"), " what's the status");
        assert_eq!(said_since("a draft", "a what's the status draft"), "what's the status ");
        assert_eq!(said_since("aa", "aaa"), "a");
        assert_eq!(said_since("café", "café olé"), " olé");
        assert_eq!(said_since("draft", "draft"), "");
    }
}
