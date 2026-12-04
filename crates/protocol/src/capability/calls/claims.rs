use crate::capability::Claimed;
use crate::capability::area::area;

area! { "a call";
    /// Each call and its result are recorded typed. A call whose input isn't what its kind takes is recorded as
    /// [`Call::Other`](super::Call::Other), never dropped.
    Typed => typed: Claimed,
    /// A call's input streams as the model writes it, and the call replaces it once it's recorded.
    StreamInput => stream_input: Claimed,
    /// A running call reports what it has done so far, and the result replaces it once it's recorded.
    Progress => progress: Claimed,
    /// What a call changed in each file comes with its result, as hunks with the file's own line numbers.
    FileChanges => file_changes: Claimed,
    /// The result of a call that changed a file says what its language server found wrong in it afterwards.
    Diagnostics => diagnostics: Claimed,
    ExitCodes => exit_codes: Claimed,
    Terminals => terminals: Claimed,
    /// The person can run a command in the agent's conversation, without a turn, which the agent sees as its own
    /// command.
    PersonCommands => person_commands: Claimed,
}
