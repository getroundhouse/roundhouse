use std::borrow::Cow;

use protocol::capability::Capabilities;
use protocol::capability::approvals::{AfterDenial, Asks, Decision, Remember, Request};
use protocol::capability::asking::{PlanContext, Question, QuestionAnswer, TypedAnswer};
use protocol::event::EventBody;
use protocol::model::{RunCapabilities, RunId};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Approval<'a> {
    request: Cow<'a, Request>,
}

impl<'a> Approval<'a> {
    pub fn of(body: &'a EventBody) -> Option<Self> {
        let EventBody::ApprovalRequested { request, .. } = body else { return None };
        Some(Approval { request: Cow::Borrowed(request) })
    }

    pub fn request(&self) -> &Request {
        &self.request
    }

    pub fn asks(&self) -> &Asks {
        &self.request.asks
    }

    pub fn questions(&self) -> Option<&[Question]> {
        match self.asks() {
            Asks::Questions { questions } => Some(questions),
            Asks::Call { .. }
            | Asks::Plan { .. }
            | Asks::Network { .. }
            | Asks::Access { .. }
            | Asks::Server(_)
            | Asks::Unknown => None,
        }
    }

    /// A secret answer is told to nothing but the agent.
    pub fn secret(&self, question: usize) -> bool {
        self.typed(question) == Some(TypedAnswer::Secret)
    }

    pub fn can_type(&self, question: usize) -> bool {
        matches!(self.typed(question), Some(TypedAnswer::Yes | TypedAnswer::Secret))
    }

    fn typed(&self, question: usize) -> Option<TypedAnswer> {
        Some(self.questions()?.get(question)?.typed)
    }

    /// `None` for what a yes doesn't answer, such as questions.
    pub fn approve(&self) -> Option<Decision> {
        match self.asks() {
            Asks::Call { .. } | Asks::Network { .. } => Some(Decision::Allow { remember: Remember::Once }),
            Asks::Plan { .. } => Some(Decision::ApprovePlan { context: PlanContext::Kept }),
            Asks::Questions { .. } | Asks::Access { .. } | Asks::Server(_) | Asks::Unknown => None,
        }
    }

    /// The agent carries on, told the person's `words` where they gave some. Questions are each given an empty answer,
    /// which is how a person chooses not to answer them.
    pub fn refuse(&self, words: Option<String>) -> Decision {
        match self.asks() {
            Asks::Plan { .. } => Decision::KeepPlanning { words },
            Asks::Questions { questions } => {
                Decision::Answer { answers: vec![QuestionAnswer::default(); questions.len()] }
            }
            Asks::Call { .. } | Asks::Network { .. } | Asks::Access { .. } | Asks::Server(_) | Asks::Unknown => {
                Decision::Deny { words, then: AfterDenial::Continue, keep: None }
            }
        }
    }

    /// One for each question, in the order asked, with an empty one for a question they left.
    pub fn answered(&self, answers: Vec<QuestionAnswer>) -> Decision {
        Decision::Answer { answers }
    }

    /// Answers `question` with what a person typed in a terminal, `said`, leaving any other question unanswered. Words
    /// naming an option's label choose it, as do labels separated by ", " where several can be. Otherwise they're what
    /// was typed.
    pub fn answered_in_words(&self, question: &str, said: &str) -> Option<Decision> {
        let questions = self.questions()?;
        let at = questions.iter().position(|asked| asked.text == question)?;
        let mut answers = vec![QuestionAnswer::default(); questions.len()];
        answers[at] = in_words(&questions[at], said);
        Some(self.answered(answers))
    }

    pub fn into_owned(self) -> Approval<'static> {
        Approval { request: Cow::Owned(self.request.into_owned()) }
    }
}

/// The claims of the `running` run where it's the one that `asked`, and otherwise `kind`'s, as near as anything says
/// of a run that's gone.
pub fn claims_of_the_asker<'c>(
    running: Option<&'c RunCapabilities>,
    asked: Option<RunId>,
    kind: Option<&'c Capabilities>,
) -> Option<&'c Capabilities> {
    running.filter(|running| Some(running.run) == asked).map(|running| &*running.claims).or(kind)
}

fn in_words(question: &Question, said: &str) -> QuestionAnswer {
    let at = |label: &str| {
        let at = question.options.iter().position(|option| option.label == label)?;
        u32::try_from(at).ok()
    };
    let picked = match at(said) {
        Some(one) => Some(vec![one]),
        None if question.several() => said.split(", ").map(at).collect(),
        None => None,
    };
    match picked {
        Some(picked) => QuestionAnswer { picked, typed: None },
        None => QuestionAnswer { picked: Vec::new(), typed: Some(said.to_string()) },
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answered(pub Vec<QuestionAnswer>);

impl Answered {
    pub fn of(body: &EventBody) -> Option<Self> {
        let EventBody::ApprovalResolved { decision: Some(decision), .. } = body else { return None };
        let Decision::Answer { answers } = &**decision else { return None };
        Some(Answered(answers.clone()))
    }

    pub fn to(&self, at: usize, question: &Question) -> Option<String> {
        let said: Vec<&str> = question.said(self.0.get(at)?).collect();
        (!said.is_empty()).then(|| said.join(", "))
    }
}
