use serde::{Deserialize, Serialize};

use super::{DecisionPart, Kept, Modes};
use crate::capability::Claimed;
use crate::capability::area::area;

area! { "approvals";
    /// The agent runs in any approval mode [`Modes`] offers. It reports every change of mode, its own included, so what
    /// a chat shows is the mode the agent is in.
    Modes => 1 modes: Modes,
    /// The agent asks before a use its mode doesn't allow, and waits for a decision. No turn ends with a request open:
    /// one open as the turn is cancelled is resolved as cancelled. A decision that settles other open requests too
    /// reports each of those resolved.
    Requests => 2 requests: Requests,
    /// A request comes with rules the agent suggests keeping, so the same use isn't asked about again, and a decision
    /// can keep one, where [`Requests::kept`] says.
    SuggestedRules => 3 suggested_rules: Claimed,
    /// A request can ask to reach a host on the network, naming it and how, and a decision can keep a rule for it.
    NetworkRequests => 4 network_requests: Claimed,
    /// A request can ask for more access than the mode gives, granted in whole or part for the turn or conversation.
    AccessRequests => 5 access_requests: Claimed,
    /// In a mode whose uses beyond it go to [`Beyond::Reviewer`](super::Beyond::Reviewer), each is recorded as a
    /// request, which the reviewer's verdict resolves, so the person sees every use that was reviewed.
    ReviewVerdicts => 6 review_verdicts: Claimed,
    /// The person can overrule a reviewer's refusal, and the use goes ahead.
    Overrule => 7 overrule: Claimed,
    /// Some requests come whatever the mode, and say so. No rule can be kept from one.
    AlwaysAsks => 8 always_asks: Claimed,
    /// A use refused without asking is reported with what refused it and why, so the person sees why a call failed.
    Denials => 9 denials: Claimed,
    /// The rules the agent goes by can be read, whole.
    Rules => 10 rules: Claimed,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Requests {
    #[serde(default)]
    #[n(1)]
    pub parts: Vec<DecisionPart>,
    /// Empty where no rule can be kept.
    #[serde(default)]
    #[n(2)]
    pub kept: Vec<Kept>,
}
