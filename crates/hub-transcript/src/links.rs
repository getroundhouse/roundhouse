use protocol::capability::calls::Call;
use protocol::model::{Seq, SubagentId};

#[derive(Clone, Copy, Debug, Eq, PartialEq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub struct Occurrence {
    pub seq: Seq,
    pub member: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Role {
    Result,
    Task,
    Outcome,
    Launch,
    Restart,
    Cause,
    Report,
    Dropped,
    Resolution,
    Request,
    Denial,
    Goal,
    /// The source is the failed request whose card says this.
    SaidIn,
    Answer,
    Command,
}

pub struct CallSite {
    pub at: Occurrence,
    pub document: Option<SubagentId>,
    pub launch: bool,
    pub untranslated: bool,
    pub target: Option<SubagentId>,
}

impl CallSite {
    pub fn new(at: Occurrence, document: Option<SubagentId>, call: &Call) -> Self {
        let launch = matches!(call, Call::Subagent(start) if start.resumes.is_none());
        let target = if let Call::MessageSubagent(send) = call {
            Some(send.subagent.clone())
        } else if let Call::Subagent(start) = call {
            start.resumes.clone()
        } else {
            None
        };
        Self { at, document, launch, target, untranslated: matches!(call, Call::Other { .. }) }
    }

    pub fn result(&self, document: Option<&SubagentId>, returned: bool) -> Option<Occurrence> {
        (!returned && self.document.as_ref() == document).then_some(self.at)
    }
}

/// A provider can name the original launch again on every restart.
#[derive(Default, Debug, PartialEq, Eq)]
pub struct Turn {
    pub launch: Option<Occurrence>,
    pub cause: Option<Occurrence>,
}

impl Turn {
    pub fn first(child: &SubagentId, call: Option<&CallSite>, already_launched: bool) -> Self {
        let launch = call.filter(|c| c.launch && !already_launched && c.document.as_ref() != Some(child));
        Self { launch: launch.map(|c| c.at), cause: None }
    }

    pub fn again(child: &SubagentId, original: &CallSite, reported: Option<&CallSite>) -> Self {
        let cause = reported.filter(|c| {
            (c.untranslated || c.target.as_ref() == Some(child))
                && c.document == original.document
                && c.at > original.at
        });
        Self { launch: Some(original.at), cause: cause.map(|c| c.at) }
    }
}
