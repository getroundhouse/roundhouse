//! What's chosen and written before it's sent is kept only in this view. Nothing is sent while a newer revision is held
//! back, as `held` says.

use client_core::Hub;
use gpui_kit::component::input::{InputEvent, TextareaState};
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, ElementId, Entity, IntoElement as _, Subscription, WeakEntity, Window,
};
use protocol::client::proposals::{ProposalAnswer, ProposalReply};
use protocol::model::{ClientRequestId, OptionLetter, OptionPlace, ProposalPart, RevisionStanding};

use super::view::ProposalView;

#[derive(Clone, Debug, PartialEq)]
pub enum ProposalEvent {
    Error(String),
    GoTo(client_ui::Destination),
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum ProposalRequest {
    // Goes at client protocol 7 if all hubs on 7 accept ProposalReply. Some hubs on 6 lack that method.
    Answer(ProposalAnswer),
    Reply(ProposalReply),
}

impl ProposalRequest {
    fn id(&mut self) -> &mut ClientRequestId {
        match self {
            ProposalRequest::Answer(answer) => &mut answer.client_request_id,
            ProposalRequest::Reply(reply) => &mut reply.client_request_id,
        }
    }

    /// client-core takes in the answered proposal the reply carries, so its copy has it by the time `view` hears.
    fn send(self, hub: &Hub, view: WeakEntity<ProposalView>, cx: &mut App) {
        let doing = "send your reply";
        let sending = match self {
            ProposalRequest::Answer(answer) => hub.ask(answer),
            ProposalRequest::Reply(reply) => hub.ask(reply),
        };
        cx.spawn(async move |cx| {
            let outcome = sending.recv().await.map(drop).map_err(|e| client_core::refusals::couldnt(doing, &e));
            let _ = view.update(cx, |view, cx| view.sent(outcome, cx));
        })
        .detach();
    }
}

#[derive(Default)]
pub(super) struct Answering {
    pub(super) chosen: Vec<Option<OptionPlace>>,
    pub(super) note: Option<Note>,
    pub(super) written: Vec<Option<super::written::WriteIn>>,
    /// Kept while it's sent and after it failed, so the same sent again, which the hub may have kept after all, is
    /// kept once. A changed one is a new request, so the hub doesn't take it for the one it kept and leave the change
    /// unsaid.
    request: Option<ProposalRequest>,
    pub(super) sending: Sending,
}

impl Answering {
    /// A reply or a proposal update can confirm the answer. After it's taken back, sending the same
    /// choices is a new request. The hub still remembers the first one's ID.
    pub(super) fn confirmed(&mut self) {
        self.request = None;
    }

    /// What was asked of the revision before isn't asked again of this one.
    pub(super) fn carry_to(&mut self, chosen: Vec<Option<OptionPlace>>) {
        self.chosen = chosen;
        self.request = None;
        self.sending = Sending::Idle;
    }

    pub(super) fn going(&self) -> bool {
        matches!(self.sending, Sending::Going)
    }
}

/// Made the first time the bar is drawn, since an input needs the window.
pub(super) struct Note {
    pub(super) input: Entity<TextareaState>,
    pub(super) dictation: Entity<dictation_ui::Field>,
    _events: Vec<Subscription>,
}

#[derive(Default)]
pub(super) enum Sending {
    #[default]
    Idle,
    Going,
    Failed(String),
}

pub(super) struct Choosing<'a> {
    pub(super) this: WeakEntity<ProposalView>,
    pub(super) chosen: &'a [Option<OptionPlace>],
    pub(super) standing: RevisionStanding<'a>,
}

impl Choosing<'_> {
    /// Choose, or Chosen once it's chosen, while it waits for the person. Once they've chosen, only Chosen, on the one
    /// chosen, and once they've asked for another round, or the agent's withdrawn it, none.
    pub(super) fn button(&self, at: usize, place: OptionPlace, letter: OptionLetter) -> Option<AnyElement> {
        let id = ElementId::Name(format!("choose-{at}-{}", place.index()).into());
        match self.standing {
            RevisionStanding::Waiting => {}
            RevisionStanding::Replied(reply) => {
                let chosen =
                    matches!(reply.answers.get(at), Some(ProposalPart::Chosen {place: picked}) if *picked == place);
                return chosen.then(|| chosen_button(id).into_any_element());
            }
            RevisionStanding::Chose(choice) => {
                let chosen = choice.chosen.get(at) == Some(&place);
                return chosen.then(|| chosen_button(id).into_any_element());
            }
            RevisionStanding::AnotherRound(_) | RevisionStanding::Responded | RevisionStanding::Withdrawn(_) => {
                return None;
            }
        }
        if self.chosen.get(at).copied().flatten() == Some(place) {
            let this = self.this.clone();
            let button = chosen_button(id).on_click(move |_, _, cx| {
                let _ = this.update(cx, |view, cx| view.choose(at, None, cx));
            });
            return Some(button.into_any_element());
        }
        let this = self.this.clone();
        let words = format!("Choose {letter}");
        let button =
            look::button(id, look::ButtonKind::Edged, look::ControlSize::Small, words).on_click(move |_, _, cx| {
                let _ = this.update(cx, |view, cx| view.choose(at, Some(place), cx));
            });
        Some(button.into_any_element())
    }
}

pub(super) fn chosen_button(id: ElementId) -> look::Button {
    look::button(id, look::ButtonKind::Edged, look::ControlSize::Small, "Chosen")
        .icon(gpui_kit::assets::IconName::Check)
        .on(true)
}

impl ProposalView {
    pub(super) fn choose(&mut self, at: usize, place: Option<OptionPlace>, cx: &mut Context<Self>) {
        if !self.takes_a_note() {
            return;
        }
        if let Some(Some(field)) = self.answering.written.get_mut(at) {
            field.selected = false;
        }
        let questions = self.proposal.current.proposed.questions.len();
        let chosen = &mut self.answering.chosen;
        chosen.resize(questions, None);
        if let Some(slot) = chosen.get_mut(at) {
            *slot = place;
        }
        cx.notify();
    }

    /// Whether anything is chosen or written and not yet sent, which showing another proposal would lose.
    pub fn has_unsent(&self, cx: &App) -> bool {
        let noted = self.answering.note.as_ref().is_some_and(|note| {
            !note.input.read(cx).text().to_string().trim().is_empty() || note.dictation.read(cx).has_live_words()
        });
        self.waits()
            && (noted
                || self.answering.chosen.iter().any(Option::is_some)
                || self.answering.written.iter().flatten().any(|field| !field.text(cx).is_empty()))
    }

    pub(super) fn waits(&self) -> bool {
        self.proposal.standing() == RevisionStanding::Waiting
    }

    /// Whether a note can be written, which is while the revision shown isn't responded to and nothing is being sent.
    pub(super) fn takes_a_note(&self) -> bool {
        self.waits() && !self.answering.going()
    }

    /// Whether it's open to an answer: while a note can be written, and only while the revision shown is the newest,
    /// since the hub refuses a response to one the agent has replaced.
    pub(super) fn open(&self) -> bool {
        self.takes_a_note() && self.newest.is_none()
    }

    pub(super) fn answers(&self, cx: &App) -> Vec<ProposalPart> {
        (0..self.proposal.current.proposed.questions.len())
            .map(|at| {
                if let Some(place) = self.answering.chosen.get(at).copied().flatten() {
                    return ProposalPart::Chosen { place };
                }
                if let Some(field) =
                    self.answering.written.get(at).and_then(Option::as_ref).filter(|field| field.selected)
                {
                    let text = field.text(cx);
                    if !text.is_empty() {
                        return ProposalPart::Written { text };
                    }
                }
                ProposalPart::Undecided
            })
            .collect()
    }

    pub(super) fn ready(&self, count: usize, cx: &App) -> bool {
        self.open() && (count > 0 || !self.noted(cx).is_empty())
    }

    pub(super) fn noted(&self, cx: &App) -> String {
        let note = self.answering.note.as_ref().map(|note| note.input.read(cx).text().to_string());
        note.unwrap_or_default().trim().to_string()
    }

    pub(super) fn send(&mut self, cx: &mut Context<Self>) {
        if self.once_dictated(cx) {
            return;
        }
        let answers = self.answers(cx);
        let count = answers.iter().filter(|part| part.answered()).count();
        if !self.ready(count, cx) {
            return;
        }
        let id = self.proposal.id.clone();
        let revision = self.proposal.current.number;
        let note = self.noted(cx);
        let client_request_id = client_core::new_request_id();
        // Goes at client protocol 7 with ProposalRequest::Answer. Only complete choices fit the older method.
        let picks = answers
            .iter()
            .map(|answer| match answer {
                ProposalPart::Chosen { place } => Some(*place),
                ProposalPart::Undecided | ProposalPart::Written { .. } | ProposalPart::Unknown => None,
            })
            .collect::<Option<Vec<_>>>();
        let request = match picks {
            Some(chosen) => ProposalRequest::Answer(ProposalAnswer { id, revision, chosen, note, client_request_id }),
            None => ProposalRequest::Reply(ProposalReply { id, revision, answers, note, client_request_id }),
        };
        self.request(request, cx);
    }

    fn request(&mut self, mut request: ProposalRequest, cx: &mut Context<Self>) {
        if let Some(sent) = &mut self.answering.request {
            let mut again = request.clone();
            *again.id() = sent.id().clone();
            if again == *sent {
                request = again;
            }
        }
        self.answering.request = Some(request.clone());
        self.answering.sending = Sending::Going;
        self.note_sent(cx);
        self.follow_dictation(cx);
        request.send(&self.hub, cx.weak_entity(), cx);
        cx.notify();
    }

    fn sent(&mut self, outcome: Result<(), String>, cx: &mut Context<Self>) {
        self.answering.sending = match outcome {
            Ok(()) => Sending::Idle,
            Err(why) => Sending::Failed(why),
        };
        if matches!(self.answering.sending, Sending::Idle) {
            self.answering.confirmed();
            self.sent_before_a_revision(cx);
        }
        self.follow_dictation(cx);
        cx.notify();
    }

    pub(super) fn note(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Entity<TextareaState>, Entity<dictation_ui::Field>) {
        if let Some(note) = &self.answering.note {
            return (note.input.clone(), note.dictation.clone());
        }
        let input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, 6)
                .submit_on_enter(true)
                .placeholder("Add a note about the proposal")
        });
        let typed = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, _, cx| match event {
            InputEvent::PressEnter { shift: false, .. } => this.send(cx),
            InputEvent::Change => cx.notify(),
            InputEvent::PressEnter { .. } | InputEvent::Focus | InputEvent::Blur => {}
        });
        let (dictation, [events, changed]) = self.attach_dictation(&input, window, cx);
        let events = vec![typed, events, changed];
        self.answering.note = Some(Note { input: input.clone(), dictation: dictation.clone(), _events: events });
        (input, dictation)
    }
}
