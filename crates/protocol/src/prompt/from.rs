use serde::{Deserialize, Serialize};

use crate::link::Link;
use crate::model::{
    ApprovalId, FollowId, FollowNews, Place, ProposalId, QuestionReply, RevisionNumber, Seq, SessionId,
};

/// A client draws a prompt the hub wrote for what it is, and the hub doesn't count it as the person's words, such as
/// when it names a chat. The person's prompts are sent without it, so a prompt from before it was said is theirs.
#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(tag = "from", rename_all = "snake_case")]
pub enum PromptFrom {
    #[default]
    #[n(1)]
    Person,
    /// The hub delivering a response. Only replies from another chat carry its ID.
    #[n(2)]
    ProposalResponse {
        #[n(1)]
        proposal: ProposalId,
        #[n(2)]
        revision: RevisionNumber,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[n(3)]
        by: Option<SessionId>,
    },
    #[n(3)]
    QuestionReply {
        #[n(1)]
        question_id: ApprovalId,
        #[n(2)]
        asked: Seq,
        /// Where the answer is drawn, including when the page containing the question isn't loaded.
        #[n(3)]
        asked_at: Place,
        #[n(4)]
        reply: Box<QuestionReply>,
    },
    /// The hub telling the agent what happened on one of the chat's follows told through its queue.
    #[n(4)]
    Follow {
        #[n(1)]
        follow: FollowId,
        #[n(2)]
        news: FollowNews,
    },
    /// Another chat's agent wrote it, such as the prompt of a workspace that chat started. It's drawn as its text, as
    /// the person's is. The agent is handed a line naming the chat, in the prompt's hidden context.
    #[n(5)]
    Session {
        #[n(1)]
        session: SessionId,
    },
    /// The hub sends “Continue” as the first prompt of a fresh conversation at the person's request.
    #[n(7)]
    FreshContext,
    /// One this build doesn't know, from a newer hub, which isn't the person's.
    #[serde(other)]
    #[n(6)]
    Unknown,
}

impl PromptFrom {
    pub fn is_person(&self) -> bool {
        matches!(self, PromptFrom::Person)
    }

    /// Someone wrote it, the person or another chat's agent, rather than the hub, so it can title a chat.
    pub fn is_written(&self) -> bool {
        match self {
            PromptFrom::Person | PromptFrom::Session { .. } => true,
            PromptFrom::QuestionReply { .. }
            | PromptFrom::ProposalResponse { .. }
            | PromptFrom::Follow { .. }
            | PromptFrom::FreshContext
            | PromptFrom::Unknown => false,
        }
    }

    pub fn responds_to(&self) -> Option<&ProposalId> {
        if let PromptFrom::ProposalResponse { proposal, .. } = self { Some(proposal) } else { None }
    }

    /// What the agent is handed before the prompt, in its hidden context, which the record never keeps. Only a prompt
    /// another chat's agent wrote has any: the chat's link, so the agent doesn't take it for the person's words.
    pub fn hidden_context(&self) -> Option<String> {
        match self {
            PromptFrom::Session { session } => Some(format!(
                "(Roundhouse: an agent in another chat, {}, sent you this, not the person.)",
                Link::Session(session.clone())
            )),
            PromptFrom::Person
            | PromptFrom::QuestionReply { .. }
            | PromptFrom::ProposalResponse { .. }
            | PromptFrom::Follow { .. }
            | PromptFrom::FreshContext
            | PromptFrom::Unknown => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::PromptFrom;
    use crate::model::{FollowNews, PullRequestNumber, RevisionNumber};

    #[test]
    fn the_hubs_news_of_a_follow_says_which_follow_and_isnt_the_persons() {
        let news = FollowNews::Gone { pull_request: PullRequestNumber::try_from(7).unwrap() };
        let told = PromptFrom::Follow { follow: "f".into(), news };

        let sent = serde_json::to_value(&told).unwrap();

        let form =
            serde_json::json!({"from": "follow", "follow": "f", "news": {"happened": "gone", "pull_request": 7}});
        assert_eq!(sent, form);
        assert_eq!(serde_json::from_value::<PromptFrom>(sent).unwrap(), told);
        assert_eq!((told.is_person(), told.responds_to()), (false, None));
    }

    #[test]
    fn another_chats_prompt_was_written_and_tells_the_agent_which_chat_sent_it() {
        let brief = PromptFrom::Session { session: "s-split".into() };

        let sent = serde_json::to_value(&brief).unwrap();

        assert_eq!(sent, serde_json::json!({"from": "session", "session": "s-split"}));
        assert_eq!(serde_json::from_value::<PromptFrom>(sent).unwrap(), brief);
        let told = "(Roundhouse: an agent in another chat, roundhouse://chat/s-split, sent you this, not the person.)";
        assert_eq!(brief.hidden_context().as_deref(), Some(told));
        assert_eq!((brief.is_person(), brief.is_written()), (false, true));
        let hubs = [
            PromptFrom::ProposalResponse { by: None, proposal: "p".into(), revision: RevisionNumber(2) },
            PromptFrom::Follow { follow: "f".into(), news: FollowNews::TimedOut { pull_requests: Vec::new() } },
            PromptFrom::Unknown,
        ];
        for from in [PromptFrom::Person].into_iter().chain(hubs.clone()) {
            assert_eq!(from.hidden_context(), None, "{from:?}");
        }
        assert!(PromptFrom::Person.is_written() && hubs.iter().all(|from| !from.is_written()));
    }

    #[test]
    fn the_hubs_answer_says_its_proposal_and_one_from_a_newer_hub_isnt_the_persons() {
        let answer = PromptFrom::ProposalResponse { by: None, proposal: "p".into(), revision: RevisionNumber(2) };
        let sent = serde_json::to_value(&answer).unwrap();
        let newer: PromptFrom = serde_json::from_value(serde_json::json!({ "from": "a_schedule", "at": 9 })).unwrap();

        assert_eq!(sent, serde_json::json!({ "from": "proposal_response", "proposal": "p", "revision": 2 }));
        assert_eq!(serde_json::from_value::<PromptFrom>(sent).unwrap().responds_to(), Some(&"p".into()));
        assert_eq!((newer.is_person(), PromptFrom::default().is_person()), (false, true));
    }
}
