use serde::{Deserialize, Serialize};

use super::{Capability, Rule};
use crate::capability::asking::{Question, ServerRequest, TypedAnswer};
use crate::capability::calls::Call;
use crate::computer::ComputerRequest;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub asks: Asks,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub suggested: Vec<Rule>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub always: bool,
    /// In the agent's words, such as what its check of a command found.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
}

impl Request {
    pub fn needs(&self) -> Vec<crate::capability::Capability> {
        let Request { asks, suggested, always, why: _ } = self;
        let mut needs = vec![asks.needs()];
        if !suggested.is_empty() {
            needs.push(Capability::SuggestedRules.into());
        }
        if *always {
            needs.push(Capability::AlwaysAsks.into());
        }
        needs
    }
}

impl Request {
    /// Wherever it's kept. A decision on a call keeps only these, so none keeps a rule wider than the agent asked for.
    pub fn suggests(&self, rule: &Rule) -> bool {
        let same = |suggested: &&Rule| {
            (suggested.covers, &suggested.matching, suggested.effect) == (rule.covers, &rule.matching, rule.effect)
        };
        self.suggested.iter().any(|suggested| same(&suggested))
    }

    /// Positions among its questions.
    pub fn secret_questions(&self) -> impl Iterator<Item = usize> {
        let questions = if let Asks::Questions { questions } = &self.asks { questions.as_slice() } else { &[] };
        questions.iter().enumerate().filter(|(_, q)| q.typed == TypedAnswer::Secret).map(|(at, _)| at)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "asks", rename_all = "snake_case")]
pub enum Asks {
    /// The call it would make, which is also the call as recorded.
    Call { call: Call },
    /// Questions for the person, in order.
    Questions { questions: Vec<Question> },
    /// `file` is where the agent wrote the plan, if it did.
    Plan {
        plan: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        file: Option<String>,
    },
    /// See [`Capability::NetworkRequests`].
    Network { host: String, protocol: NetworkProtocol },
    /// See [`Capability::AccessRequests`].
    Access { access: Vec<Access> },
    /// What a tool server asks the person, through the agent.
    Server(ServerRequest),
    /// What the hub asks before it runs something for the agent. Only `ComputerAccess.decide` can allow it.
    Computer { request: ComputerRequest },
    #[serde(other)]
    Unknown,
}

impl Asks {
    pub fn needs(&self) -> crate::capability::Capability {
        match self {
            Asks::Call { .. } | Asks::Computer { .. } | Asks::Unknown => Capability::Requests.into(),
            Asks::Questions { .. } => crate::capability::asking::Capability::Questions.into(),
            Asks::Plan { .. } => crate::capability::asking::Capability::PlanApproval.into(),
            Asks::Network { .. } => Capability::NetworkRequests.into(),
            Asks::Access { .. } => Capability::AccessRequests.into(),
            Asks::Server(_) => crate::capability::asking::Capability::ServerRequests.into(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum NetworkProtocol {
    Http,
    Https,
    Socks5Tcp,
    Socks5Udp,
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "to", rename_all = "snake_case")]
pub enum Access {
    Read {
        path: String,
    },
    Write {
        path: String,
    },
    Network,
    #[serde(other)]
    Unknown,
}
