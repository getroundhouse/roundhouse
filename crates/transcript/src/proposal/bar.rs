use gpui_kit::component::input::Textarea;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, Context, Div, Entity, InteractiveElement as _, IntoElement as _, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div, px,
};
use look::{IconSizing as _, Shaped as _, Typeset as _};
use protocol::model::{NamedAnswer, RevisionStanding, Round};

use super::answering::Sending;
use super::view::{COLUMN, ProposalView};

impl ProposalView {
    /// The bar at the page's foot, or none once the agent's withdrawn it, since nothing more can be said to it, and the
    /// banner says why.
    pub(super) fn foot(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (inside, dictation) = match self.proposal.standing() {
            RevisionStanding::Waiting => {
                let (inside, dictation) = self.editor(window, cx);
                (inside, Some(dictation))
            }
            RevisionStanding::Chose(choice) => {
                let chosen = self
                    .proposal
                    .current
                    .chosen()
                    .unwrap_or_default()
                    .into_iter()
                    .map(NamedAnswer::Chosen)
                    .collect::<Vec<_>>();
                (receipt(&chosen, &choice.note, window, cx).into_any_element(), None)
            }
            RevisionStanding::Replied(reply) => (
                receipt(&reply.named(&self.proposal.current.proposed), &reply.note, window, cx).into_any_element(),
                None,
            ),
            RevisionStanding::AnotherRound(round) => (round_bar(round, window, cx), None),
            RevisionStanding::Responded => {
                let inside =
                    div().child("Responded, in a way this version of Roundhouse can't show").into_any_element();
                (inside, None)
            }
            RevisionStanding::Withdrawn(_) => return None,
        };
        Some(Self::bar(inside, dictation.as_ref(), window, cx))
    }

    fn editor(&mut self, window: &mut Window, cx: &mut Context<Self>) -> (AnyElement, Entity<dictation_ui::Field>) {
        let (input, dictation) = self.note(window, cx);
        let live = dictation.read(cx).live_line(window, cx).map(|line| {
            div().w_full().pt(look::Space::XSmall).child(line.px(gpui_kit::component::Size::default().input_px()))
        });
        let field = div()
            .id("proposal-note")
            .w_full()
            .child(Textarea::new(&input).appearance(false).readonly(self.answering.going()))
            .children(live)
            .test_support();
        let row = match dictation_ui::Field::controls(&dictation, look::ControlSize::Regular, window, cx) {
            Some(controls) => controls.into_any_element(),
            None => self.actions(window, cx),
        };
        let inside = v_flex()
            .w_full()
            .gap(look::Space::Small)
            .children((!self.noted(cx).is_empty()).then(|| note_label(window, cx)))
            .child(field)
            .child(row)
            .into_any_element();
        (inside, dictation)
    }

    fn bar(
        inside: AnyElement,
        dictation: Option<&Entity<dictation_ui::Field>>,
        window: &Window,
        cx: &App,
    ) -> AnyElement {
        let colors = look::colors(cx);
        let inside = if dictation.is_none() {
            // A long note must leave room to read the questions, especially on the phone.
            div()
                .id("proposal-receipt")
                .max_h(window.viewport_size().height * 0.4)
                .overflow_y_scroll()
                .child(inside)
                .into_any_element()
        } else {
            inside
        };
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
            .typeset(look::Type::Body, window)
            .child(inside)
            .children(dictation.map(|field| field.read(cx).edge()))
            .test_support();
        let bar = match dictation {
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
    }

    fn actions(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let answers = self.answers(cx);
        let count = answers.iter().filter(|answer| answer.answered()).count();
        let send = Self::send_button(!self.ready(count, cx), cx);
        let colors = look::colors(cx);
        let progress = div()
            .flex_1()
            .min_w_0()
            .typeset(look::Type::Detail, window)
            .text_color(colors.text_muted)
            .child(format!("{count} of {} answered", answers.len()));
        let failed = match &self.answering.sending {
            Sending::Failed(why) => Some(why.clone()),
            Sending::Idle | Sending::Going => None,
        };
        let failed = failed.map(|why| {
            div().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().text_color(colors.error).child(why)
        });
        h_flex().w_full().gap(look::Space::Small).child(progress).children(failed).child(send).into_any_element()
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
            let said = format!("The agent wrote revision {newest}, so this one can't be answered.");
            return Some(look::banner(look::BannerKind::Note).id("proposal-revised-since").child(said).answer(show));
        }
        let (id, said) = match self.proposal.standing() {
            RevisionStanding::AnotherRound(_) => {
                let next = self.proposal.current.number.next();
                (
                    "proposal-another-round",
                    format!("You asked for another round. Revision {next} shows here once the agent writes it."),
                )
            }
            RevisionStanding::Withdrawn(withdrawal) => {
                ("proposal-withdrawn", format!("Withdrawn by the agent: {}", withdrawal.why.trim()))
            }
            RevisionStanding::Waiting
            | RevisionStanding::Chose(_)
            | RevisionStanding::Replied(_)
            | RevisionStanding::Responded => return None,
        };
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

fn round_bar(round: &Round, window: &Window, cx: &App) -> AnyElement {
    let colors = look::colors(cx);
    let asked = h_flex()
        .gap(look::Space::Small)
        .items_center()
        .child(
            gpui_kit::component::Icon::new(gpui_kit::assets::IconName::RotateCw).sized(look::IconSize::Regular, window),
        )
        .child("Another round");
    v_flex()
        .w_full()
        .gap(look::Space::XSmall)
        .child(asked)
        .child(div().text_color(colors.text_muted).child(round.note.clone()))
        .into_any_element()
}

fn note_label(window: &Window, cx: &App) -> Div {
    div().typeset(look::Type::Detail, window).text_color(look::colors(cx).text_muted).child("Note on the proposal")
}

fn receipt(answers: &[NamedAnswer], note: &str, window: &Window, cx: &App) -> Div {
    let count = answers.iter().filter(|answer| answer.answered()).count();
    let sent = v_flex().w_full().gap(look::Space::Small);
    let title = div().typeset(look::Type::Heading, window);
    if count == 0 {
        return sent.child(title.child("Sent · Note only")).child(note.to_owned());
    }
    let lines = answers.iter().filter_map(|answer| match answer {
        NamedAnswer::Chosen(option) => Some(format!("{} · {}, {}", option.header, option.letter, option.label)),
        NamedAnswer::Written { header, .. } => Some(format!("{header} · Written answer")),
        NamedAnswer::Undecided { .. } | NamedAnswer::Unknown => None,
    });
    let sent = sent.child(title.child(format!("Sent · {count} of {} answered", answers.len()))).children(lines);
    if note.is_empty() { sent } else { sent.child(note_label(window, cx)).child(note.to_owned()) }
}
