use serde::{Deserialize, Serialize};

use super::{Access, Asks, Capability, Request, Rule, RuleEffect};
use crate::capability::asking::{self, PlanContext, QuestionAnswer, ServerAnswer};
use crate::capability::{Capabilities, Capability as Any};

/// What a decision can do besides allowing a use once or refusing it, which every request takes. A request takes a
/// decision only when it takes every part the decision has.
#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum DecisionPart {
    /// The same use isn't asked about again in this conversation.
    #[n(1)]
    ForConversation,
    #[n(2)]
    KeepAllow,
    /// The refusal carries the person's words, which the agent reads before it carries on.
    #[n(3)]
    Words,
    #[n(4)]
    Stop,
    #[n(5)]
    KeepDeny,
    #[serde(other)]
    #[n(6)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "decision", rename_all = "snake_case")]
pub enum Decision {
    /// The use goes ahead as asked, since a call isn't edited before it's allowed: one the person would have go
    /// otherwise is denied, with words that say what to do instead.
    Allow { remember: Remember },
    Deny {
        /// `None` leaves the words to the adapter.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        words: Option<String>,
        then: AfterDenial,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        keep: Option<Rule>,
    },
    /// One for each of the request's questions, in order.
    Answer { answers: Vec<QuestionAnswer> },
    /// The agent starts on the plan in the mode its adapter goes on in after one, so a decision names none.
    ApprovePlan { context: PlanContext },
    KeepPlanning {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        words: Option<String>,
    },
    /// What was granted of the access asked for.
    Grant { access: Vec<Access>, lasts: Lasts },
    /// The answer to a tool server's request.
    Respond(ServerAnswer),
    /// One read from the log that this build doesn't know, which a client shows as answered without saying how, and
    /// which is never sent on.
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "remember", rename_all = "snake_case")]
pub enum Remember {
    Once,
    Conversation,
    Rule(Rule),
    #[serde(other)]
    Unknown,
}

impl Remember {
    pub fn rule(&self) -> Option<&Rule> {
        if let Remember::Rule(rule) = self { Some(rule) } else { None }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AfterDenial {
    /// The agent carries on, trying something else.
    Continue,
    Stop,
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Lasts {
    Turn,
    Conversation,
    #[serde(other)]
    Unknown,
}

impl Decision {
    pub fn needs(&self) -> Vec<Any> {
        match self {
            Decision::Allow { .. } | Decision::Deny { .. } => vec![Capability::Requests.into()],
            Decision::Answer { .. } => vec![asking::Capability::Questions.into()],
            Decision::ApprovePlan { context: PlanContext::Fresh, .. } => {
                vec![asking::Capability::PlanApproval.into(), asking::Capability::FreshPlan.into()]
            }
            Decision::ApprovePlan { .. } | Decision::KeepPlanning { .. } => {
                vec![asking::Capability::PlanApproval.into()]
            }
            Decision::Grant { .. } => vec![Capability::AccessRequests.into()],
            Decision::Respond(_) => vec![asking::Capability::ServerRequests.into()],
            Decision::Unknown => Vec::new(),
        }
    }

    /// Each of which the run's requests have to take.
    pub fn parts(&self) -> Vec<DecisionPart> {
        let mut parts = Vec::new();
        if let Decision::Allow { remember } = self {
            parts.extend(match remember {
                Remember::Once => None,
                Remember::Conversation => Some(DecisionPart::ForConversation),
                Remember::Rule(_) => Some(DecisionPart::KeepAllow),
                Remember::Unknown => Some(DecisionPart::Unknown),
            });
        }
        if let Decision::Deny { words, then, keep } = self {
            parts.extend(words.as_ref().map(|_| DecisionPart::Words));
            parts.extend(match then {
                AfterDenial::Continue => None,
                AfterDenial::Stop => Some(DecisionPart::Stop),
                AfterDenial::Unknown => Some(DecisionPart::Unknown),
            });
            parts.extend(keep.as_ref().map(|_| DecisionPart::KeepDeny));
        }
        parts
    }

    /// Nothing this build doesn't know is taken, since the adapter couldn't tell its agent.
    pub fn allowed(&self, claims: &Capabilities) -> bool {
        let requests = claims.approvals.requests.as_ref();
        let parts = self.parts().iter().all(|part| requests.is_some_and(|r| r.parts.contains(part)));
        let kept = self.rule().is_none_or(|(rule, effect)| {
            rule.is_known() && rule.effect == effect && requests.is_some_and(|r| r.kept.contains(&rule.kept))
        });
        let known = match self {
            Decision::ApprovePlan { context } => *context != PlanContext::Unknown,
            Decision::Grant { access, lasts } => !access.contains(&Access::Unknown) && *lasts != Lasts::Unknown,
            Decision::Respond(answer) => *answer != ServerAnswer::Unknown,
            Decision::Allow { .. }
            | Decision::Deny { .. }
            | Decision::Answer { .. }
            | Decision::KeepPlanning { .. } => true,
            Decision::Unknown => false,
        };
        claims.has_all(self.needs()) && parts && kept && known
    }

    /// A question the person chose not to answer gets an empty answer, so that's said one way, which every adapter
    /// takes. A call keeps only a rule the request suggests, and a request that comes whatever the mode keeps none. One
    /// this build doesn't know can only be refused. *Unconfirmed:* an empty answer as the one way to leave a question
    /// unanswered, and a call keeping only a rule its request suggests.
    pub fn answers(&self, request: &Request) -> bool {
        let keeps_none = |rule: Option<&Rule>| rule.is_none() || !request.always;
        let suggested = |rule: Option<&Rule>| keeps_none(rule) && rule.is_none_or(|rule| request.suggests(rule));
        match (&request.asks, self) {
            (Asks::Server(form), Decision::Respond(answer)) => form.takes(answer),
            (Asks::Call { .. }, Decision::Allow { remember }) => suggested(remember.rule()),
            (Asks::Call { .. }, Decision::Deny { keep, .. }) => suggested(keep.as_ref()),
            (Asks::Network { .. }, Decision::Allow { remember }) => keeps_none(remember.rule()),
            (Asks::Questions { questions }, Decision::Answer { answers }) => {
                answers.len() == questions.len() && questions.iter().zip(answers).all(|(q, a)| q.takes(a))
            }
            (Asks::Access { access: asked }, Decision::Grant { access, .. }) => {
                access.iter().all(|granted| asked.contains(granted))
            }
            (Asks::Network { .. } | Asks::Access { .. }, Decision::Deny { keep, .. }) => keeps_none(keep.as_ref()),
            (Asks::Plan { .. }, Decision::ApprovePlan { .. } | Decision::KeepPlanning { .. })
            | (Asks::Computer { .. } | Asks::Unknown, Decision::Deny { keep: None, .. }) => true,
            _ => false,
        }
    }

    /// Returns the decision as the hub records it, with each secret answer taken out.
    #[must_use]
    pub fn without_secrets(&self, request: &Request) -> Decision {
        let mut decision = self.clone();
        if let Decision::Answer { answers } = &mut decision {
            for at in request.secret_questions() {
                if let Some(answer) = answers.get_mut(at) {
                    *answer = QuestionAnswer::default();
                }
            }
        }
        decision
    }

    fn rule(&self) -> Option<(&Rule, RuleEffect)> {
        match self {
            Decision::Allow { remember: Remember::Rule(rule), .. } => Some((rule, RuleEffect::Allow)),
            Decision::Deny { keep: Some(rule), .. } => Some((rule, RuleEffect::Deny)),
            Decision::Allow { .. }
            | Decision::Deny { .. }
            | Decision::Answer { .. }
            | Decision::ApprovePlan { .. }
            | Decision::KeepPlanning { .. }
            | Decision::Grant { .. }
            | Decision::Respond(_)
            | Decision::Unknown => None,
        }
    }
}
