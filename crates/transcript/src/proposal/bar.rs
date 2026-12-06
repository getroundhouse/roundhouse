use gpui_kit::component::input::Textarea;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, Context, InteractiveElement as _, IntoElement as _, ParentElement as _, Styled as _,
    TestSupportExt as _, Window, div, px,
};
use look::{IconSizing as _, Shaped as _, Typeset as _};
use protocol::model::{
    Choice, OptionPlace, Proposal, ProposalQuestion, ProposalRevision, RevisionNumber, RevisionStanding, Round,
};

use super::answering::Sending;
use super::view::{COLUMN, ProposalView};

impl ProposalView {
    /// The bar at the page's foot, or none once the agent's withdrawn it, since nothing more can be said to it, and the
    /// banner says why.
    pub(super) fn foot(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (inside, dictation) = match self.proposal.standing() {
            RevisionStanding::Waiting => {
                let (input, dictation) = self.note(window, cx);
                let live = dictation.read(cx).live_line(cx).map(|line| {
                    div()
                        .w_full()
                        .pt(look::Space::XSmall)
                        .child(line.px(gpui_kit::component::Size::default().input_px()))
                });
                let field = div()
                    .id("proposal-note")
                    .w_full()
                    .child(Textarea::new(&input).appearance(false))
                    .children(live)
                    .test_support();
                let row = match dictation_ui::Field::controls(&dictation, look::ControlSize::Regular, cx) {
                    Some(controls) => controls.into_any_element(),
                    None => self.chosen_row(cx),
                };
                let inside = v_flex().w_full().gap(look::Space::Small).child(field).child(row).into_any_element();
                (inside, Some(dictation))
            }
            RevisionStanding::Chose(choice) => (self.chose_bar(choice, cx), None),
            RevisionStanding::AnotherRound(round) => (round_bar(round, cx), None),
            RevisionStanding::Responded => {
                let inside =
                    div().child("Responded, in a way this version of Roundhouse can't show").into_any_element();
                (inside, None)
            }
            RevisionStanding::Withdrawn(_) => return None,
        };
        let colors = look::colors(cx);
        let bar = div()
            .id("proposal-answer")
            .relative()
            .w_full()
            .max_w(px(COLUMN))
            .p(look::Space::Medium)
            .corners(look::Corner::Card)
            .border(look::EDGE)
            .border_color(colors.edge)
            .bg(colors.raised)
            .typeset(look::Type::Body)
            .child(inside)
            .children(dictation.as_ref().map(|field| field.read(cx).edge()))
            .test_support();
        let bar = match &dictation {
            Some(field) => dictation_ui::Field::keys(bar, field).into_any_element(),
            None => bar.into_any_element(),
        };
        div()
            .flex_none()
            .w_full()
            .px(look::Space::Large)
            .pb(look::Space::Large)
            .flex()
            .justify_center()
            .child(bar)
            .into_any_element()
            .into()
    }

    fn chosen_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let another =
            look::button("another-round", look::ButtonKind::Edged, look::ControlSize::Regular, "Another round")
                .icon(gpui_kit::assets::IconName::RotateCw)
                .tooltip("Ask for another revision without choosing. Say in the note what to change")
                .off(self.round_ready(cx).is_none())
                .on_click(cx.listener(|this, _, _, cx| this.another_round(cx)));
        let send = Self::send_button(self.ready().is_none(), cx);
        let colors = look::colors(cx);
        let proposed = &self.proposal.current.proposed;
        let several = proposed.questions.len() > 1;
        let picks = proposed.questions.iter().enumerate().map(|(at, question)| {
            let chosen = self.answering.chosen.get(at).copied().flatten();
            let said = picked(question, chosen, several);
            div()
                .min_w_0()
                .truncate()
                .text_color(if chosen.is_some() { colors.text } else { colors.text_faint })
                .child(said)
        });
        let failed = match &self.answering.sending {
            Sending::Failed(why) => Some(why.clone()),
            Sending::Idle | Sending::Going => None,
        };
        let failed = failed.map(|why| {
            div().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().text_color(colors.error).child(why)
        });
        // What's chosen gives way to the buttons, shortened, where the bar's as narrow as a phone's.
        let picks = h_flex().flex_1().min_w_0().gap(look::Space::Small).children(picks);
        h_flex()
            .w_full()
            .gap(look::Space::Small)
            .child(picks)
            .children(failed)
            .child(another)
            .child(send)
            .into_any_element()
    }

    fn chose_bar(&self, choice: &Choice, cx: &mut Context<Self>) -> AnyElement {
        let colors = look::colors(cx);
        let (chose, note) = answered(&self.proposal.current, choice);
        v_flex()
            .w_full()
            .gap(look::Space::XSmall)
            .child(div().child(chose))
            .children(note.map(|note| div().text_color(colors.text_muted).child(note)))
            .into_any_element()
    }

    /// While another round is asked for, it says the next revision shows here once the agent writes it, which says
    /// nothing of whether it's started, since the request may still wait in the queue.
    pub(super) fn banner(&self, cx: &mut Context<Self>) -> Option<look::Banner> {
        if let Some(newest) = self.held_back() {
            let show = format!("Show revision {newest}");
            let show =
                look::button("show-newest-revision", look::ButtonKind::Borderless, look::ControlSize::Small, show)
                    .off(self.answering.going())
                    .on_click(cx.listener(|this, _, _, cx| this.show_newest(cx)));
            let said = held_back_said(newest);
            return Some(look::banner(look::BannerKind::Note).id("proposal-revised-since").child(said).answer(show));
        }
        let (id, said) = banner_said(&self.proposal)?;
        Some(look::banner(look::BannerKind::Note).id(id).child(said))
    }

    fn send_button(off: bool, cx: &mut Context<Self>) -> AnyElement {
        look::button("send-proposal-answer", look::ButtonKind::Main, look::ControlSize::Regular, "Send")
            .after(look::key(look::KeyKind::Plain, "enter"))
            .off(off)
            .on_click(cx.listener(|this, _, _, cx| this.send(cx)))
            .into_any_element()
    }
}

fn round_bar(round: &Round, cx: &App) -> AnyElement {
    let colors = look::colors(cx);
    let (asked, note) = round_said(round);
    let asked = h_flex()
        .gap(look::Space::Small)
        .items_center()
        .child(gpui_kit::component::Icon::new(gpui_kit::assets::IconName::RotateCw).sized(look::IconSize::Regular))
        .child(asked);
    v_flex()
        .w_full()
        .gap(look::Space::XSmall)
        .child(asked)
        .child(div().text_color(colors.text_muted).child(note))
        .into_any_element()
}

/// What the bar says once another round is asked for: that it was, then the note that asked.
pub(super) fn round_said(round: &Round) -> (&'static str, String) {
    ("Another round", round.note.clone())
}

/// What the bar says is picked for `question`, by its header when there are several.
pub(super) fn picked(question: &ProposalQuestion, chosen: Option<OptionPlace>, several: bool) -> String {
    let said = match chosen.and_then(|place| question.named(place)) {
        Some((letter, option)) => format!("{letter} · {}", option.label.trim()),
        None => "Not chosen".to_string(),
    };
    if several { format!("{}: {said}", question.header.trim()) } else { said }
}

/// What the bar says once `choice` answered `revision`: what was chosen, then the note, if one went with it.
pub(super) fn answered(revision: &ProposalRevision, choice: &Choice) -> (String, Option<String>) {
    let chosen = revision.chosen_in_words().unwrap_or_default();
    (format!("Chose {chosen}"), Some(choice.note.clone()).filter(|note| !note.is_empty()))
}

/// What the banner says while the page stays on a revision the agent has replaced with `newest`.
pub(super) fn held_back_said(newest: RevisionNumber) -> String {
    format!("The agent wrote revision {newest}, so this one can't be answered.")
}

/// The banner's ID and what it says, once another round is asked for or the agent has withdrawn the proposal.
pub(super) fn banner_said(proposal: &Proposal) -> Option<(&'static str, String)> {
    match proposal.standing() {
        RevisionStanding::AnotherRound(_) => {
            let next = proposal.current.number.next();
            let said = format!("You asked for another round. Revision {next} shows here once the agent writes it.");
            Some(("proposal-another-round", said))
        }
        RevisionStanding::Withdrawn(withdrawal) => {
            Some(("proposal-withdrawn", format!("Withdrawn by the agent: {}", withdrawal.why.trim())))
        }
        RevisionStanding::Waiting | RevisionStanding::Chose(_) | RevisionStanding::Responded => None,
    }
}
