use client_core::{FileToSend, NotTaken, Written};
use gpui_kit::Context;
use protocol::client::agent::{SessionCancel, SessionCompact};
use protocol::client::waits::SessionCallOffWait;
use protocol::model::{FollowId, ToldBy};
use protocol::prompt::Prompt;

use super::{Transcript, TranscriptEvent};
use crate::attachments::Loaded;

/// Has the agent pick up where its request failed, as a message does for its CLI.
const RETRY: &str = "Continue";

impl Transcript {
    /// Returns false if it's empty.
    pub fn send_prompt(&mut self, text: String, cx: &mut Context<Self>) -> bool {
        self.send_prompt_with(Prompt::new(text), cx)
    }

    /// If it isn't taken, it stops showing and is handed back with [`TranscriptEvent::NotSent`]. Returns false if
    /// there's nothing to send.
    pub fn send_prompt_with(&mut self, prompt: Prompt<FileToSend>, cx: &mut Context<Self>) -> bool {
        self.send(prompt, |message, prompt| TranscriptEvent::NotSent { message, prompt }, cx)
    }

    fn send(
        &mut self,
        prompt: Prompt<FileToSend>,
        refused: fn(String, Prompt<FileToSend>) -> TranscriptEvent,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.read_only || !prompt.says_or_carries() {
            return false;
        }
        let written = Written::new(prompt);
        {
            let mut m = self.model.borrow_mut();
            let pictures =
                written.prompt.files.iter().filter_map(|file| Some((file, file.attachment.media_type.bitmap()?)));
            for (file, bitmap) in pictures {
                let picture = Loaded::read(bitmap, file.data.clone());
                if !picture.fits_one_picture() {
                    Self::shrink_to_draw(file.attachment.id.clone(), picture.clone(), cx);
                }
                m.pictures.insert(file.attachment.id.clone(), picture);
            }
        }
        let sending = self.session.start_sending(written);
        self.catch_up(cx);
        self.list.go_to_latest();
        cx.notify();

        cx.spawn(async move |this, cx| {
            let Err(NotTaken { error, prompt }) = sending.recv().await else { return };
            let _ = this.update(cx, |t, cx| {
                t.catch_up(cx);
                cx.emit(refused(client_core::refusals::couldnt("send that", &error), prompt));
                cx.notify();
            });
        })
        .detach();
        true
    }

    /// The agent already has the prompt it was working on, so sending that again would ask it twice. A refusal is an
    /// error, since nobody typed what was refused.
    pub(crate) fn retry(&mut self, cx: &mut Context<Self>) {
        if self.model.borrow().retry_at.is_none() {
            return;
        }
        let refused = |message, _| TranscriptEvent::Error(message);
        self.send(Prompt::new(RETRY.to_string()), refused, cx);
    }

    /// What `Compact` asks. A refusal is a [`TranscriptEvent::Error`].
    pub fn compact(&mut self, cx: &mut Context<Self>) {
        if self.read_only {
            return;
        }
        let id = self.session_id.clone();
        let asking =
            self.hub.ask(SessionCompact { id, client_msg_id: Some(client_core::new_message_id()), keeping: None });
        cx.spawn(async move |this, cx| {
            let Err(e) = asking.recv().await else { return };
            let message = client_core::refusals::couldnt("compact", &e);
            let _ = this.update(cx, |_, cx| cx.emit(TranscriptEvent::Error(message)));
        })
        .detach();
    }

    /// As the person's Stop on its line does, which the hub tells the agent of.
    /// A refusal says it couldn't stop the wait, for one told by its task, as that line calls it.
    pub fn stop_following(&mut self, follow: FollowId, told_by: ToldBy, cx: &mut Context<Self>) {
        if self.read_only {
            return;
        }
        let id = self.session_id.clone();
        let calling_off = self.hub.ask(SessionCallOffWait { id, wait: follow });
        let doing = match told_by {
            ToldBy::Task => "stop the wait",
            ToldBy::Queue | ToldBy::Unknown => "stop following",
        };
        cx.spawn(async move |this, cx| {
            if let Err(e) = calling_off.recv().await {
                let message = client_core::refusals::couldnt(doing, &e);
                let _ = this.update(cx, |_, cx| cx.emit(TranscriptEvent::Error(message)));
            }
        })
        .detach();
    }

    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        if self.read_only {
            return;
        }
        let id = self.session_id.clone();
        let stopping = self.hub.ask(SessionCancel { id });
        cx.spawn(async move |this, cx| {
            if let Err(e) = stopping.recv().await {
                let _ = this.update(cx, |_, cx| {
                    cx.emit(TranscriptEvent::Error(client_core::refusals::couldnt("stop the agent", &e)));
                });
            }
        })
        .detach();
    }
}
