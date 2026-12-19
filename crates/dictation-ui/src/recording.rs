//! Dropping a recording cancels both it and the task that hears it, so a field can never receive a previous
//! recording's late updates.

use dictation::{DictationError, Update};
use gpui_kit::{Context, Task, Window};

use crate::dictating::{self, Dictating, Heard, NOTHING_HEARD, Refused};
use crate::fine_line::FineLine;
use crate::source::Recorded;
use crate::text::Before;
use crate::{Event, Field, keyboard, source};

pub(crate) struct Underway {
    pub(crate) started: Started,
    pub(crate) dictating: Dictating,
    before: Before,
    pub(crate) submit: bool,
    /// Each disconnects as this is dropped, which is however the recording ends.
    over: Vec<flume::Sender<()>>,
    _hearing: Task<()>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Started {
    Key,
    Button,
}

impl Field {
    pub(crate) fn start(&mut self, started: Started, window: &mut Window, cx: &mut Context<Self>) {
        if self.underway.is_some() || !self.can_dictate(cx) {
            return;
        }
        self.space_down = None;
        source::claim(cx);
        match dictating::may_start(self.place, look::Reach::of(window), cx) {
            Ok(()) => {}
            Err(Refused::Asking) => return,
            Err(Refused::Denied(what_to_do)) => return cx.emit(Event::Error(what_to_do)),
        }
        let about = self.current_about(cx);
        if let Some(recorded) = source::record(about, cx) {
            self.start_with(recorded, started, window, cx);
        }
    }

    pub(crate) fn start_with(
        &mut self,
        recorded: Recorded,
        started: Started,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.underway.is_some() || !self.can_dictate(cx) {
            return;
        }
        self.close_microphones(cx);
        let (dictating, updates) = Dictating::begin(recorded, self.place, cx);
        let before = Before::of(self.input.read(cx));
        cx.emit(Event::Started);
        let hearing = cx.spawn_in(window, async move |this, cx| {
            while let Ok(update) = updates.recv_async().await {
                if this.update_in(cx, |field, window, cx| field.heard(update, &updates, window, cx)).is_err() {
                    return;
                }
            }
            let _ = this.update(cx, |field, cx| {
                let underway = field.underway.take();
                // Asked only now, so the system's question doesn't stop the first recording held to dictate, as
                // another app coming in front would.
                if underway.as_ref().is_some_and(|u| u.started == Started::Key) {
                    keyboard::ask_to_see_the_keyboard(cx);
                }
                let submit = underway.is_some_and(|u| u.submit);
                field.line.update(cx, FineLine::hide);
                cx.emit(Event::Ended { submit });
                cx.notify();
            });
        });
        // The line shows once the microphone hears, so a slow opening, such as iOS fading out music, doesn't look like
        // listening.
        if !dictating.recording.opens_a_microphone() {
            self.line.update(cx, |line, cx| line.listen(dictating.recording.levels(), cx));
        }
        self.underway =
            Some(Underway { started, dictating, before, submit: false, over: Vec::new(), _hearing: hearing });
        cx.notify();
    }

    pub(crate) fn stop(&mut self, cx: &mut Context<Self>) {
        if self.underway.as_mut().is_some_and(|underway| underway.dictating.stop()) {
            self.line.update(cx, FineLine::settle);
            cx.notify();
        }
    }

    /// Stops it as letting go does, so what was said goes in. What this gives disconnects once the recording is over,
    /// and it's `None` with nothing being dictated.
    pub(crate) fn finish(&mut self, cx: &mut Context<Self>) -> Option<flume::Receiver<()>> {
        let (over, ended) = flume::bounded(0);
        self.underway.as_mut()?.over.push(over);
        self.stop(cx);
        Some(ended)
    }

    pub fn toggle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.underway.is_some() {
            self.stop(cx);
        } else {
            self.start(Started::Button, window, cx);
        }
    }

    pub fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.space_down = None;
        let Some(mut underway) = self.underway.take() else { return };
        underway.dictating.cancelled();
        self.line.update(cx, FineLine::hide);
        self.put_back(&underway.before, window, cx);
        cx.emit(Event::Ended { submit: false });
        cx.notify();
    }

    fn heard(&mut self, update: Update, more: &flume::Receiver<Update>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(underway) = self.underway.as_mut() else { return };
        match underway.dictating.heard(update, more) {
            None => {}
            Some(Heard::Opened(kept)) => {
                let levels = underway.dictating.recording.levels();
                self.line.update(cx, |line, cx| line.listen(levels, cx));
                if let Some(kept) = kept {
                    source::keep(*kept, cx);
                }
            }
            Some(Heard::Final(text)) => self.put_in(&text, window, cx),
            Some(Heard::Nothing) => cx.emit(Event::Error(NOTHING_HEARD.to_string())),
            Some(Heard::Failed(error)) => {
                underway.submit = false;
                if underway.started == Started::Button
                    && let DictationError::Microphone(sound::MicrophoneError::Disconnected(name)) = error
                {
                    self.missing = Some(name);
                } else {
                    cx.emit(Event::Error(dictating::failure(&error, look::Reach::of(window))));
                }
            }
        }
        cx.notify();
    }
}
