use client_core::{CameBack, FileToSend, FilesFor, NotTaken, ReadBack, Written};
use gpui_kit::Context;
use protocol::client::prompts::PromptsClient;
use protocol::client::reader::Body;
use protocol::model::{FollowId, Seq, ToldBy};
use protocol::prompt::Prompt;

use super::{Transcript, TranscriptEvent};
use crate::attachments::Loaded;
use crate::rows::RetryContext;

/// Has the agent pick up where its request failed, as a message does for its CLI.
const RETRY: &str = "Continue";

impl Transcript {
    /// Returns false if it's empty.
    pub fn send_prompt(&mut self, text: String, cx: &mut Context<Self>) -> bool {
        self.send_prompt_with(self.action_prompt(text), cx)
    }

    /// A person can choose a different model before clicking Retry or asking for a pull request.
    fn action_prompt(&self, text: String) -> Prompt<FileToSend> {
        Prompt::new(text).with_selection(self.chat.composer_selection())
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
        let Some(reader) = self.reader.active() else { return false };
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
        let sending = reader.start_sending(written);
        self.demand.sends += 1;
        self.catch_up(cx);
        self.list.go_to_latest();
        cx.notify();

        cx.spawn(async move |this, cx| {
            let result = sending.recv().await;
            let _ = this.update(cx, |t, cx| {
                t.demand.sends -= 1;
                if let Err(NotTaken { error, prompt }) = result {
                    t.catch_up(cx);
                    cx.emit(refused(error.couldnt("send that"), prompt));
                    cx.notify();
                }
                t.sync_reader(cx);
            });
        })
        .detach();
        true
    }

    /// Hands back a copy of a prompt the agent may not have, with its files, as [`TranscriptEvent::Resend`]. The copy
    /// is sent as a new prompt, so this one keeps what's known of its delivery.
    pub(crate) fn give_back(&mut self, prompt: Seq, cx: &mut Context<Self>) {
        if self.read_only {
            return;
        }
        let Some(Body::UserPrompt { prompt, .. }) = self.log.item_of(prompt).map(|item| &item.body) else { return };
        let (text, files) = (prompt.text.clone(), prompt.files.clone());
        let of = FilesFor::Chat(self.chat_id.clone());
        let then = move |_: &mut Self, read: ReadBack, cx: &mut Context<Self>| {
            let Some(CameBack { files, unread }) = read.came_back(&files) else {
                cx.emit(TranscriptEvent::Error("Couldn’t bring back that prompt’s files. Try again.".into()));
                return;
            };
            for file in unread {
                cx.emit(TranscriptEvent::Error(file.to_string()));
            }
            let files = files
                .into_iter()
                .filter_map(|file| {
                    let attachment = file.attachment;
                    FileToSend::checked(&attachment.name, attachment.media_type, file.data)
                        .inspect_err(|problem| cx.emit(TranscriptEvent::Error(problem.to_string())))
                        .ok()
                })
                .collect();
            cx.emit(TranscriptEvent::Resend(Prompt::carrying(text, files)));
        };
        client_ui::attached::read_back(self.hub.clone(), of, prompt.files.clone(), then, cx);
    }

    /// The agent already has the prompt it was working on, so sending that again would ask it twice. A refusal is an
    /// error, since nobody typed what was refused.
    pub(crate) fn retry(&mut self, card: Seq, which: RetryContext, cx: &mut Context<Self>) {
        if self.read_only || self.model.borrow().retry_at != Some(card) {
            return;
        }
        match which {
            RetryContext::Current => {
                let refused = |message, _| TranscriptEvent::Error(message);
                self.send(self.action_prompt(RETRY.to_string()), refused, cx);
            }
            RetryContext::Fresh => self.retry_fresh(card, cx),
        }
    }

    /// The hub records “Continue” together with the restart. If it doesn't respond, never send another prompt.
    fn retry_fresh(&mut self, card: Seq, cx: &mut Context<Self>) {
        let reply_seq = {
            let mut m = self.model.borrow_mut();
            if m.fresh_unavailable {
                return;
            }
            m.retrying_fresh = Some(card);
            // The chat's record can arrive after the log offers Retry.
            self.log.failed_reply(card).unwrap_or(m.at_work.reply_seq)
        };
        self.follow_retry(cx);
        self.list.go_to_latest();
        cx.notify();

        let round = self.hub.round();
        let asking = self.hub.send(|api: PromptsClient| api.retry_fresh(self.chat_id.clone(), reply_seq));
        cx.spawn(async move |this, cx| {
            let Err(e) = client_core::refusals::edited(asking.await) else { return };
            let _ = this.update(cx, |t, cx| {
                let mut m = t.model.borrow_mut();
                if m.retrying_fresh == Some(card) {
                    m.retrying_fresh = None;
                }
                if e.is_unsupported() && round == t.hub.round() {
                    m.fresh_unavailable = true;
                }
                drop(m);
                t.follow_retry(cx);
                cx.notify();
                cx.emit(TranscriptEvent::Error(client_core::refusals::couldnt(
                    "confirm the retry with rebuilt context",
                    &e,
                )));
            });
        })
        .detach();
    }

    /// What `Compact` asks. A refusal is a [`TranscriptEvent::Error`].
    pub fn compact(&mut self, cx: &mut Context<Self>) {
        if self.read_only {
            return;
        }
        let id = self.chat_id.clone();
        let asking = self.hub.send(|api: PromptsClient| api.compact(id, client_core::new_message_id(), None));
        cx.spawn(async move |this, cx| {
            let Err(e) = client_core::refusals::edited(asking.await) else { return };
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
        let id = self.chat_id.clone();
        let calling_off = self.hub.send(|api: protocol::client::chats::ChatsClient| api.cancel_follow(id, follow));
        let doing = match told_by {
            ToldBy::Task => "stop the wait",
            ToldBy::Prompt | ToldBy::Unknown => "stop following",
        };
        cx.spawn(async move |this, cx| {
            if let Err(e) = client_core::refusals::edited(calling_off.await) {
                let message = client_core::refusals::couldnt(doing, &e);
                let _ = this.update(cx, |_, cx| cx.emit(TranscriptEvent::Error(message)));
            }
        })
        .detach();
    }
}
