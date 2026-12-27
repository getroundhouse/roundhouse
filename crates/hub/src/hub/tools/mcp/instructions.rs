/// Told to the agent from its first turn, since the Claude CLI shows each tool only by name until it loads it.
/// The worker's `instructions` also says when to reach for these tools, so a change to what they cover may change it
/// too.
pub(super) const CURRENT: &str = "Read and manage workspaces and chats across projects on this hub. \
    With no arguments, get_workspace reads this workspace and get_chat reads this chat. \
    Use the links tools return. Link to the subject of a follow. Keep IDs for tools. \
    Read this server's skill at skill://roundhouse-review/SKILL.md before arranging or doing a review. \
    Roundhouse also has tools for pull requests in this workspace's repository and their lower stack \
    dependencies, for the comments the person has left on this workspace's diff, and for proposing a decision too \
    large for a question, which the person answers in a separate tab. list_computers and run_on_computer reach the \
    person's other computers, such as the one they sent the prompt from. For reading the pull requests' current state \
    or following them until their checks pass or they merge, look among these before you use `gh` or write your \
    own loop.";

pub(super) const LEGACY: &str = "Read and manage workspaces and chats across projects on this hub. \
    With no arguments, get_workspace reads this workspace and get_chat reads this chat. \
    Use the links tools return. Link to the subject of a follow. Keep IDs for tools. \
    Read this server's skill at skill://roundhouse-review/SKILL.md before arranging or doing a review. \
    Roundhouse also has tools for the pull request of the branch checked out in this workspace, for \
    following pull requests in this workspace's repository until their checks pass or they merge, for the \
    comments the person has left on this workspace's diff, and for proposing a decision too large for a question, \
    which the person answers in a separate tab. list_computers and run_on_computer reach the person's other \
    computers, such as the one they sent the prompt from. For anything about a pull request, look among these before you use \
    `gh` or write your own loop.";
