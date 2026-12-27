use std::borrow::Cow;

use protocol::capability::Capabilities;
use protocol::capability::approvals::{AfterDenial, Asks, Decision, Remember, Request};
use protocol::capability::asking::{PlanContext, Question, QuestionAnswer, TypedAnswer};
use protocol::client::reader::Body;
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

    pub fn of_item(body: &'a Body) -> Option<Self> {
        let Body::ApprovalRequested { request, .. } = body else { return None };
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
            | Asks::Computer { .. }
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
            Asks::Questions { .. } | Asks::Access { .. } | Asks::Server(_) | Asks::Computer { .. } | Asks::Unknown => {
                None
            }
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
            Asks::Call { .. }
            | Asks::Network { .. }
            | Asks::Access { .. }
            | Asks::Server(_)
            | Asks::Computer { .. }
            | Asks::Unknown => Decision::Deny { words, then: AfterDenial::Continue, keep: None },
        }
    }

    /// One for each question, in the order asked, with an empty one for a question they left.
    pub fn answered(&self, answers: Vec<QuestionAnswer>) -> Decision {
        Decision::Answer { answers }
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answered(pub Vec<QuestionAnswer>);

impl Answered {
    pub fn to(&self, at: usize, question: &Question) -> Option<String> {
        let said: Vec<&str> = question.said(self.0.get(at)?).collect();
        (!said.is_empty()).then(|| said.join(", "))
    }
}
