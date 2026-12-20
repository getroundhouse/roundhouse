use protocol::terminal::TerminalSize;

/// The initial size and byte stream drawn into a stand-in terminal's Ghostty mirror.
#[derive(Clone, Debug)]
pub struct TerminalShows {
    pub size: TerminalSize,
    pub bytes: Vec<u8>,
}
