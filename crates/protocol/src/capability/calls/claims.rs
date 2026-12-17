use crate::capability::Claimed;
use crate::capability::area::area;

area! { "a call";
    /// Each call and its result are recorded typed. A call whose input isn't what its kind takes is recorded as
    /// [`Call::Other`](super::Call::Other), never dropped.
    Typed => 1 typed: Claimed,
    /// A call's input streams as the model writes it, and the call replaces it once it's recorded.
    StreamInput => 2 stream_input: Claimed,
    /// A running call reports what it has done so far, and the result replaces it once it's recorded.
    Progress => 3 progress: Claimed,
    /// What a call changed in each file comes with its result, as hunks with the file's own line numbers.
    FileChanges => 4 file_changes: Claimed,
    /// The result of a call that changed a file says what its language server found wrong in it afterwards.
    Diagnostics => 5 diagnostics: Claimed,
    ExitCodes => 6 exit_codes: Claimed,
    Terminals => 7 terminals: Claimed,
    /// The person can run a command in the agent's conversation, without a turn, which the agent sees as its own
    /// command.
    PersonCommands => 8 person_commands: Claimed,
}
