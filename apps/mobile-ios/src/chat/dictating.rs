use client_core::hints::{Around, Field as HintsField, Workspace};
use client_core::this_device::Choice;
use dictation_ui::{Event, Field, Pending, inputs};
use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, v_flex};
use gpui_kit::{AnyElement, App, Context, IntoElement as _, ParentElement as _, Styled as _, Task, Window, div};
use look::{ButtonKind, ControlSize, Space, Type, Typeset as _};
use protocol::model::Observed;

use super::view::ChatView;
use crate::chrome::TAPPED;
use crate::{dictating, settings};

pub const MICROPHONE: &str = "dictate";
pub const TURN_ON: &str = "dictation-turn-on";
pub const HIDE: &str = "dictation-hide";
pub const OPEN_SETTINGS: &str = "open-settings";

fn offer() -> String {
    let size = client_ui::dictation_status::model_size();
    format!(
        "Tap the microphone and say what you want to write. Dictation needs a model of {size}, downloaded once, which \
         hears you on this iPhone, so nothing you say leaves it."
    )
}

/// The download stops once iOS suspends the app.
const KEEP_OPEN: &str =
    "Keep Roundhouse open until it's done. If you leave it, the download goes on from here when you're back.";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Microphone {
    Dictates,
    Offers,
    NotReady,
}

#[derive(Default)]
pub(super) struct Dictation {
    then_send: Pending<()>,
    sheet: bool,
    replacement: Option<Replacement>,
    said: Option<String>,
}

struct Replacement {
    devices: Option<Result<sound::Microphones, sound::MicrophoneError>>,
    _reading: Task<()>,
}

impl ChatView {
    pub(super) fn composer_about(&self, typed: &str, cx: &App) -> dictation_ui::About {
        let records = self.feed.snapshot();
        let id = &self.workspace.id;
        let shown = records.in_workspace(id);
        let pull_request = match records.workspace_pull_request(id) {
            Observed::Current { value: Some(found) } | Observed::AsOf { value: Some(found), .. } => {
                Some(&found.own.pull_request)
            }
            Observed::Current { value: None }
            | Observed::AsOf { value: None, .. }
            | Observed::NotKnown
            | Observed::Unknown => None,
        };
        let workspace = shown.as_ref().map(|shown| Workspace { shown, pull_request, changed: Vec::new() });
        let chat = self.shown.as_ref().map(|shown| shown.transcript.read(cx).log());
        let around = Around { workspace, chat };
        let attached = self.kept.files.names();
        let picked = HintsField::Composer { typed, attached: &attached, open_file: None, around }.picked();
        dictation_ui::About::new(self.dictated_within(), picked)
    }

    fn dictated_within(&self) -> dictation_ui::Within {
        let chat = self.session().map(ToString::to_string);
        dictation_ui::Within { workspace: Some(self.workspace.id.to_string()), chat, said_out_loud: false }
    }

    pub(super) fn dictated(&mut self, event: &Event, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            Event::Started => {
                if let Some(said) = self.dictation.said.take()
                    && self.error.as_deref() == Some(said.as_str())
                {
                    self.error = None;
                }
            }
            Event::Error(message) => {
                self.dictation.said = Some(message.clone());
                self.say(message, cx);
            }
            Event::Ended { submit } => {
                if self.dictation.then_send.ended(*submit).is_some() {
                    self.send(window, cx);
                }
            }
        }
        cx.notify();
    }

    /// Whether Send waits for the last words dictated, which it sends once they're in.
    pub(super) fn send_once_dictated(&mut self, cx: &mut Context<Self>) -> bool {
        let ready = self.can_send(cx);
        let field = self.composer.dictation.clone();
        self.dictation.then_send.wait(&field, ready, (), cx)
    }

    pub(super) fn sent_from_composer(&self, text: String, cx: &mut Context<Self>) {
        let within = self.dictated_within();
        self.composer.dictation.update(cx, |field, cx| field.sent(within, text, cx));
    }

    pub(super) fn heard_unsent(&self, cx: &App) -> bool {
        self.composer.dictation.read(cx).has_live_words()
    }

    pub(super) fn dictation_follows_the_composer(&mut self, cx: &mut Context<Self>) {
        let question = self.shown.as_ref().is_some_and(|shown| shown.transcript.read(cx).question().is_some());
        let shows = self.shown.is_some() && !question && !self.read.behind_drawer && !self.over.in_front();
        self.composer.dictation.update(cx, |field, cx| field.set_enabled(shows, cx));
    }

    pub(super) fn end_dictation(&mut self, cx: &mut Context<Self>) {
        self.composer.dictation.update(cx, Field::end);
    }

    fn microphone_does(&self, cx: &App) -> Option<Microphone> {
        if self.shown.is_none() || !dictating::runs_here(cx) {
            return None;
        }
        match settings::get(cx).dictation {
            Choice::Off => None,
            Choice::AskFirst => Some(Microphone::Offers),
            Choice::On if client_ui::dictation_model::dictating(cx).model.is_ready() => Some(Microphone::Dictates),
            Choice::On => Some(Microphone::NotReady),
        }
    }

    pub(super) fn microphone(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let does = self.microphone_does(cx)?;
        let colors = look::colors(cx);
        let color = if does == Microphone::NotReady { colors.text_faint } else { colors.text_muted };
        let icon = Icon::new(IconName::Mic).text_color(color);
        let button = look::icon_button(MICROPHONE, ButtonKind::Borderless, TAPPED, icon).accessibility_label("Dictate");
        let button = match does {
            Microphone::Dictates => {
                let field = self.composer.dictation.downgrade();
                button.on_click(move |_, window, cx| {
                    let _ = field.update(cx, |field, cx| field.toggle(window, cx));
                })
            }
            Microphone::Offers | Microphone::NotReady => button.on_click(cx.listener(|chat, _, _, cx| {
                chat.dictation.sheet = true;
                cx.notify();
            })),
        };
        Some(settings::INPUTS.on_button(button, window))
    }

    pub(super) fn dictation_controls(&self, window: &Window, cx: &App) -> Option<AnyElement> {
        Field::controls(&self.composer.dictation, TAPPED, window, cx).map(gpui_kit::IntoElement::into_any_element)
    }

    pub(super) fn dictation_in_the_field(&self, window: &Window, cx: &App) -> (Option<AnyElement>, AnyElement) {
        let field = self.composer.dictation.read(cx);
        let inset = gpui_kit::component::Size::default().input_px();
        let live = field.live_line(window, cx).map(|line| line.px(inset).pb(Space::Small).into_any_element());
        (live, field.edge().into_any_element())
    }

    pub(super) fn is_dictating(&self, cx: &App) -> bool {
        self.composer.dictation.read(cx).is_dictating()
    }

    pub(crate) fn has_dictation_sheet(&self, cx: &App) -> bool {
        self.dictation.sheet || self.composer.dictation.read(cx).missing_microphone().is_some()
    }

    pub(super) fn dictation_sheet(&mut self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if let Some(name) = self.composer.dictation.read(cx).missing_microphone().map(str::to_owned) {
            return Some(self.replacement(&name, window, cx));
        }
        self.dictation.replacement = None;
        if !self.dictation.sheet {
            return None;
        }
        let does = self.microphone_does(cx);
        if !matches!(does, Some(Microphone::Offers | Microphone::NotReady)) {
            self.dictation.sheet = false;
            return None;
        }
        let colors = look::colors(cx);
        let holds = v_flex().p(Space::Medium).gap(Space::Medium);
        let holds = if does == Some(Microphone::Offers) {
            let turn_on = look::button(TURN_ON, ButtonKind::Main, ControlSize::Large, "Turn on")
                .full_width()
                .on_click(cx.listener(|chat, _, _, cx| chat.choose(Choice::On, cx)));
            let hide = look::button(HIDE, ButtonKind::Outlined, ControlSize::Large, "Hide the microphone")
                .full_width()
                .on_click(cx.listener(|chat, _, _, cx| chat.choose(Choice::Off, cx)));
            holds.child(div().text_color(colors.text_muted).child(offer())).child(turn_on).child(hide)
        } else {
            let downloading = matches!(
                client_ui::dictation_model::dictating(cx).model.readiness(),
                dictation::Readiness::Downloading
            );
            let keep_open =
                downloading.then(|| div().typeset(Type::Detail, window).text_color(colors.text_faint).child(KEEP_OPEN));
            holds.children(dictating::status_box(cx).map(|status| status.in_popup(window, cx))).children(keep_open)
        };
        let sheet = look::sheet()
            .id("dictation-sheet")
            .title("Dictation")
            .clear(crate::safe_area::insets(window, cx).effective().bottom)
            .on_close(cx.listener(|chat, _, _, cx| {
                chat.dictation.sheet = false;
                cx.notify();
            }))
            .child(holds);
        Some(sheet.into_any_element())
    }

    fn replacement(&mut self, name: &str, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let replacement = self.dictation.replacement.get_or_insert_with(|| {
            let list = inputs::list(cx);
            let reading = cx.spawn(async move |this, cx| {
                let devices = list.await;
                let _ = this.update(cx, |chat, cx| {
                    if let Some(open) = &mut chat.dictation.replacement {
                        open.devices = Some(devices);
                        cx.notify();
                    }
                });
            });
            Replacement { devices: None, _reading: reading }
        });
        let mut sheet = look::action_sheet(format!("{name} disconnected"))
            .choice(
                "replace-default",
                inputs::DEFAULT,
                cx.listener(|chat, _, _, cx| {
                    settings::select_microphone(None, cx);
                    chat.close_replacement(cx);
                }),
            )
            .on_cancel(cx.listener(|chat, _, _, cx| chat.close_replacement(cx)))
            .clear(crate::safe_area::insets(window, cx).effective().bottom);
        sheet = match &replacement.devices {
            None => sheet.says(inputs::LOADING),
            Some(Err(_)) => sheet.says(inputs::UNAVAILABLE),
            Some(Ok(devices)) => {
                let mut sheet = sheet.says("Reconnect or choose another microphone.");
                for (index, mic) in devices.inputs.iter().enumerate() {
                    let mic = mic.clone();
                    sheet = sheet.choice(
                        ("replace-input", index),
                        mic.name.clone(),
                        cx.listener(move |chat, _, _, cx| {
                            settings::select_microphone(Some(mic.clone()), cx);
                            chat.close_replacement(cx);
                        }),
                    );
                }
                sheet
            }
        };
        sheet.into_any_element()
    }

    fn close_replacement(&mut self, cx: &mut Context<Self>) {
        self.dictation.replacement = None;
        self.composer.dictation.update(cx, Field::close_microphones);
        cx.notify();
    }

    fn choose(&mut self, choice: Choice, cx: &mut Context<Self>) {
        self.dictation.sheet = false;
        dictating::choose(choice, cx);
        cx.notify();
    }

    pub(super) fn answer_to(error: &str) -> Option<look::Button> {
        (error == dictation_ui::allow_the_microphone(look::Reach::Handheld)).then(|| {
            look::button(OPEN_SETTINGS, ButtonKind::Borderless, ControlSize::Small, "Open Settings")
                .on_click(|_, _, cx| cx.open_url("app-settings:"))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::ChatView;

    #[test]
    fn open_settings_answers_only_the_microphone_not_being_allowed() {
        assert!(ChatView::answer_to(dictation_ui::allow_the_microphone(look::Reach::Handheld)).is_some());
        assert!(ChatView::answer_to(dictation_ui::NOTHING_HEARD).is_none());
    }
}
