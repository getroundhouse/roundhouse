use serde::{Deserialize, Serialize};

use super::Claimed;
use super::area::area;
use crate::model::ids;

area! { "a prompt";
    /// A prompt's images reach the model as images, in order, as well as paths in the worktree.
    Images => 1 images: Claimed,
    Audio => 2 audio: Claimed,
    /// A prompt's documents, such as a PDF, reach the model whole.
    Documents => 3 documents: Claimed,
    /// A prompt sent while a turn runs is taken into that turn at the agent's next chance, such as once a running tool
    /// finishes.
    Steer => 4 steer: Claimed,
    /// A prompt can be added to the conversation without starting a turn, for the agent to read with the next prompt
    /// that does. It's taken at once.
    Notes => 5 notes: Claimed,
    /// A question can be answered from the conversation as it stands, without adding to it, and while a turn runs. The
    /// hub records the question and the answer, and the agent's next turn knows nothing of either.
    Asides => 6 asides: Claimed,
    /// The agent's own commands are listed whole whenever they change. A prompt that starts with one runs it.
    Commands => 7 commands: Claimed,
    /// The agent's skills are listed whole whenever they change. A prompt can name one for the agent to use.
    Skills => 8 skills: Claimed,
    /// A prompt can ask for its turn's last reply to be JSON that matches a schema. The reply is then reported as JSON
    /// before the turn ends, or the turn ends saying it didn't match.
    StructuredReply => 9 structured_reply: Claimed,
    /// A prompt can carry context for the model that the person didn't write, which never shows as the person's words.
    HiddenContext => 10 hidden_context: Claimed,
}

ids!(
    /// Without its `/`.
    CommandName,
    SkillName,
);

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct AgentCommand {
    pub name: CommandName,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// As the agent describes it, such as `<file> [focus]`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arguments: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ListedSkill {
    pub name: SkillName,
    pub description: String,
}
