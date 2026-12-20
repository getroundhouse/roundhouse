//! Ordinary questions in chat, before and after the person answers.

use client_ui::TranscriptCard;
use gpui_kit::component::{Size, h_flex, v_flex};
use gpui_kit::{App, Div, IntoElement, ParentElement as _, Styled as _, Window, div, px};
use look::on_boards::Undecided;
use look::{ButtonKind, ChipKind, ChipSize, ControlSize, Shaped as _, Signal, Space, Type, Typeset as _, Work};
use protocol::capability::asking::{Choose, Question, QuestionAnswer, QuestionOption, TypedAnswer};
use protocol::model::{ChatQuestion, QuestionReply};

use crate::rows::answered::{ChatAnswers, Outcome};
use crate::rows::block;
use crate::{QuestionCard, QuestionPages};

type Choices = &'static [(&'static str, &'static str)];

pub(super) const BADGE: &str = "What should the PR badge show?";
pub(super) const BADGE_CHOICES: Choices = &[
    ("Status only", "Leave more room for the branch name."),
    ("Status and number", "Show which PR belongs to each workspace."),
];
const PLACES: Choices = &[("Sidebar", ""), ("Workspace tabs", ""), ("Home", "")];
const TOOLTIP: &str = "What should the tooltip say?";

#[derive(Clone, Copy)]
pub enum Answer {
    Unselected,
    Selected,
    PrTitle,
    Guide,
    Start,
    FixedChoices,
    Custom,
    Several,
    WithText,
    Listening,
    Dictated,
    Empty,
    Written,
    First,
    Second,
    ThirdBlank,
    Complete,
}

#[derive(Clone, Copy)]
enum Writing {
    Unavailable,
    Offered,
    Field(&'static str),
    Live { saved: &'static str, hearing: &'static str },
}

struct Form {
    title: &'static str,
    context: Option<&'static str>,
    choices: Choices,
    recommended: &'static [usize],
    several: bool,
    picked: &'static [u32],
    writing: Writing,
}

fn badge() -> Form {
    Form {
        title: BADGE,
        context: None,
        choices: BADGE_CHOICES,
        recommended: &[],
        several: false,
        picked: &[0],
        writing: Writing::Offered,
    }
}

fn places() -> Form {
    Form {
        title: "Where should the badge appear?",
        context: None,
        choices: PLACES,
        recommended: &[],
        several: true,
        picked: &[0, 2],
        writing: Writing::Offered,
    }
}

fn text_answer(title: &'static str, words: &'static str) -> Form {
    Form {
        title,
        context: None,
        choices: &[],
        recommended: &[],
        several: false,
        picked: &[],
        writing: Writing::Field(words),
    }
}

fn group(showing: usize, answered: usize) -> (Vec<Form>, usize) {
    let mut forms = vec![badge(), places(), text_answer(TOOLTIP, "Open pull request")];
    for form in forms.iter_mut().skip(answered) {
        form.picked = &[];
        form.writing = Writing::Field("");
    }
    (forms, showing)
}

pub fn answer(example: Answer) -> Undecided {
    use Answer::{
        Complete, Custom, Dictated, Empty, First, FixedChoices, Guide, Listening, PrTitle, Second, Selected, Several,
        Start, ThirdBlank, Unselected, WithText, Written,
    };
    let single = |form| (vec![form], 0);
    let (forms, showing) = match example {
        Unselected => single(Form { recommended: &[0], picked: &[], ..badge() }),
        Selected => single(badge()),
        PrTitle => single(text_answer("What should the PR title be?", "Show PR status by workspace")),
        Guide => single(Form {
            title: "May I remove the exception for the GitHub guide?",
            context: Some(
                "The guide now passes the sentence length check. The policy test fails because the exception is unused.",
            ),
            choices: &[
                ("Remove it", "Apply the same limit as the other pages."),
                ("Keep it for now", "Leave the policy test failing."),
            ],
            picked: &[],
            ..badge()
        }),
        Start => group(0, 0),
        FixedChoices => single(Form { writing: Writing::Unavailable, ..badge() }),
        Custom => single(Form { picked: &[], writing: Writing::Field("Just the PR number"), ..badge() }),
        Several => single(Form { writing: Writing::Unavailable, ..places() }),
        WithText => {
            single(Form { recommended: &[0, 1], writing: Writing::Field("On Home, hide merged PRs."), ..places() })
        }
        Listening => single(Form {
            writing: Writing::Live {
                saved: "Only show open PRs.\nKeep the badge on the right.",
                hearing: "when the sidebar gets narrow shorten the branch name first so the badge stays visible",
            },
            ..places()
        }),
        Dictated => single(Form {
            writing: Writing::Field(
                "Only show open PRs.\nKeep the badge on the right.\nWhen the sidebar gets narrow, shorten the branch name first so the badge stays visible.",
            ),
            ..places()
        }),
        Empty => single(text_answer(TOOLTIP, "")),
        Written => single(text_answer(TOOLTIP, "Open pull request")),
        First => group(0, 1),
        Second => group(1, 2),
        ThirdBlank => group(2, 2),
        Complete => group(2, 3),
    };
    Undecided::new(move |window, cx| {
        window.with_id(("question", example as usize), |window| card(forms, showing, window, cx).into_any_element())
    })
}

pub(super) fn question(title: &'static str, choices: Choices, window: &mut Window, cx: &mut App) -> TranscriptCard {
    card(vec![Form { title, choices, ..badge() }], 0, window, cx)
}

pub(super) fn unanswered(
    title: &'static str,
    choices: Choices,
    several: bool,
    window: &mut Window,
    cx: &mut App,
) -> TranscriptCard {
    card(vec![Form { title, choices, several, recommended: &[0], picked: &[], ..badge() }], 0, window, cx)
}

fn card(forms: Vec<Form>, showing: usize, window: &mut Window, cx: &mut App) -> TranscriptCard {
    let writing = forms[showing].writing;
    let (items, answers): (Vec<_>, Vec<_>) = forms.into_iter().map(Form::sample).unzip();
    let pages = match QuestionPages::new(items, &answers) {
        Ok(pages) => pages,
        Err(error) => {
            return TranscriptCard {
                title: error.to_string().into(),
                icon: gpui_kit::assets::IconName::CircleX,
                body: div(),
                response: client_ui::Response::Summary,
            };
        }
    };
    let view = window.use_keyed_state("questions", cx, |window, cx| QuestionCard::new(pages, showing, window, cx));
    let speech = if let Writing::Live { hearing, .. } = writing {
        let line = div()
            .w_full()
            .px(Size::default().input_px())
            .pb(Space::Small)
            .typeset(Type::Body, window)
            .text_color(look::colors(cx).text_muted)
            .child(hearing);
        Some((line, recording(cx)))
    } else {
        None
    };
    view.update(cx, |card, cx| card.draw(speech, window, cx))
}

impl Form {
    fn sample(self) -> (ChatQuestion, QuestionAnswer) {
        let question = Question {
            text: self.title.into(),
            header: None,
            choose: if self.several { Choose::Several } else { Choose::One },
            typed: if matches!(self.writing, Writing::Unavailable) { TypedAnswer::No } else { TypedAnswer::Yes },
            options: self
                .choices
                .iter()
                .enumerate()
                .map(|(index, &(label, detail))| QuestionOption {
                    label: label.into(),
                    description: (!detail.is_empty()).then(|| detail.into()),
                    recommended: self.recommended.contains(&index),
                    preview: None,
                })
                .collect(),
        };
        let typed = match self.writing {
            Writing::Unavailable | Writing::Offered => None,
            Writing::Field(words) | Writing::Live { saved: words, .. } => Some(words.to_owned()),
        };
        let answer = QuestionAnswer { picked: self.picked.to_vec(), typed };
        (ChatQuestion { question, context: self.context.map(str::to_owned) }, answer)
    }
}

fn recording(cx: &App) -> Div {
    let size = ControlSize::Regular;
    let cancel = look::button("cancel", ButtonKind::Borderless, size, "Esc");
    let square = div().size(px(9.0)).corners(look::Corner::Glyph).bg(look::colors(cx).brand);
    let finish =
        look::glyph_button("stop", ButtonKind::Borderless, size, square).accessibility_label("Finish dictation");
    h_flex().justify_end().gap(Space::Small).child(cancel).child(finish)
}

#[derive(Clone, Copy)]
pub enum QuestionView {
    Closed,
    Open,
}

#[derive(Clone, Copy)]
pub enum PastQuestion {
    Choice,
    Written,
    Skipped,
    ByChat,
    Parser,
    Together(usize),
    Places,
}

fn submitted(example: PastQuestion) -> (Vec<Form>, Option<&'static str>) {
    let written = || text_answer(TOOLTIP, "Open build log");
    match example {
        PastQuestion::Choice => {
            let form = Form {
                title: "What should open when you click a failed check?",
                context: Some(
                    "The build log shows the first error. The check page also lists earlier runs and lets you retry the check.",
                ),
                choices: &[("Build log in a new tab", ""), ("Check page", "")],
                recommended: &[0],
                ..badge()
            };
            (vec![form], None)
        }
        PastQuestion::Written => (vec![written()], None),
        PastQuestion::Skipped => {
            let form = Form {
                title: "Should the tab follow retries?",
                choices: &[("Yes", ""), ("No", "")],
                picked: &[],
                ..badge()
            };
            (vec![form], None)
        }
        PastQuestion::ByChat => (vec![written()], Some("Fix CI")),
        PastQuestion::Parser => {
            let form = Form {
                title: "Should the YAML parser's errors stay one type, or split in two?",
                choices: &[("Split in two", ""), ("Keep one type", "")],
                ..badge()
            };
            (vec![form], Some("Move the parsers"))
        }
        PastQuestion::Together(count) => (group(0, count).0, None),
        PastQuestion::Places => (vec![places()], None),
    }
}

pub fn past_question(example: PastQuestion, view: QuestionView) -> Undecided {
    let (forms, chat) = submitted(example);
    let (questions, mut answers): (Vec<_>, Vec<_>) = forms.into_iter().map(Form::sample).unzip();
    for answer in &mut answers {
        answer.typed = answer.typed.take().filter(|answer| !answer.is_empty());
    }
    let reply = QuestionReply { by: chat.map(Into::into), answers };
    Undecided::new(move |window, cx| {
        let answers = ChatAnswers { questions, outcome: Outcome::Reply(reply) };
        let chip = chat.map(|title| {
            look::chip(ChipKind::WorkspaceOrChat, ChipSize::Regular, title).doing(Signal::Working, Work::NoPr)
        });
        history(&answers, view, chip, window, cx)
    })
}

fn history(
    answers: &ChatAnswers,
    view: QuestionView,
    chip: Option<look::Chip>,
    window: &Window,
    cx: &App,
) -> gpui_kit::AnyElement {
    let open = matches!(view, QuestionView::Open);
    let details = open.then(|| {
        let list = answers.details(|_, _, text| div().child(text.to_owned()), window, cx);
        block::frame(cx).child(list)
    });
    v_flex()
        .w_full()
        .typeset(Type::Body, window)
        .child(answers.line("question", open, chip))
        .children(details)
        .into_any_element()
}

#[derive(Clone, Copy)]
pub enum Withdrawn {
    Single,
    Together,
}

pub fn withdrawn_question(example: Withdrawn, view: QuestionView) -> Undecided {
    let (forms, reason) = match example {
        Withdrawn::Single => {
            let form = Form {
                context: Some("This release has a separate branch."),
                ..text_answer("Which branch should I use?", "")
            };
            (vec![form], "I found the target branch in the release checklist.")
        }
        Withdrawn::Together => (group(0, 0).0, "You asked me to leave the sidebar unchanged."),
    };
    let questions: Vec<_> = forms.into_iter().map(|form| form.sample().0).collect();
    Undecided::new(move |window, cx| {
        let answers = ChatAnswers { questions, outcome: Outcome::Withdrawn(reason.into()) };
        history(&answers, view, None, window, cx)
    })
}
